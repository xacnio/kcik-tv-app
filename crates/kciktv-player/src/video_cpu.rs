//! Video output on Linux and macOS: telecine's decoder (VA-API / VideoToolbox, else the CPU) gives pictures in
//! memory, turned into BGRA at their display size and written to a kciktv-frames picture the UI's renderer
//! uploads when its version changes. The picture and the converter's buffer are kept while the size stays.

use std::sync::Arc;

use anyhow::Result;
use kciktv_frames::Frame;

use crate::player::SurfaceInfo;

pub(super) struct Output {
    frame: Option<Arc<Frame>>,
    reader: telecine::FrameReader,
}

impl Output {
    pub(super) fn new() -> Result<Self> {
        Ok(Self { frame: None, reader: telecine::FrameReader::new() })
    }
}

/// telecine's decoder for `codec` as [`crate::VideoDecoding`] asks: the GPU's, or the CPU's where the GPU has none.
pub(super) fn decoder(_: &Output, codec: telecine::VideoCodec) -> Result<telecine::VideoDecoder> {
    let made = match crate::video_decoding() {
        crate::VideoDecoding::Auto => telecine::VideoDecoder::new(codec),
        crate::VideoDecoding::Hardware => gpu(codec),
        crate::VideoDecoding::Software => telecine::VideoDecoder::with_decoder(codec, telecine::Decoder::Cpu),
    };
    made.map_err(|e| anyhow::anyhow!("{e}"))
}

/// The GPU's decoder only: NVDEC, then VA-API.
#[cfg(target_os = "linux")]
fn gpu(codec: telecine::VideoCodec) -> telecine::Result<telecine::VideoDecoder> {
    telecine::VideoDecoder::with_decoder(codec, telecine::Decoder::Nvdec)
        .or_else(|_| telecine::VideoDecoder::with_decoder(codec, telecine::Decoder::VaApi))
}

/// The GPU's decoder only: VideoToolbox.
#[cfg(target_os = "macos")]
fn gpu(codec: telecine::VideoCodec) -> telecine::Result<telecine::VideoDecoder> {
    telecine::VideoDecoder::with_decoder(codec, telecine::Decoder::VideoToolbox)
}

/// Whether the decoder runs on the GPU.
pub(super) fn hardware(decoder: &telecine::VideoDecoder) -> bool {
    decoder.decoder() != telecine::Decoder::Cpu
}

/// Writes a frame of telecine's to the picture the UI draws; its info when a new picture was made.
pub(super) fn show_tele(output: &mut Output, frame: &telecine::DecodedFrame) -> Result<Option<SurfaceInfo>> {
    let (width, height) = super::display_size(frame.width, frame.height, frame.sample_aspect);
    let bgra = output.reader.bgra(frame, width, height).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut made = None;
    if output.frame.as_ref().is_none_or(|f| (f.width, f.height) != (width, height)) {
        let picture = Frame::create(width, height);
        made = Some(SurfaceInfo { handle: 0, id: picture.id, width, height });
        output.frame = Some(picture);
    }
    let picture = output.frame.as_ref().expect("picture");
    picture.write(|pixels| pixels.copy_from_slice(bgra));
    Ok(made)
}

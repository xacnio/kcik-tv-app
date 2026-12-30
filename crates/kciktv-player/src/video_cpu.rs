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

/// telecine's decoder for `codec`: the GPU's, or the CPU's where the GPU has none.
pub(super) fn decoder(_: &Output, codec: telecine::VideoCodec) -> Result<telecine::VideoDecoder> {
    telecine::VideoDecoder::new(codec).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Whether the decoder runs on the GPU.
pub(super) fn hardware(decoder: &telecine::VideoDecoder) -> bool {
    #[cfg(target_os = "linux")]
    let gpu = telecine::Decoder::VaApi;
    #[cfg(target_os = "macos")]
    let gpu = telecine::Decoder::VideoToolbox;
    decoder.decoder() == gpu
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

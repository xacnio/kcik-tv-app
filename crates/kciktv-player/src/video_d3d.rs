//! Video output on Windows: telecine's decoder (on the GPU, on the output's own device), its frames drawn to a
//! shared D3D11 texture without leaving the GPU.

use anyhow::{Context, Result};
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;

use crate::convert::{Converter, InputFormat};
use crate::d3d::{Device, SharedSurface};
use crate::player::SurfaceInfo;

pub(super) struct Output {
    device: Device,
    surface: Option<SharedSurface>,
    converter: Option<Converter>,
}

impl Output {
    pub(super) fn new() -> Result<Self> {
        Ok(Self { device: Device::create()?, surface: None, converter: None })
    }
}

/// The shared surface at `size`, made anew when the size changed (its info then).
fn surface_for(output: &mut Output, size: (u32, u32)) -> Result<Option<SurfaceInfo>> {
    if output
        .surface
        .as_ref()
        .is_some_and(|s| (s.width, s.height) == size)
    {
        return Ok(None);
    }
    let surface = SharedSurface::create(&output.device.device, size.0, size.1)?;
    let made = SurfaceInfo {
        handle: surface.handle.0 as isize,
        id: surface.id,
        width: size.0,
        height: size.1,
    };
    output.surface = Some(surface);
    Ok(Some(made))
}

/// telecine's decoder (H.264 / HEVC / VP9).
pub(super) struct Tele {
    decoder: telecine::VideoDecoder,
    /// Parameter sets given as Annex B extradata: they go before the first access unit.
    prefix: Option<Vec<u8>>,
}

impl Tele {
    pub(super) fn open(track: &telecine::Track, output: &Output) -> Result<Self> {
        let telecine::TrackKind::Video { codec, .. } = track.kind else { anyhow::bail!("not a video track") };
        let extradata = track.config.clone();
        let raw = output.device.device.as_raw();
        let device = unsafe {
            <windows_telecine::Win32::Graphics::Direct3D11::ID3D11Device as windows_telecine::core::Interface>::from_raw_borrowed(&raw)
        }
        .context("device")?;
        let mut decoder =
            telecine::VideoDecoder::new(device, codec).map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut prefix = None;
        // avcC / hvcC (an MP4's) start with their version, 1; Annex B (a TS's, rarely given) with a start code.
        if extradata.first() == Some(&1) {
            decoder
                .configure(&extradata)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        } else if !extradata.is_empty() {
            prefix = Some(extradata);
        }
        Ok(Self { decoder, prefix })
    }

    /// One access unit, its time in 100 ns.
    pub(super) fn decode(&mut self, data: &[u8], time: i64) -> Result<()> {
        let result = match self.prefix.take() {
            Some(mut first) => {
                first.extend_from_slice(data);
                self.decoder.decode(&first, time)
            }
            None => self.decoder.decode(data, time),
        };
        result.map_err(|e| anyhow::anyhow!("{e}"))
    }

    pub(super) fn receive(&mut self) -> Option<telecine::DecodedFrame> {
        self.decoder.receive()
    }

    pub(super) fn flush(&mut self) -> Result<()> {
        self.decoder.flush().map_err(|e| anyhow::anyhow!("{e}"))
    }

    pub(super) fn reset(&mut self) {
        self.decoder.reset();
    }
}

/// Draws a frame of telecine's to the shared surface (before the next `receive`, which may reuse its slot);
/// its info when a new surface was made.
pub(super) fn show_tele(
    output: &mut Output,
    frame: &telecine::DecodedFrame,
) -> Result<Option<SurfaceInfo>> {
    let (width, height) = (frame.width, frame.height);
    let (num, den) = frame.sample_aspect;
    let size = if num > 0 && den > 0 && num != den {
        (
            ((width as u64 * num as u64 / den as u64) as u32 + 1) & !1,
            height,
        )
    } else {
        (width, height)
    };
    let made = surface_for(output, size)?;
    let format = InputFormat {
        width,
        height,
        left: frame.x,
        top: frame.y,
        interlaced: false,
        top_field_first: false,
        bt709: match frame.matrix {
            1 | 9 => true,
            5 | 6 => false,
            _ => height >= 720,
        },
    };
    if output
        .converter
        .as_ref()
        .is_none_or(|c| !c.matches(&format, size))
    {
        output.converter = Some(Converter::new(
            &output.device.device,
            &output.device.context,
            format,
            size,
        )?);
    }
    let raw = windows_telecine::core::Interface::as_raw(&frame.texture);
    let texture = unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) }
        .context("frame texture")?
        .clone();
    let target = output.surface.as_ref().expect("surface");
    output
        .converter
        .as_mut()
        .expect("converter")
        .blit(&texture, frame.index, target)?;
    Ok(made)
}

//! Video output on Windows: telecine's decoder (on the GPU, on the output's own device), its frames drawn to a
//! shared D3D11 texture without leaving the GPU. The CPU's pictures are put in textures on the same device.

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

/// telecine's decoder for `codec`, on the output's device, as [`crate::VideoDecoding`] asks.
pub(super) fn decoder(output: &Output, codec: telecine::VideoCodec) -> Result<telecine::VideoDecoder> {
    let raw = output.device.device.as_raw();
    let device = unsafe {
        <windows_telecine::Win32::Graphics::Direct3D11::ID3D11Device as windows_telecine::core::Interface>::from_raw_borrowed(&raw)
    }
    .context("device")?;
    let kind = match crate::video_decoding() {
        crate::VideoDecoding::Auto => telecine::Decoder::Auto,
        crate::VideoDecoding::Hardware => telecine::Decoder::D3d11va,
        crate::VideoDecoding::Software => telecine::Decoder::Cpu,
    };
    let mut decoder = telecine::VideoDecoder::with_decoder(device, codec, kind).map_err(|e| anyhow::anyhow!("{e}"))?;
    // The CPU's pictures in textures too, drawn as the GPU's are.
    decoder.set_textures(true);
    Ok(decoder)
}

/// Whether the decoder runs on the GPU (Auto may hand a stream to the CPU).
pub(super) fn hardware(decoder: &telecine::VideoDecoder) -> bool {
    !decoder.is_cpu()
}

/// Draws a frame of telecine's to the shared surface (before the next `receive`, which may reuse its slot);
/// its info when a new surface was made.
pub(super) fn show_tele(
    output: &mut Output,
    frame: &telecine::DecodedFrame,
) -> Result<Option<SurfaceInfo>> {
    let (width, height) = (frame.width, frame.height);
    let size = super::display_size(width, height, frame.sample_aspect);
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
    let raw = windows_telecine::core::Interface::as_raw(frame.texture.as_ref().context("frame texture")?);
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

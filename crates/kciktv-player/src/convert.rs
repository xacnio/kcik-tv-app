//! NV12/P010 to shared BGRA surface via the D3D11 video processor (also deinterlaces and converts colour space).

use std::collections::HashMap;
use std::mem::ManuallyDrop;

use anyhow::{Context, Result};
use windows::core::Interface;
use windows::core::BOOL;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_TYPE, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601,
    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_RATIONAL,
};

use crate::d3d::SharedSurface;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InputFormat {
    pub width: u32,
    pub height: u32,
    /// Where the picture starts in the decoder's surface (its crop).
    pub left: u32,
    pub top: u32,
    pub interlaced: bool,
    pub top_field_first: bool,
    /// BT.709 for HD, BT.601 otherwise.
    pub bt709: bool,
}

pub struct Converter {
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    format: InputFormat,
    output_size: (u32, u32),
    inputs: HashMap<(usize, u32), ID3D11VideoProcessorInputView>,
    output: Option<(u64, ID3D11VideoProcessorOutputView)>,
    frame_index: u32,
}

impl Converter {
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext, format: InputFormat, output: (u32, u32)) -> Result<Self> {
        let video_device: ID3D11VideoDevice = device.cast().context("ID3D11VideoDevice")?;
        let video_context: ID3D11VideoContext = context.cast().context("ID3D11VideoContext")?;
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: frame_format(&format),
            InputFrameRate: DXGI_RATIONAL { Numerator: 25, Denominator: 1 },
            InputWidth: format.width,
            InputHeight: format.height,
            OutputFrameRate: DXGI_RATIONAL { Numerator: 25, Denominator: 1 },
            OutputWidth: output.0,
            OutputHeight: output.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let enumerator = unsafe { video_device.CreateVideoProcessorEnumerator(&desc) }.context("enumerator")?;
        let processor = unsafe { video_device.CreateVideoProcessor(&enumerator, 0) }.context("processor")?;
        let converter = Self {
            video_device,
            video_context,
            enumerator,
            processor,
            format,
            output_size: output,
            inputs: HashMap::new(),
            output: None,
            frame_index: 0,
        };
        converter.configure();
        Ok(converter)
    }

    pub fn matches(&self, format: &InputFormat, output: (u32, u32)) -> bool {
        self.format == *format && self.output_size == output
    }

    fn configure(&self) {
        let input: DXGI_COLOR_SPACE_TYPE = if self.format.bt709 {
            DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709
        } else {
            DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601
        };
        unsafe {
            if let Ok(context1) = self.video_context.cast::<ID3D11VideoContext1>() {
                context1.VideoProcessorSetStreamColorSpace1(&self.processor, 0, input);
                context1.VideoProcessorSetOutputColorSpace1(&self.processor, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
            }
            self.video_context.VideoProcessorSetStreamFrameFormat(&self.processor, 0, frame_format(&self.format));
            self.video_context.VideoProcessorSetStreamAutoProcessingMode(&self.processor, 0, false);
        }
    }

    /// `texture` is the decoder's array texture, `slice` the frame's index in it.
    pub fn blit(&mut self, texture: &ID3D11Texture2D, slice: u32, target: &SharedSurface) -> Result<()> {
        let key = (texture.as_raw() as usize, slice);
        if !self.inputs.contains_key(&key) {
            let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice },
                },
            };
            let mut view = None;
            unsafe {
                self.video_device.CreateVideoProcessorInputView(texture, &self.enumerator, &desc, Some(&mut view))
            }
            .context("input view")?;
            self.inputs.insert(key, view.context("no input view")?);
        }
        if self.output.as_ref().is_none_or(|(id, _)| *id != target.id) {
            let desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
            };
            let mut view = None;
            unsafe {
                self.video_device.CreateVideoProcessorOutputView(&target.texture, &self.enumerator, &desc, Some(&mut view))
            }
            .context("output view")?;
            self.output = Some((target.id, view.context("no output view")?));
        }
        let input = self.inputs.get(&key).cloned();
        let output = self.output.as_ref().map(|(_, v)| v.clone()).context("no output")?;
        let (left, top) = (self.format.left as i32, self.format.top as i32);
        let source = RECT {
            left,
            top,
            right: left + self.format.width as i32,
            bottom: top + self.format.height as i32,
        };
        let destination = RECT { left: 0, top: 0, right: self.output_size.0 as i32, bottom: self.output_size.1 as i32 };
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: BOOL(1),
            pInputSurface: ManuallyDrop::new(input),
            ..Default::default()
        };
        let index = self.frame_index;
        self.frame_index = self.frame_index.wrapping_add(1);
        let result = target.write(|| unsafe {
            self.video_context.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&source));
            self.video_context.VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&destination));
            self.video_context.VideoProcessorSetOutputTargetRect(&self.processor, true, Some(&destination));
            self.video_context
                .VideoProcessorBlt(&self.processor, &output, index, std::slice::from_ref(&stream))
                .context("VideoProcessorBlt")
        });
        unsafe { ManuallyDrop::drop(&mut stream.pInputSurface) };
        result
    }
}

fn frame_format(format: &InputFormat) -> D3D11_VIDEO_FRAME_FORMAT {
    match (format.interlaced, format.top_field_first) {
        (false, _) => D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        (true, true) => D3D11_VIDEO_FRAME_FORMAT_INTERLACED_TOP_FIELD_FIRST,
        (true, false) => D3D11_VIDEO_FRAME_FORMAT_INTERLACED_BOTTOM_FIELD_FIRST,
    }
}

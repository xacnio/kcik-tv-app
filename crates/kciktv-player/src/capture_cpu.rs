//! Frame capture off Windows: the picture is already in memory (kciktv-frames), so stills are copies of it and
//! samples are read from it directly.

use std::sync::Arc;

use anyhow::{Context, Result};
use kciktv_frames::Frame;

use crate::pixels::average;
use crate::player::SurfaceInfo;

/// Frozen copy of a frame for the UI to draw.
pub struct Still {
    frame: Arc<Frame>,
}

impl Still {
    pub fn info(&self) -> SurfaceInfo {
        let f = &self.frame;
        SurfaceInfo { handle: 0, id: f.id, width: f.width, height: f.height }
    }
}

fn find(info: &SurfaceInfo) -> Result<Arc<Frame>> {
    Frame::find(info.id).context("the picture is gone")
}

/// Full-size still of the frame on `info`.
pub fn still(info: &SurfaceInfo) -> Result<Still> {
    Ok(Still { frame: find(info)?.copy() })
}

/// Frame on `info` averaged down to `width` x `height` BGRA.
pub fn sample(info: &SurfaceInfo, width: u32, height: u32) -> Result<Vec<u8>> {
    let frame = find(info)?;
    let pixels = frame.pixels();
    Ok(average(&pixels, frame.width as usize * 4, frame.width, frame.height, width, height))
}

/// The frame on `info` at full size, as tightly packed BGRA rows.
pub fn frame(info: &SurfaceInfo) -> Result<Vec<u8>> {
    Ok(find(info)?.pixels().clone())
}

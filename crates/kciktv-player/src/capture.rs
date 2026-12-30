//! Frame capture from the shared surface: GPU-side stills and small read-back colour samples.
//! A dedicated device handles both, one copy at a time.

use std::sync::Mutex;

use anyhow::{bail, Context, Result};
use windows::core::Interface;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIKeyedMutex;

use crate::d3d::{Device, SharedSurface};
use crate::pixels::average;
use crate::player::SurfaceInfo;

/// Keyed-mutex wait before a copy gives up.
const WAIT_MS: u32 = 100;

struct Capture {
    device: Device,
    /// Last opened source, keyed by surface id.
    source: Option<(u64, ID3D11Texture2D, IDXGIKeyedMutex)>,
    staging: Option<(u32, u32, ID3D11Texture2D)>,
}

unsafe impl Send for Capture {}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

/// Frozen GPU copy of a frame for the UI to draw.
pub struct Still {
    surface: SharedSurface,
}

impl Still {
    pub fn info(&self) -> SurfaceInfo {
        let s = &self.surface;
        SurfaceInfo { handle: s.handle.0 as isize, id: s.id, width: s.width, height: s.height }
    }
}

fn with_capture<T>(run: impl FnOnce(&mut Capture) -> Result<T>) -> Result<T> {
    let mut slot = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        *slot = Some(Capture { device: Device::create()?, source: None, staging: None });
    }
    run(slot.as_mut().expect("capture"))
}

impl Capture {
    fn open(&mut self, info: &SurfaceInfo) -> Result<(ID3D11Texture2D, IDXGIKeyedMutex)> {
        if let Some((id, texture, mutex)) = &self.source {
            if *id == info.id {
                return Ok((texture.clone(), mutex.clone()));
            }
        }
        let device1: ID3D11Device1 = self.device.device.cast().context("ID3D11Device1")?;
        let texture: ID3D11Texture2D =
            unsafe { device1.OpenSharedResource1(HANDLE(info.handle as _)) }.context("OpenSharedResource1")?;
        let mutex: IDXGIKeyedMutex = texture.cast()?;
        self.source = Some((info.id, texture.clone(), mutex.clone()));
        Ok((texture, mutex))
    }

    /// Copies the source into `into` under its keyed mutex.
    fn copy_from(&mut self, info: &SurfaceInfo, into: &ID3D11Texture2D) -> Result<()> {
        let (texture, mutex) = self.open(info)?;
        // WAIT_TIMEOUT is a success HRESULT, so call the raw vtable and check for S_OK.
        let acquired = unsafe { (Interface::vtable(&mutex).AcquireSync)(Interface::as_raw(&mutex), 0, WAIT_MS) };
        if acquired.0 != 0 {
            bail!("the picture was busy");
        }
        unsafe {
            self.device.context.CopyResource(into, &texture);
            self.device.context.Flush();
            let _ = mutex.ReleaseSync(0);
        }
        Ok(())
    }

    fn staging(&mut self, width: u32, height: u32) -> Result<ID3D11Texture2D> {
        if let Some((w, h, texture)) = &self.staging {
            if (*w, *h) == (width, height) {
                return Ok(texture.clone());
            }
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut texture = None;
        unsafe { self.device.device.CreateTexture2D(&desc, None, Some(&mut texture)) }.context("staging texture")?;
        let texture = texture.context("no texture")?;
        self.staging = Some((width, height, texture.clone()));
        Ok(texture)
    }
}

/// Full-size still of the frame on `info`.
pub fn still(info: &SurfaceInfo) -> Result<Still> {
    with_capture(|capture| {
        let surface = SharedSurface::create(&capture.device.device, info.width, info.height)?;
        let mut result = Ok(());
        surface.write(|| {
            result = capture.copy_from(info, &surface.texture);
            Ok(())
        })?;
        result?;
        Ok(Still { surface })
    })
}

/// Frame on `info` averaged down to `width` x `height` BGRA.
pub fn sample(info: &SurfaceInfo, width: u32, height: u32) -> Result<Vec<u8>> {
    with_capture(|capture| {
        let staging = capture.staging(info.width, info.height)?;
        capture.copy_from(info, &staging)?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe { capture.device.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }.context("Map")?;
        let rows = unsafe {
            std::slice::from_raw_parts(mapped.pData as *const u8, mapped.RowPitch as usize * info.height as usize)
        };
        let out = average(rows, mapped.RowPitch as usize, info.width, info.height, width, height);
        unsafe { capture.device.context.Unmap(&staging, 0) };
        Ok(out)
    })
}

/// The frame on `info` at full size, as tightly packed BGRA rows.
pub fn frame(info: &SurfaceInfo) -> Result<Vec<u8>> {
    with_capture(|capture| {
        let staging = capture.staging(info.width, info.height)?;
        capture.copy_from(info, &staging)?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe { capture.device.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }.context("Map")?;
        let pitch = mapped.RowPitch as usize;
        let row = info.width as usize * 4;
        let rows = unsafe { std::slice::from_raw_parts(mapped.pData as *const u8, pitch * info.height as usize) };
        let mut out = Vec::with_capacity(row * info.height as usize);
        for y in 0..info.height as usize {
            out.extend_from_slice(&rows[y * pitch..y * pitch + row]);
        }
        unsafe { capture.device.context.Unmap(&staging, 0) };
        Ok(out)
    })
}

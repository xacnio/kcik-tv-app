//! D3D11 decode device and the shared BGRA texture the UI renders.

use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use windows::core::Interface;
use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, HANDLE};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIKeyedMutex, IDXGIResource1};
use windows::Win32::System::Threading::INFINITE;

pub struct Device {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
}

impl Device {
    pub fn create() -> Result<Self> {
        let mut device = None;
        let mut context = None;
        let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .context("D3D11CreateDevice")?;
        }
        let device: ID3D11Device = device.context("no device")?;
        if let Ok(multithread) = device.cast::<ID3D11Multithread>() {
            unsafe {
                let _ = multithread.SetMultithreadProtected(true);
            }
        }
        Ok(Self { device, context: context.context("no context")? })
    }
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A BGRA texture with an NT handle and a keyed mutex, sampled by another device.
pub struct SharedSurface {
    pub texture: ID3D11Texture2D,
    pub mutex: IDXGIKeyedMutex,
    pub handle: HANDLE,
    pub id: u64,
    pub width: u32,
    pub height: u32,
}

unsafe impl Send for SharedSurface {}

impl SharedSurface {
    pub fn create(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: (D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0 | D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0) as u32,
        };
        let mut texture = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }.context("shared texture")?;
        let texture = texture.context("no texture")?;
        let resource: IDXGIResource1 = texture.cast()?;
        let handle = unsafe { resource.CreateSharedHandle(None, GENERIC_ALL.0, None) }.context("shared handle")?;
        Ok(Self {
            mutex: texture.cast()?,
            texture,
            handle,
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            width,
            height,
        })
    }

    /// Runs `write` while holding the keyed mutex.
    pub fn write(&self, write: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe { self.mutex.AcquireSync(0, INFINITE) }.context("AcquireSync")?;
        let result = write();
        unsafe {
            let _ = self.mutex.ReleaseSync(0);
        }
        result
    }
}

impl Drop for SharedSurface {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

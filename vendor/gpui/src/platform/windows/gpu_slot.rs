//! The shared GPU device. The driver keeps a lot of memory per device, so it
//! is released after a while without windows and made again when needed.

use std::{
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use parking_lot::{Mutex, RwLock};
use smallvec::SmallVec;

use crate::{DirectWriteTextSystem, DirectXDevices, SafeHwnd};

const IDLE_RELEASE: Duration = Duration::from_secs(30);

static SLOT: OnceLock<Arc<GpuSlot>> = OnceLock::new();
static PREPARED: Mutex<Option<std::thread::JoinHandle<Result<DirectXDevices>>>> = Mutex::new(None);

/// Starts making the GPU device before the platform needs it, so loading the
/// driver overlaps with the app's own startup.
pub fn prepare_gpu() {
    let mut prepared = PREPARED.lock();
    if prepared.is_none() && SLOT.get().is_none() {
        *prepared = std::thread::Builder::new()
            .name("GpuPrepare".to_owned())
            .spawn(DirectXDevices::new)
            .ok();
    }
}

static ADOPTED: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Makes the next normal window reuse `hwnd`, a window created on the main
/// thread, instead of creating a new one.
pub fn adopt_window(hwnd: isize) {
    ADOPTED.store(hwnd, Ordering::Release);
}

pub(crate) fn take_adopted_window() -> Option<windows::Win32::Foundation::HWND> {
    let hwnd = ADOPTED.swap(0, Ordering::AcqRel);
    let hwnd = windows::Win32::Foundation::HWND(hwnd as *mut _);
    (hwnd.0 as isize != 0 && unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)) }.as_bool())
        .then_some(hwnd)
}

/// The device started by `prepare_gpu`, or a new one. Windows already shown
/// on this thread keep running while it waits.
pub(crate) fn prepared_devices() -> Result<DirectXDevices> {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage,
    };
    let handle = PREPARED.lock().take();
    if let Some(handle) = &handle {
        while !handle.is_finished() {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                MsgWaitForMultipleObjects(None, false, 10, QS_ALLINPUT);
            }
        }
    }
    match handle.map(|handle| handle.join()) {
        Some(Ok(Ok(devices))) => Ok(devices),
        _ => DirectXDevices::new(),
    }
}

pub(crate) struct GpuSlot {
    devices: Mutex<Option<DirectXDevices>>,
    last_used: Mutex<Instant>,
    retain: AtomicBool,
    text_system: Weak<DirectWriteTextSystem>,
    windows: Weak<RwLock<SmallVec<[SafeHwnd; 4]>>>,
}

impl GpuSlot {
    pub(crate) fn new(
        devices: DirectXDevices,
        text_system: Weak<DirectWriteTextSystem>,
        windows: Weak<RwLock<SmallVec<[SafeHwnd; 4]>>>,
    ) -> Arc<Self> {
        let slot = Arc::new(Self {
            devices: Mutex::new(Some(devices)),
            last_used: Mutex::new(Instant::now()),
            retain: AtomicBool::new(false),
            text_system,
            windows,
        });
        let _ = SLOT.set(slot.clone());
        slot
    }

    /// The device, made again when it was released.
    pub(crate) fn get(&self) -> Result<DirectXDevices> {
        let mut slot = self.devices.lock();
        *self.last_used.lock() = Instant::now();
        if let Some(devices) = slot.as_ref() {
            return Ok(devices.clone());
        }
        let devices = DirectXDevices::new().context("Creating DirectX devices")?;
        if let Some(text_system) = self.text_system.upgrade() {
            text_system.handle_gpu_lost(&devices);
        }
        *slot = Some(devices.clone());
        Ok(devices)
    }

    pub(crate) fn current(&self) -> Option<DirectXDevices> {
        self.devices.lock().clone()
    }

    pub(crate) fn replace(&self, devices: &DirectXDevices) {
        *self.devices.lock() = Some(devices.clone());
    }

    /// Frees the device once no window has used it for a while.
    pub(crate) fn release_if_idle(&self) {
        if self.retain.load(Ordering::Relaxed) {
            return;
        }
        let mut slot = self.devices.lock();
        if slot.is_none() || self.last_used.lock().elapsed() < IDLE_RELEASE {
            return;
        }
        let has_windows = self.windows.upgrade().is_some_and(|w| !w.read().is_empty());
        if has_windows {
            *self.last_used.lock() = Instant::now();
            return;
        }
        slot.take();
        if let Some(text_system) = self.text_system.upgrade() {
            text_system.release_gpu();
        }
        log::info!("Released the DirectX devices");
    }
}

/// Keeps the GPU device ready, so windows open without delay, until called
/// again with `false`.
pub fn retain_gpu(retain: bool) {
    let Some(slot) = SLOT.get() else { return };
    slot.retain.store(retain, Ordering::Relaxed);
    *slot.last_used.lock() = Instant::now();
    if retain && slot.current().is_none() {
        warm_gpu();
    }
}

/// Makes the GPU device in the background, ahead of a window.
pub fn warm_gpu() {
    let Some(slot) = SLOT.get().cloned() else { return };
    *slot.last_used.lock() = Instant::now();
    if slot.current().is_some() {
        return;
    }
    std::thread::Builder::new()
        .name("GpuWarmup".to_owned())
        .spawn(move || {
            let _ = slot.get();
        })
        .ok();
}

/// The system text size setting (Accessibility > Text size), applied to the whole UI
/// like browsers do. 1.0 when unset.
pub fn text_scale() -> f32 {
    static SCALE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *SCALE.get_or_init(|| {
        use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
        let mut value = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                windows::core::w!(r"Software\Microsoft\Accessibility"),
                windows::core::w!("TextScaleFactor"),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut value as *mut u32 as *mut _),
                Some(&mut size),
            )
        };
        if status.is_ok() && (100..=225).contains(&value) {
            value as f32 / 100.
        } else {
            1.
        }
    })
}

//! OS calls GPUI lacks, ported from keycove. [`frost`] (Windows 11 Acrylic) is unused since the design went
//! near-black and opaque; it's kept for a translucent theme.

use gpui::Window;

/// Windows 11 Acrylic backdrop; returns whether it applied (not on Windows 10 before 22H2, nor with
/// transparency effects off). Shows only where the app paints translucent.
#[allow(dead_code)] // See the module docs.
pub fn frost(window: &Window) -> bool {
    #[cfg(windows)]
    if let Some(hwnd) = crate::system::tray::hwnd(window).filter(|_| transparency_enabled()) {
        use windows::Win32::Graphics::Dwm::{
            DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DwmExtendFrameIntoClientArea,
            DwmSetWindowAttribute,
        };
        use windows::Win32::UI::Controls::MARGINS;
        // Acrylic (DWMSBT_TRANSIENTWINDOW), as keycove uses; DWMSBT_MAINWINDOW would be Mica, DWMSBT_TABBEDWINDOW
        // Mica Alt.
        let backdrop = DWMSBT_TRANSIENTWINDOW;
        let everywhere = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        // SAFETY: values outlive the calls; the window belongs to this thread. Windows 10 reports an error.
        return unsafe {
            DwmExtendFrameIntoClientArea(hwnd, &everywhere).is_ok()
                && DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    std::ptr::from_ref(&backdrop).cast(),
                    size_of_val(&backdrop) as u32,
                )
                .is_ok()
        };
    }
    let _ = window;
    false
}

/// Settings > Personalization > Colors > Transparency effects.
#[cfg(windows)]
fn transparency_enabled() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: buffer and size describe the same DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut value).cast()),
            Some(&mut size),
        )
    };
    status.is_ok() && value != 0
}

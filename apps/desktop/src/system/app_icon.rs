//! The app's name and icon in the dock or taskbar where nothing installed says it (Windows embeds them
//! in the exe).
//!
//! Linux: the dock matches a window to a desktop entry by its class, so the window gets one ([`APP_ID`])
//! and a copy not installed system-wide writes its own entry and icon. macOS: a bare binary or a bundle
//! without an icon shows a generic one, so the Dock gets the app icon at start.

/// The window class the desktop entry names.
#[cfg(target_os = "linux")]
const APP_ID: &str = "kciktv";

/// The class (`WM_CLASS` / app id) for the main window.
pub(crate) fn app_id() -> Option<String> {
    #[cfg(target_os = "linux")]
    return Some(APP_ID.to_owned());
    #[cfg(not(target_os = "linux"))]
    None
}

/// Call once at start, before the window opens.
pub(crate) fn install() {
    #[cfg(target_os = "linux")]
    register_desktop_entry();
    #[cfg(target_os = "macos")]
    set_dock_icon();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
static PNG: &[u8] = include_bytes!("../../resources/app-icon.png");

/// Writes `~/.local/share/applications/kciktv.desktop` and its icon unless a package installed them.
#[cfg(target_os = "linux")]
fn register_desktop_entry() {
    use std::path::Path;
    if ["/usr/share/applications", "/usr/local/share/applications"]
        .iter()
        .any(|dir| Path::new(dir).join("kciktv.desktop").exists())
    {
        return;
    }
    let program = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok());
    let (Some(data), Some(program)) = (dirs::data_dir(), program) else {
        return;
    };
    let icon = data.join("icons/hicolor/256x256/apps/kciktv.png");
    let entry = data.join("applications/kciktv.desktop");
    // Quoted for the Exec key: backslash, quote, dollar and backtick escaped, `%` doubled.
    let program = program
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`")
        .replace('%', "%%");
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=KCIKTV\nComment=Kick client\n\
         Exec=\"{program}\"\nIcon={}\nTerminal=false\nCategories=AudioVideo;Video;Network;\n\
         StartupWMClass={APP_ID}\n",
        icon.display()
    );
    let write = |path: &Path, bytes: &[u8]| {
        if std::fs::read(path).is_ok_and(|old| old == bytes) {
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::write(path, bytes) {
            log::debug!("desktop entry: {e}");
        }
    };
    write(&icon, PNG);
    write(&entry, content.as_bytes());
}

/// Sets the Dock icon, inset like the system's icons (they leave about a tenth of the tile empty). Again after
/// the app comes back to the Dock: the new tile has the bundle's icon.
#[cfg(target_os = "macos")]
pub(crate) fn set_dock_icon() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    static PNG_TILE: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    let Some(png) = PNG_TILE.get_or_init(dock_png) else {
        return;
    };
    // SAFETY: the shared NSApplication, on the main thread; `png` outlives the NSData copy made from it.
    unsafe {
        let data: *mut AnyObject = msg_send![
            class!(NSData),
            dataWithBytes: png.as_ptr().cast::<std::ffi::c_void>(),
            length: png.len()
        ];
        if data.is_null() {
            return;
        }
        let image: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let image: *mut AnyObject = msg_send![image, initWithData: data];
        if image.is_null() {
            return;
        }
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if !app.is_null() {
            let _: () = msg_send![app, setApplicationIconImage: image];
        }
        let _: () = msg_send![image, release];
    }
}

/// The icon at 80% on a transparent 512 px tile, as PNG.
#[cfg(target_os = "macos")]
fn dock_png() -> Option<Vec<u8>> {
    const SIDE: u32 = 512;
    let inner = SIDE * 4 / 5;
    let icon = image::load_from_memory_with_format(PNG, image::ImageFormat::Png)
        .ok()?
        .resize_exact(inner, inner, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    let mut tile = image::RgbaImage::new(SIDE, SIDE);
    let at = i64::from((SIDE - inner) / 2);
    image::imageops::overlay(&mut tile, &icon, at, at);
    let mut out = std::io::Cursor::new(Vec::new());
    tile.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

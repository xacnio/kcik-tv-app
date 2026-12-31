//! The tray icon: show/hide, mute, lock, "Keep running in the tray" and quit. Windows: the notification area.
//! macOS: the menu bar. Linux: a StatusNotifierItem over D-Bus (KDE, and GNOME with its AppIndicator extension,
//! as Ubuntu ships it); without a tray host there is no icon and closing quits.
//! Closing the window hides it to the tray unless that's off; saved in `tray.json`.

use gpui::{App, Window};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    close_to_tray: bool,
    /// Closing the window during playback: ask, or the saved answer ("don't ask again").
    playing_close: PlayingClose,
}

/// What closing the window does during playback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayingClose {
    #[default]
    Ask,
    /// Hides to the tray and keeps playing.
    Keep,
    /// Pauses, then hides to the tray.
    Pause,
    Quit,
}

/// Closing the window keeps the app in the tray by default.
impl Default for Saved {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            playing_close: PlayingClose::Ask,
        }
    }
}

static SAVED: LazyLock<RwLock<Saved>> = LazyLock::new(|| {
    RwLock::new(
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default(),
    )
});

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("tray.json"))
}

/// Closing the window hides it to the tray instead of quitting.
pub fn close_to_tray() -> bool {
    SAVED.read().unwrap().close_to_tray
}

pub fn set_close_to_tray(on: bool) {
    SAVED.write().unwrap().close_to_tray = on;
    save();
}

pub fn playing_close() -> PlayingClose {
    SAVED.read().unwrap().playing_close
}

pub fn set_playing_close(choice: PlayingClose) {
    SAVED.write().unwrap().playing_close = choice;
    save();
}

fn save() {
    let Some(p) = path() else { return };
    if let Ok(json) = serde_json::to_vec_pretty(&*SAVED.read().unwrap()) {
        if let Err(e) = crate::system::secret::write_private(&p, &json) {
            log::warn!("saving the tray choice failed: {e}");
        }
    }
}

/// The tray icon is up, so hiding the window leaves a way back.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static HIDDEN: AtomicBool = AtomicBool::new(false);

pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::Acquire)
}

/// Hooks the window's close (the system's: Alt+F4, the taskbar, Windows' close button) to [`should_close`].
pub fn install(window: &mut Window, cx: &mut App) {
    window.on_window_should_close(cx, should_close);
}

/// Closing the window: hides it to the tray when configured (asking first while something plays) and returns
/// `false`; `true` when it should close and quit. The app's own close button (Linux) asks this too.
pub(crate) fn should_close(window: &mut Window, cx: &mut App) -> bool {
    // Something playing: ask what to do (or do as answered before).
    if crate::player::media_controls::now_playing() && ACTIVE.load(Ordering::Acquire) {
        match playing_close() {
            PlayingClose::Ask => {
                crate::ui::close_prompt::ask(cx);
                return false;
            }
            PlayingClose::Keep => return !hide_to_tray(window, cx),
            PlayingClose::Pause => {
                crate::player::media_controls::pause_playing();
                return !hide_to_tray(window, cx);
            }
            PlayingClose::Quit => return true,
        }
    }
    !(close_to_tray() && hide_to_tray(window, cx))
}

/// Hides the window to the tray (only when its icon is up, so there's a way back).
pub(crate) fn hide_to_tray(window: &Window, cx: &mut App) -> bool {
    if ACTIVE.load(Ordering::Acquire) && hide(window, cx) {
        crate::account::lock::hidden_to_tray(cx);
        return true;
    }
    false
}

#[cfg(windows)]
pub(crate) fn hwnd(window: &Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(windows::Win32::Foundation::HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

fn hide(window: &Window, cx: &mut App) -> bool {
    // X11 (Wayland sessions run through XWayland, see main): withdrawn, off the screen and the dock, everything
    // kept. Wayland alone has no hiding a window: it is minimized.
    #[cfg(target_os = "linux")]
    {
        let _ = cx;
        if on_x11() {
            window.set_window_hidden(true);
        } else {
            window.minimize_window();
        }
        HIDDEN.store(true, Ordering::Release);
        return true;
    }
    // The app hides, as Cmd+H does, and leaves the Dock (an accessory app); the menu bar icon brings it back.
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        cx.hide();
        set_in_dock(false);
        HIDDEN_AT.set(Some(std::time::Instant::now()));
        HIDDEN.store(true, Ordering::Release);
        return true;
    }
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
        // SAFETY: our own window, on its thread.
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        HIDDEN.store(true, Ordering::Release);
        return true;
    }
    #[allow(unreachable_code)]
    {
        let _ = (window, cx);
        false
    }
}

/// GPUI runs on X11: no Wayland display to use (main drops it when XWayland is there).
#[cfg(target_os = "linux")]
pub(crate) fn on_x11() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_none_or(|d| d.is_empty())
}

/// macOS: a regular app (in the Dock, with its menu) or an accessory one (menu bar icon only).
#[cfg(target_os = "macos")]
fn set_in_dock(in_dock: bool) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // NSApplicationActivationPolicyRegular, NSApplicationActivationPolicyAccessory.
    let policy: isize = if in_dock { 0 } else { 1 };
    // SAFETY: the shared NSApplication, on the main thread (the UI thread); the policy is one of the two above.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if !app.is_null() {
            let _: bool = msg_send![app, setActivationPolicy: policy];
        }
    }
    if in_dock {
        crate::system::app_icon::set_dock_icon();
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    /// When [`hide`] hid the app: AppKit flags it hidden a moment later.
    static HIDDEN_AT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// macOS: whether the app is hidden (Cmd+H, or [`hide`]).
#[cfg(target_os = "macos")]
fn app_hidden() -> bool {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // SAFETY: the shared NSApplication, on the main thread.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        !app.is_null() && msg_send![app, isHidden]
    }
}

/// macOS: unhides the app and makes it the active one. Activating alone doesn't always unhide it, and
/// `activateIgnoringOtherApps:` is deprecated (macOS 14 has `activate`).
#[cfg(target_os = "macos")]
fn bring_back() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, sel};
    // SAFETY: the shared NSApplication, on the main thread; `activate` is sent only where it exists.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            return;
        }
        let none: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![app, unhide: none];
        let modern: bool = msg_send![app, respondsToSelector: sel!(activate)];
        if modern {
            let _: () = msg_send![app, activate];
        } else {
            let _: () = msg_send![app, activateIgnoringOtherApps: true];
        }
    }
}

/// Shows the window (from the tray or minimized) and brings it to the front.
pub(crate) fn show(window: &Window, cx: &mut App) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindowAsync,
        };
        // SAFETY: our own window. Async: a synchronous show would repaint while GPUI holds it.
        unsafe {
            let command = if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindowAsync(hwnd, command);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    // X11: mapped again and brought forward. Wayland asks the compositor, which may only flag it.
    #[cfg(target_os = "linux")]
    if on_x11() {
        window.set_window_hidden(false);
    } else {
        window.activate_window();
    }
    // Back in the Dock, unhidden and in front.
    #[cfg(target_os = "macos")]
    {
        set_in_dock(true);
        bring_back();
        window.activate_window();
    }
    HIDDEN.store(false, Ordering::Release);
    let _ = (window, cx);
}

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[derive(Clone, Copy, Debug)]
enum Command {
    Toggle,
    Show,
    Mute,
    Lock,
    KeepInTray,
    Quit,
}

/// What the menu shows; it changes with the window, the stream and the app lock.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Shown {
    hidden: bool,
    /// The playing stream (if any) and whether it's muted.
    muted: Option<bool>,
    /// Lock is offered while the app lock is on and the app isn't locked.
    can_lock: bool,
    keep: bool,
}

/// Puts the icon in the notification area (Windows: the exe's resource 1) or the menu bar (macOS), once.
#[cfg(any(windows, target_os = "macos"))]
pub fn start(cx: &mut App) {
    use crate::system::i18n::t;
    use std::sync::Mutex;
    use std::sync::mpsc::channel;
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let toggle = MenuItem::with_id("toggle", t("tray_hide_window"), true, None);
    let mute = MenuItem::with_id("mute", t("pip_action_mute"), false, None);
    let lock = MenuItem::with_id("lock", t("tray_lock"), false, None);
    let keep = CheckMenuItem::with_id("keep", t("tray_keep_running"), true, close_to_tray(), None);
    let quit = MenuItem::with_id("quit", t("tray_quit"), true, None);
    let menu = Menu::new();
    if let Err(e) = menu.append_items(&[
        &toggle,
        &mute,
        &lock,
        &PredefinedMenuItem::separator(),
        &keep,
        &PredefinedMenuItem::separator(),
        &quit,
    ]) {
        log::warn!("tray menu: {e}");
        return;
    }
    let (tx, rx) = channel::<Command>();
    let clicks = Mutex::new(tx.clone());
    // Windows: a left click shows the window. macOS: a click opens the menu, whose toggle would then undo a
    // show sent here (hiding the window just brought back).
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
            && cfg!(windows)
        {
            let _ = clicks.lock().unwrap().send(Command::Show);
        }
    }));
    let menu_tx = Mutex::new(tx);
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let command = match event.id().as_ref() {
            "toggle" => Command::Toggle,
            "mute" => Command::Mute,
            "lock" => Command::Lock,
            "keep" => Command::KeepInTray,
            "quit" => Command::Quit,
            _ => return,
        };
        let _ = menu_tx.lock().unwrap().send(command);
    }));
    #[cfg(windows)]
    let icon = {
        let side = small_icon_size();
        Icon::from_resource(1, Some((side, side)))
    };
    #[cfg(target_os = "macos")]
    let icon = {
        let (rgba, side) = app_icon_rgba(44);
        Icon::from_rgba(rgba, side, side)
    };
    let icon = match icon {
        Ok(i) => i,
        Err(e) => {
            log::warn!("tray icon: {e}");
            return;
        }
    };
    let tray = match TrayIconBuilder::new()
        .with_icon(icon)
        .with_tooltip("KCIKTV")
        .with_menu(Box::new(menu.clone()))
        // macOS: a menu bar icon opens its menu on a click.
        .with_menu_on_left_click(cfg!(target_os = "macos"))
        .build()
    {
        Ok(t) => t,
        Err(e) => {
            log::warn!("the tray icon could not be added: {e}");
            return;
        }
    };
    ACTIVE.store(true, Ordering::Release);
    // The icon and menu live as long as the loop (on the UI thread).
    serve(cx, rx, (tray, menu.clone()), move |shown| {
        toggle.set_text(if shown.hidden {
            t("tray_show_window")
        } else {
            t("tray_hide_window")
        });
        mute.set_text(if shown.muted == Some(true) {
            t("pip_action_unmute")
        } else {
            t("pip_action_mute")
        });
        mute.set_enabled(shown.muted.is_some());
        lock.set_enabled(shown.can_lock);
        keep.set_checked(shown.keep);
    });
}

/// Puts a StatusNotifierItem up over D-Bus, once; no tray host (plain GNOME), no icon.
#[cfg(target_os = "linux")]
pub fn start(cx: &mut App) {
    use ksni::blocking::TrayMethods;

    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel::<Command>();
    let tray = Sni {
        tx,
        shown: Shown {
            keep: close_to_tray(),
            ..Default::default()
        },
        icons: sni_icons(),
    };
    let handle = match tray.spawn() {
        Ok(h) => h,
        Err(e) => {
            log::info!("no tray icon on this desktop: {e}");
            return;
        }
    };
    ACTIVE.store(true, Ordering::Release);
    serve(cx, rx, (), move |shown| {
        handle.update(|tray| tray.shown = shown);
    });
}

/// Keeps the menu up to date and runs what's picked in it, on the UI thread, while `keep` lives.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
fn serve(
    cx: &mut App,
    rx: std::sync::mpsc::Receiver<Command>,
    keep: impl Sized + 'static,
    mut show_menu: impl FnMut(Shown) + 'static,
) {
    cx.spawn(async move |cx| {
        let _keep = keep;
        let mut shown: Option<Shown> = None;
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            // macOS: unhidden some other way than the menu bar icon (another launch): back in the Dock too.
            #[cfg(target_os = "macos")]
            if HIDDEN.load(Ordering::Acquire)
                && HIDDEN_AT.get().is_none_or(|at| at.elapsed().as_secs() >= 2)
                && !app_hidden()
            {
                HIDDEN.store(false, Ordering::Release);
                set_in_dock(true);
            }
            let muted = cx
                .update(|cx| crate::player::watch::current(cx).map(|w| w.read(cx).is_muted()))
                .ok()
                .flatten();
            let now = Shown {
                hidden: HIDDEN.load(Ordering::Acquire),
                muted,
                can_lock: crate::account::vault::method() != crate::account::vault::Method::Off
                    && !crate::account::lock::is_locked(),
                keep: close_to_tray(),
            };
            if shown != Some(now) {
                shown = Some(now);
                show_menu(now);
            }
            for command in rx.try_iter().collect::<Vec<_>>() {
                if let Command::Mute = command {
                    let _ = cx.update(|cx| {
                        if let Some(watch) = crate::player::watch::current(cx) {
                            watch.update(cx, |w, cx| w.toggle_mute(cx));
                        }
                    });
                    continue;
                }
                if let Command::Lock = command {
                    let _ = cx.update(crate::account::lock::lock_now);
                    continue;
                }
                if let Command::KeepInTray = command {
                    set_close_to_tray(!close_to_tray());
                    continue;
                }
                if let Command::Quit = command {
                    let _ = cx.update(|cx| cx.quit());
                    return;
                }
                let alive = cx.update(|cx| {
                    let Some(handle) = cx.windows().into_iter().next() else {
                        return false;
                    };
                    let _ = handle.update(cx, |_, window, cx| match command {
                        Command::Show => show(window, cx),
                        Command::Toggle if HIDDEN.load(Ordering::Acquire) => show(window, cx),
                        Command::Toggle => {
                            if hide(window, cx) {
                                crate::account::lock::hidden_to_tray(cx);
                            }
                        }
                        _ => {}
                    });
                    true
                });
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
        }
    })
    .detach();
}

/// The StatusNotifierItem: its menu sends commands to the UI thread.
#[cfg(target_os = "linux")]
struct Sni {
    tx: std::sync::mpsc::Sender<Command>,
    shown: Shown,
    icons: Vec<ksni::Icon>,
}

#[cfg(target_os = "linux")]
impl Sni {
    fn send(command: Command) -> Box<dyn Fn(&mut Self) + Send> {
        Box::new(move |tray: &mut Self| {
            let _ = tray.tx.send(command);
        })
    }
}

#[cfg(target_os = "linux")]
impl ksni::Tray for Sni {
    fn id(&self) -> String {
        "kciktv".into()
    }

    fn title(&self) -> String {
        "KCIKTV".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "KCIKTV".into(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.tx.send(Command::Show);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use crate::system::i18n::t;
        use ksni::menu::{CheckmarkItem, StandardItem};
        let shown = self.shown;
        vec![
            StandardItem {
                label: t(if shown.hidden { "tray_show_window" } else { "tray_hide_window" }).to_string(),
                activate: Self::send(Command::Toggle),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t(if shown.muted == Some(true) {
                    "pip_action_unmute"
                } else {
                    "pip_action_mute"
                })
                .to_string(),
                enabled: shown.muted.is_some(),
                activate: Self::send(Command::Mute),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t("tray_lock").to_string(),
                enabled: shown.can_lock,
                activate: Self::send(Command::Lock),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            CheckmarkItem {
                label: t("tray_keep_running").to_string(),
                checked: shown.keep,
                activate: Self::send(Command::KeepInTray),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: t("tray_quit").to_string(),
                activate: Self::send(Command::Quit),
                ..Default::default()
            }
            .into(),
        ]
    }

    /// The tray host went away: closing quits again until it's back (a hidden window would be lost).
    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        ACTIVE.store(false, Ordering::Release);
        true
    }

    fn watcher_online(&self) {
        ACTIVE.store(true, Ordering::Release);
    }
}

/// The app icon `side` pixels square, as RGBA (empty if it can't be read).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn app_icon_rgba(side: u32) -> (Vec<u8>, u32) {
    static PNG: &[u8] = include_bytes!("../../resources/app-icon.png");
    match image::load_from_memory_with_format(PNG, image::ImageFormat::Png) {
        Ok(image) => (
            image
                .resize_exact(side, side, image::imageops::FilterType::Lanczos3)
                .into_rgba8()
                .into_raw(),
            side,
        ),
        Err(_) => (Vec::new(), 0),
    }
}

/// The app icon at the sizes trays draw, as ARGB32 in network byte order.
#[cfg(target_os = "linux")]
fn sni_icons() -> Vec<ksni::Icon> {
    [32u32, 64]
        .into_iter()
        .filter_map(|side| {
            let (rgba, side) = app_icon_rgba(side);
            (side > 0).then(|| ksni::Icon {
                width: side as i32,
                height: side as i32,
                data: rgba
                    .chunks_exact(4)
                    .flat_map(|p| [p[3], p[0], p[1], p[2]])
                    .collect(),
            })
        })
        .collect()
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn start(_cx: &mut App) {}

#[cfg(windows)]
fn small_icon_size() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    // SAFETY: a read-only query.
    let side = unsafe { GetSystemMetrics(SM_CXSMICON) };
    u32::try_from(side).ok().filter(|s| *s > 0).unwrap_or(16)
}

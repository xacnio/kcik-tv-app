//! The notification-area icon (Windows only): show/hide, mute, lock, "Keep running in the tray" and quit.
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

/// Hooks the window's close button: hide to the tray when configured, else close and quit.
pub fn install(window: &mut Window, cx: &mut App) {
    window.on_window_should_close(cx, |window, cx| {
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
    });
}

/// Hides the window to the tray (only when its icon is up, so there's a way back).
pub(crate) fn hide_to_tray(window: &Window, cx: &mut App) -> bool {
    if ACTIVE.load(Ordering::Acquire) && hide(window) {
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

fn hide(window: &Window) -> bool {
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
    let _ = window;
    false
}

/// Shows the window (from the tray or minimized) and brings it to the front.
pub(crate) fn show(window: &Window) {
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
    HIDDEN.store(false, Ordering::Release);
    let _ = window;
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug)]
enum Command {
    Toggle,
    Show,
    Mute,
    Lock,
    KeepInTray,
    Quit,
}

/// Puts the icon (the exe's resource 1) in the notification area, once.
#[cfg(windows)]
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
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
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
    let side = small_icon_size();
    let icon = match Icon::from_resource(1, Some((side, side))) {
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
        .with_menu_on_left_click(false)
        .build()
    {
        Ok(t) => t,
        Err(e) => {
            log::warn!("the tray icon could not be added: {e}");
            return;
        }
    };
    ACTIVE.store(true, Ordering::Release);
    cx.spawn(async move |cx| {
        // The icon and menu live as long as this loop (on the UI thread).
        let _tray = tray;
        let _menu = menu;
        let mut shown_hidden = false;
        // The playing stream (if any) and whether it's muted, as the Mute item shows it.
        let mut shown_mute: Option<Option<bool>> = None;
        // Lock is offered while the app lock is on and the app isn't locked.
        let mut shown_lock = false;
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(150))
                .await;
            let hidden = HIDDEN.load(Ordering::Acquire);
            if hidden != shown_hidden {
                shown_hidden = hidden;
                toggle.set_text(if hidden {
                    t("tray_show_window")
                } else {
                    t("tray_hide_window")
                });
            }
            let muted = cx
                .update(|cx| crate::player::watch::current(cx).map(|w| w.read(cx).is_muted()))
                .ok()
                .flatten();
            if shown_mute != Some(muted) {
                shown_mute = Some(muted);
                mute.set_text(if muted == Some(true) {
                    t("pip_action_unmute")
                } else {
                    t("pip_action_mute")
                });
                mute.set_enabled(muted.is_some());
            }
            let can_lock =
                crate::account::vault::method() != crate::account::vault::Method::Off && !crate::account::lock::is_locked();
            if can_lock != shown_lock {
                shown_lock = can_lock;
                lock.set_enabled(can_lock);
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
                    keep.set_checked(close_to_tray());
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
                        Command::Show => show(window),
                        Command::Toggle if HIDDEN.load(Ordering::Acquire) => show(window),
                        Command::Toggle => {
                            if hide(window) {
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

#[cfg(not(windows))]
pub fn start(_cx: &mut App) {}

#[cfg(windows)]
fn small_icon_size() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    // SAFETY: a read-only query.
    let side = unsafe { GetSystemMetrics(SM_CXSMICON) };
    u32::try_from(side).ok().filter(|s| *s > 0).unwrap_or(16)
}

//! The system media controls (Windows media flyout, lock screen, media keys) for the player that is playing.

use gpui::Window;

/// A media button pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Play,
    Pause,
    Stop,
}

#[cfg(windows)]
mod imp {
    use super::Press;
    use std::sync::{Arc, Mutex};
    use windows::Foundation::TypedEventHandler;
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
    use windows::core::HSTRING;

    struct Session {
        controls: SystemMediaTransportControls,
        hwnd: isize,
        owner: Option<u64>,
        shown: Option<(String, String, bool)>,
        pressed: Arc<Mutex<Vec<Press>>>,
    }

    // The controls are an agile WinRT object; they are only used under the lock.
    unsafe impl Send for Session {}

    static SESSION: Mutex<Option<Session>> = Mutex::new(None);

    fn open(hwnd: isize) -> windows::core::Result<Session> {
        let interop = windows::core::factory::<
            SystemMediaTransportControls,
            ISystemMediaTransportControlsInterop,
        >()?;
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(hwnd as _)) }?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        let pressed = Arc::new(Mutex::new(Vec::new()));
        let queue = pressed.clone();
        controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            let button = args.ok()?.Button()?;
            let press = match button {
                SystemMediaTransportControlsButton::Play => Some(Press::Play),
                SystemMediaTransportControlsButton::Pause => Some(Press::Pause),
                SystemMediaTransportControlsButton::Stop => Some(Press::Stop),
                _ => None,
            };
            if let Some(press) = press {
                queue.lock().unwrap_or_else(|e| e.into_inner()).push(press);
            }
            Ok(())
        }))?;
        Ok(Session {
            controls,
            hwnd,
            owner: None,
            shown: None,
            pressed,
        })
    }

    fn apply(
        session: &Session,
        title: &str,
        subtitle: &str,
        playing: bool,
    ) -> windows::core::Result<()> {
        let controls = &session.controls;
        controls.SetIsEnabled(true)?;
        controls.SetPlaybackStatus(if playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        })?;
        let updater = controls.DisplayUpdater()?;
        updater.SetType(MediaPlaybackType::Video)?;
        let video = updater.VideoProperties()?;
        video.SetTitle(&HSTRING::from(title))?;
        video.SetSubtitle(&HSTRING::from(subtitle))?;
        updater.Update()
    }

    pub fn show(owner: u64, hwnd: isize, title: &str, subtitle: &str, playing: bool) {
        let mut slot = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_none_or(|s| s.hwnd != hwnd) {
            match open(hwnd) {
                Ok(session) => *slot = Some(session),
                Err(e) => {
                    log::warn!("media controls unavailable: {e}");
                    return;
                }
            }
        }
        let Some(session) = slot.as_mut() else { return };
        // Called every tick: compared in place, so an unchanged state allocates nothing.
        let unchanged = session
            .shown
            .as_ref()
            .is_some_and(|(t, s, p)| t == title && s == subtitle && *p == playing);
        if session.owner == Some(owner) && unchanged {
            return;
        }
        let wanted = (title.to_string(), subtitle.to_string(), playing);
        if session.owner != Some(owner) {
            session
                .pressed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
        }
        session.owner = Some(owner);
        match apply(session, title, subtitle, playing) {
            Ok(()) => session.shown = Some(wanted),
            Err(e) => log::warn!("media controls: {e}"),
        }
    }

    pub fn hide(owner: u64) {
        let mut slot = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        let Some(session) = slot.as_mut().filter(|s| s.owner == Some(owner)) else {
            return;
        };
        session.owner = None;
        session.shown = None;
        let _ = session
            .controls
            .SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = session.controls.SetIsEnabled(false);
    }

    pub fn presses(owner: u64) -> Vec<Press> {
        let slot = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        match slot.as_ref().filter(|s| s.owner == Some(owner)) {
            Some(session) => {
                std::mem::take(&mut *session.pressed.lock().unwrap_or_else(|e| e.into_inner()))
            }
            None => Vec::new(),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Press;
    pub fn show(_: u64, _: isize, _: &str, _: &str, _: bool) {}
    pub fn hide(_: u64) {}
    pub fn presses(_: u64) -> Vec<Press> {
        Vec::new()
    }
}

/// The native handle of `window` (0 when there is none).
pub fn native_handle(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        #[cfg(windows)]
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    }
}

/// Shows `title`/`subtitle` in window `hwnd`'s system media controls for player `owner`; cheap when unchanged.
pub fn show(owner: u64, hwnd: isize, title: &str, subtitle: &str, playing: bool) {
    {
        let mut now = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
        if playing {
            *now = Some(owner);
        } else if *now == Some(owner) {
            *now = None;
        }
    }
    if hwnd != 0 {
        imp::show(owner, hwnd, title, subtitle, playing);
    }
}

/// Takes the controls away, if `owner` still has them.
pub fn hide(owner: u64) {
    {
        let mut now = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
        if *now == Some(owner) {
            *now = None;
        }
    }
    imp::hide(owner);
}

/// The player playing now (live, a video, a clip): the one that last said so to [`show`].
static PLAYING: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// Something is playing (not paused) in the app.
pub fn now_playing() -> bool {
    PLAYING.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Presses made by the app itself (pause on hide to tray): the system drops presses when it is unavailable.
static OWN_PRESSES: std::sync::Mutex<Vec<(u64, Press)>> = std::sync::Mutex::new(Vec::new());

/// Pauses what's playing, as the system's Pause button would (its player takes it on its next tick).
pub fn pause_playing() {
    let owner = *PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(owner) = owner {
        OWN_PRESSES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((owner, Press::Pause));
    }
}

/// Buttons pressed for `owner` since the last call (on the system's controls, or by the app).
pub fn presses(owner: u64) -> Vec<Press> {
    let mut presses = imp::presses(owner);
    let mut own = OWN_PRESSES.lock().unwrap_or_else(|e| e.into_inner());
    if !own.is_empty() {
        own.retain(|&(to, press)| {
            if to == owner {
                presses.push(press);
                false
            } else {
                true
            }
        });
    }
    presses
}

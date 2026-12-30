//! Game detection for caption game mode: another app's fullscreen or borderless window in front. While one is
//! (and a minute after), captions and local translation stay off the GPU, whose memory the game needs.

use crate::player::player_prefs::{self, GameMode};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Stay light this long after a game was last in front, so switching back and forth doesn't reload models.
const LINGER: Duration = Duration::from_secs(60);
/// The front window is checked this often (captions ask every tick).
const EVERY: Duration = Duration::from_secs(1);

struct Seen {
    looked: Option<Instant>,
    /// When a game was last in front, and its name (window title, else program name).
    game: Option<(Instant, String)>,
    light: bool,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    looked: None,
    game: None,
    light: false,
});

/// Captions and local translation run light now.
pub fn light() -> bool {
    match player_prefs::get().caption_game_mode {
        GameMode::On => true,
        GameMode::Off => false,
        GameMode::Auto => detected().is_some(),
    }
}

/// The game that made captions light (game mode on Automatic), by name.
pub fn detected() -> Option<String> {
    if player_prefs::get().caption_game_mode != GameMode::Auto {
        return None;
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.looked.is_none_or(|at| at.elapsed() >= EVERY) {
        seen.looked = Some(Instant::now());
        if let Some(name) = game_in_front() {
            seen.game = Some((Instant::now(), name));
        }
        let light = seen
            .game
            .as_ref()
            .is_some_and(|(at, _)| at.elapsed() < LINGER);
        if light != seen.light {
            seen.light = light;
            match (&seen.game, light) {
                (Some((_, name)), true) => log::info!("gaming: {name} runs, captions go light"),
                _ => log::info!("gaming: no game"),
            }
            if light {
                // Its model leaves the GPU now, not at the next sentence.
                crate::player::translate_local::leave_gpu();
            }
        }
    }
    seen.game
        .as_ref()
        .filter(|_| seen.light)
        .map(|(_, name)| name.clone())
}

#[cfg(windows)]
fn game_in_front() -> Option<String> {
    use windows::Win32::Foundation::{CloseHandle, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
        GetWindowTextW, GetWindowThreadProcessId, WS_CAPTION,
    };
    use windows::core::PWSTR;
    // SAFETY: read-only queries about the front window and its process, with buffers sized for them; the
    // process handle is closed.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        // The desktop and the taskbar fill screens too.
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return None;
        }
        // A maximized app keeps its title bar; a game has none.
        if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool()
        {
            return None;
        }
        let m = info.rcMonitor;
        if !(rect.left <= m.left
            && rect.top <= m.top
            && rect.right >= m.right
            && rect.bottom >= m.bottom)
        {
            return None;
        }
        let mut title = [0u16; 128];
        let n = GetWindowTextW(hwnd, &mut title).max(0) as usize;
        let title = String::from_utf16_lossy(&title[..n]).trim().to_owned();
        if !title.is_empty() {
            return Some(title.chars().take(48).collect());
        }
        let program = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            .ok()
            .and_then(|process| {
                let mut path = [0u16; 512];
                let mut len = path.len() as u32;
                let read = QueryFullProcessImageNameW(
                    process,
                    PROCESS_NAME_WIN32,
                    PWSTR(path.as_mut_ptr()),
                    &mut len,
                );
                let _ = CloseHandle(process);
                read.ok()?;
                let path =
                    std::path::PathBuf::from(String::from_utf16_lossy(&path[..len as usize]));
                path.file_stem().map(|s| s.to_string_lossy().into_owned())
            });
        Some(program.unwrap_or_else(|| "?".into()))
    }
}

#[cfg(not(windows))]
fn game_in_front() -> Option<String> {
    None
}

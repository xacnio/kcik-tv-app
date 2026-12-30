//! `kciktv://` links (opt-in), registered for the current Windows user under `HKCU\Software\Classes\kciktv`
//! so no admin rights are needed. Elsewhere this does nothing.

/// Where `kciktv://` links go now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    /// Registered to this exe.
    On,
    /// Registered to another copy (another folder): registering again points them here.
    Elsewhere,
}

#[cfg(windows)]
const KEY: &str = r"Software\Classes\kciktv";

#[cfg(windows)]
fn command_line() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" \"%1\"", exe.display()))
}

#[cfg(windows)]
fn read(subkey: &str) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::HSTRING;
    let key = HSTRING::from(subkey);
    let mut buffer = vec![0u16; 2048];
    let mut bytes = (buffer.len() * 2) as u32;
    // SAFETY: the buffer and its size in bytes are passed together.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            None,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr() as *mut _),
            Some(&mut bytes),
        )
    };
    if status.is_err() {
        return None;
    }
    let len = (bytes as usize / 2).min(buffer.len());
    Some(
        String::from_utf16_lossy(&buffer[..len])
            .trim_end_matches('\0')
            .to_string(),
    )
}

#[cfg(windows)]
fn write(subkey: &str, name: Option<&str>, value: &str) -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    use windows::core::{HSTRING, PCWSTR};
    let key = HSTRING::from(subkey);
    let data: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let name = name.map(HSTRING::from);
    // SAFETY: the data and its size in bytes are passed together.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &key,
            name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())),
            REG_SZ.0,
            Some(data.as_ptr() as *const _),
            (data.len() * 2) as u32,
        )
    };
    if status.is_err() {
        log::warn!("kciktv:// registration ({subkey}): {status:?}");
    }
    status.is_ok()
}

/// Whether `kciktv://` links open this exe.
#[cfg(windows)]
pub fn state() -> State {
    match read(&format!(r"{KEY}\shell\open\command")) {
        None => State::Off,
        Some(command) if Some(&command) == command_line().as_ref() => State::On,
        Some(command) if command.trim().is_empty() => State::Off,
        Some(_) => State::Elsewhere,
    }
}

pub fn is_registered() -> bool {
    state() == State::On
}

/// Points `kciktv://` links at this exe; `false` when the registry refused.
#[cfg(windows)]
pub fn register() -> bool {
    let Some(command) = command_line() else {
        return false;
    };
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    write(KEY, None, "URL:KCIKTV")
        && write(KEY, Some("URL Protocol"), "")
        && write(
            &format!(r"{KEY}\DefaultIcon"),
            None,
            &format!("\"{exe}\",0"),
        )
        && write(&format!(r"{KEY}\shell\open\command"), None, &command)
}

/// Removes the `kciktv://` registration, whichever copy it pointed at.
#[cfg(windows)]
pub fn unregister() -> bool {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
    use windows::core::HSTRING;
    // SAFETY: deletes only our own key under the user's classes.
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(KEY)) };
    status.is_ok() || status == ERROR_FILE_NOT_FOUND
}

#[cfg(not(windows))]
pub fn state() -> State {
    State::Off
}

#[cfg(not(windows))]
pub fn register() -> bool {
    false
}

#[cfg(not(windows))]
pub fn unregister() -> bool {
    false
}

/// Notifications' own links (`kciktv-notify://chats/secure/<id>`, …), re-registered at each start to the running
/// copy so a click starts the app after it quit. Separate from the opt-in `kciktv://` links.
pub const NOTIFY_SCHEME: &str = "kciktv-notify";

static NOTIFY_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether notifications can carry their link (registered to this exe).
pub fn notify_registered() -> bool {
    NOTIFY_ON.load(std::sync::atomic::Ordering::Acquire)
}

/// Points the notifications' links at this exe (written only when they point elsewhere).
#[cfg(windows)]
pub fn register_notify() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let key = format!(r"Software\Classes\{NOTIFY_SCHEME}");
    // The link first, then hand it to the running instance (debug builds too).
    let command = format!("\"{}\" \"%1\" --single-instance", exe.display());
    let ok = read(&format!(r"{key}\shell\open\command")).as_deref() == Some(command.as_str())
        || (write(&key, None, "URL:KCIKTV notification")
            && write(&key, Some("URL Protocol"), "")
            && write(&format!(r"{key}\DefaultIcon"), None, &format!("\"{}\",0", exe.display()))
            && write(&format!(r"{key}\shell\open\command"), None, &command));
    if !ok {
        log::warn!("notification links: not registered");
    }
    NOTIFY_ON.store(ok, std::sync::atomic::Ordering::Release);
}

#[cfg(not(windows))]
pub fn register_notify() {}

/// Whether this system can register links (Windows only for now).
pub fn supported() -> bool {
    cfg!(windows)
}

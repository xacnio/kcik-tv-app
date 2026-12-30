//! Mention alerts while the app is in the background: a Windows toast (the app id is
//! registered under `HKCU\Software\Classes\AppUserModelId`, so an unpackaged exe may post
//! toasts) and a short system sound. Elsewhere these do nothing.

/// Whether one of this process's windows has the focus.
#[cfg(windows)]
pub fn app_focused() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid == std::process::id()
    }
}

#[cfg(not(windows))]
pub fn app_focused() -> bool {
    true
}

#[cfg(windows)]
pub fn beep() {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK;
    let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
}

#[cfg(not(windows))]
pub fn beep() {}

#[cfg(windows)]
const APP_ID: &str = "KCIKTV.Desktop";

#[cfg(windows)]
fn register_app_id() {
    use std::sync::Once;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
    use windows::core::HSTRING;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{APP_ID}"));
        let name: Vec<u16> = "KCIKTV".encode_utf16().chain(Some(0)).collect();
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &key,
                &HSTRING::from("DisplayName"),
                REG_SZ.0,
                Some(name.as_ptr() as *const _),
                (name.len() * 2) as u32,
            )
        };
        if result.is_err() {
            log::warn!("registering the toast app id: {result:?}");
        }
    });
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Shows `title` / `body` as a notification (on a worker thread; failures are only logged).
pub fn toast(title: &str, body: &str) {
    toast_lines(title, &[body]);
}

/// Shows `title` over up to two lines of text as a notification.
pub fn toast_lines(title: &str, lines: &[&str]) {
    toast_lines_with(title, lines, false);
}

/// [`toast_lines`], without its sound when `silent`.
pub fn toast_lines_with(title: &str, lines: &[&str], silent: bool) {
    toast_lines_pic(title, lines, silent, None);
}

/// A picture (a local PNG) shown round at the notification's side.
#[cfg_attr(not(windows), allow(dead_code))]
fn picture_xml(pic: Option<&std::path::Path>) -> String {
    match pic {
        Some(p) => format!(
            "<image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{}\"/>",
            escape(&format!("file:///{}", p.to_string_lossy().replace('\\', "/")))
        ),
        None => String::new(),
    }
}

/// Where a click on a notification takes the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goal {
    /// The app's window, as it was.
    Front,
    /// Chats → Mentions.
    Mentions,
    /// Encrypted messages waiting for a yes.
    Requests,
    /// An encrypted conversation (the contact's identity).
    Secure(String),
    /// Encrypted messages' page (behind the app lock: which one is not said).
    SecureHome,
}

impl Goal {
    /// The notification link that opens it (`kciktv-notify:`): it starts the app when it isn't running.
    pub fn link(&self) -> String {
        let rest = match self {
            Goal::Front => "front".to_string(),
            Goal::Mentions => "chats/mentions".to_string(),
            Goal::Requests => "chats/requests".to_string(),
            Goal::Secure(peer) => format!("chats/secure/{peer}"),
            Goal::SecureHome => "chats/secure".to_string(),
        };
        format!("{}://{rest}", crate::system::protocol::NOTIFY_SCHEME)
    }

    /// What the app opens for it.
    pub fn launch(&self) -> crate::system::launch::Launch {
        match self {
            Goal::Front => crate::system::launch::Launch::Focus,
            goal => crate::system::launch::Launch::Chats(goal.clone()),
        }
    }
}

/// [`toast_lines_with`], with someone's picture; a click brings the app forward.
pub fn toast_lines_pic(title: &str, lines: &[&str], silent: bool, pic: Option<&std::path::Path>) {
    toast_goal(title, lines, silent, pic, Goal::Front);
}

/// A notification whose click takes the user to `goal`.
#[cfg(windows)]
pub fn toast_goal(title: &str, lines: &[&str], silent: bool, pic: Option<&std::path::Path>, goal: Goal) {
    use std::sync::Mutex;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::ToastNotification;
    /// Clicks only arrive while the notification is held; the last few are.
    static HELD: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());
    let texts: String = lines
        .iter()
        .take(2)
        .map(|l| format!("<text>{}</text>", escape(l)))
        .collect();
    // Its link starts the app even after it quit (the running app gets it from the copy that starts).
    let activation = if crate::system::protocol::notify_registered() {
        format!(" activationType=\"protocol\" launch=\"{}\"", escape(&goal.link()))
    } else {
        String::new()
    };
    let xml = format!(
        "<toast{activation}><visual><binding template=\"ToastGeneric\">{}<text>{}</text>{}</binding></visual>{}</toast>",
        picture_xml(pic),
        escape(title),
        texts,
        if silent {
            "<audio silent=\"true\"/>"
        } else {
            ""
        }
    );
    std::thread::spawn(move || {
        use windows::Data::Xml::Dom::XmlDocument;
        use windows::UI::Notifications::ToastNotificationManager;
        use windows::core::HSTRING;
        register_app_id();
        let shown = (|| -> windows::core::Result<()> {
            let doc = XmlDocument::new()?;
            doc.LoadXml(&HSTRING::from(xml))?;
            let toast = ToastNotification::CreateToastNotification(&doc)?;
            // Without the link (not registered): the click reaches the app while it runs.
            if activation.is_empty() {
                toast.Activated(&TypedEventHandler::new(move |_, _| {
                    crate::system::launch::push(goal.launch());
                    Ok(())
                }))?;
            }
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?
                .Show(&toast)?;
            let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
            held.push(toast);
            let over = held.len().saturating_sub(12);
            held.drain(..over);
            Ok(())
        })();
        if let Err(e) = shown {
            log::warn!("toast: {e}");
        }
    });
}

#[cfg(not(windows))]
pub fn toast_goal(_title: &str, _lines: &[&str], _silent: bool, _pic: Option<&std::path::Path>, _goal: Goal) {
    let _ = escape;
}

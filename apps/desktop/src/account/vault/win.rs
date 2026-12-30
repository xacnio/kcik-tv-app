//! Windows Hello for the app lock: a "KCIKTV" key credential (TPM-backed where available) signs the vault's
//! challenge after face, finger or PIN. Every call blocks on the system: run them off the UI thread.

use super::LockError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Security::Credentials::{
    KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::core::HSTRING;

const NAME: &str = "KCIKTV";

/// Windows Hello is set up for this user (a PIN at least).
pub fn available() -> bool {
    KeyCredentialManager::IsSupportedAsync()
        .and_then(|op| op.get())
        .unwrap_or(false)
}

fn failed(e: windows::core::Error) -> LockError {
    LockError::Failed(format!("Windows Hello: {}", e.message()))
}

fn check(status: windows::core::Result<KeyCredentialStatus>) -> Result<(), LockError> {
    match status.map_err(failed)? {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Err(LockError::Cancelled)
        }
        KeyCredentialStatus::NotFound => Err(LockError::Unavailable(
            "KCIKTV's Windows Hello key is gone".into(),
        )),
        KeyCredentialStatus::SecurityDeviceLocked => Err(LockError::Failed(
            "the security device is locked; try again later".into(),
        )),
        other => Err(LockError::Failed(format!(
            "Windows Hello failed ({})",
            other.0
        ))),
    }
}

/// Signs `challenge` with KCIKTV's Hello key; `create` makes a new key first (turning the lock on).
pub fn sign(challenge: &[u8], create: bool) -> Result<Vec<u8>, LockError> {
    let name = HSTRING::from(NAME);
    let _front = Front::watch();
    let opened = if create {
        KeyCredentialManager::RequestCreateAsync(
            &name,
            KeyCredentialCreationOption::ReplaceExisting,
        )
    } else {
        KeyCredentialManager::OpenAsync(&name)
    }
    .and_then(|op| op.get())
    .map_err(failed)?;
    check(opened.Status())?;
    let credential = opened.Credential().map_err(failed)?;
    let data = CryptographicBuffer::CreateFromByteArray(challenge).map_err(failed)?;
    let signed = credential
        .RequestSignAsync(&data)
        .and_then(|op| op.get())
        .map_err(failed)?;
    check(signed.Status())?;
    let buffer = signed.Result().map_err(failed)?;
    let mut bytes = windows::core::Array::<u8>::new();
    CryptographicBuffer::CopyToByteArray(&buffer, &mut bytes).map_err(failed)?;
    if bytes.is_empty() {
        return Err(LockError::Failed(
            "Windows Hello returned no signature".into(),
        ));
    }
    Ok(bytes.to_vec())
}

/// Removes KCIKTV's Hello key (no prompt).
pub fn delete() {
    if let Err(e) = KeyCredentialManager::DeleteAsync(&HSTRING::from(NAME)).and_then(|op| op.get())
    {
        log::debug!("vault: removing the Windows Hello key: {}", e.message());
    }
}

/// Brings the Hello dialog to the front while alive: owned by a system broker, it can open behind our window.
struct Front(Arc<AtomicBool>);

impl Front {
    fn watch() -> Front {
        use windows::Win32::UI::WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, FindWindowW, SetForegroundWindow,
        };
        let done = Arc::new(AtomicBool::new(false));
        // SAFETY: lets the broker process take the foreground from us (we are in front).
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
        let stop = done.clone();
        std::thread::spawn(move || {
            // Up to 10 s for the dialog to appear.
            for _ in 0..100 {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                // SAFETY: looks a window up by class name and raises it; no pointers kept.
                unsafe {
                    if let Ok(dialog) =
                        FindWindowW(windows::core::w!("Credential Dialog Xaml Host"), None)
                    {
                        if !dialog.is_invalid() {
                            let _ = SetForegroundWindow(dialog);
                            return;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        Front(done)
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

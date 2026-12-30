//! The app's config dir, private file writes, and reading pre-vault secrets (DPAPI on Windows, as-is
//! elsewhere) so they can move into the vault.

use std::path::{Path, PathBuf};

/// `<config dir>/KCIKTV` (`%APPDATA%\KCIKTV` on Windows), created on demand.
/// The folder name under the config and cache dirs. Demo mode (`KCIKTV_DEMO_SERVER`, made-up data for
/// screenshots) keeps out of the real profile: its own accounts, settings and caches.
pub fn app_dir_name() -> &'static str {
    if kciktv_core::http::demo_server().is_some() { "KCIKTV-demo" } else { "KCIKTV" }
}

pub fn config_dir() -> Option<PathBuf> {
    let dir = dirs::config_dir()?.join(app_dir_name());
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Encrypts `plain` for the signed-in Windows user (DPAPI): holds the vault key when the app lock is off.
#[cfg(windows)]
pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            windows::core::w!("KCIKTV"),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .ok()?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
        Some(bytes)
    }
}

#[cfg(windows)]
pub fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: sealed.len() as u32,
        pbData: sealed.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .ok()?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        // Wipe DPAPI's plaintext copy before freeing it.
        std::ptr::write_bytes(output.pbData, 0, output.cbData as usize);
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
        Some(bytes)
    }
}

/// A secret in the pre-vault format (DPAPI on Windows; as-is elsewhere).
pub fn legacy_open(sealed: &[u8]) -> Option<Vec<u8>> {
    #[cfg(windows)]
    return unprotect(sealed);
    #[cfg(not(windows))]
    Some(sealed.to_vec())
}

/// [`legacy_open`] of a hex string (the pre-vault format of `accounts.json` and `settings.json`).
pub fn legacy_open_string(hex: &str) -> Option<String> {
    String::from_utf8(legacy_open(&from_hex(hex)?)?).ok()
}

/// Writes `bytes` so only the current user can read them (0600 outside Windows).
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(bytes)?;
    }
    #[cfg(not(unix))]
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_legacy_round_trip() {
        assert_eq!(
            from_hex(&to_hex(&[0, 1, 254, 255])).unwrap(),
            vec![0, 1, 254, 255]
        );
        assert_eq!(from_hex("abc"), None);
        #[cfg(windows)]
        let sealed = to_hex(&protect(b"Bearer abc").unwrap());
        #[cfg(not(windows))]
        let sealed = to_hex(b"Bearer abc");
        assert_eq!(legacy_open_string(&sealed).as_deref(), Some("Bearer abc"));
    }
}

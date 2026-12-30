//! macOS: the vault key in the login Keychain, and Touch ID / Mac password for the app lock. The lock checks
//! LocalAuthentication before reading the item: unsigned apps can't use `userPresence` access-controlled items.

use super::LockError;
use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_foundation::{NSError, NSString};
use objc2_local_authentication::{LAContext, LAError, LAPolicy};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

const SERVICE: &str = "KCIKTV";
const ACCOUNT: &str = "vault-key";
/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;

pub fn store_key(key: &[u8]) -> Result<(), String> {
    set_generic_password(SERVICE, ACCOUNT, key).map_err(|e| format!("Keychain: {e}"))
}

pub fn load_key() -> Result<Option<Vec<u8>>, String> {
    match get_generic_password(SERVICE, ACCOUNT) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(format!("Keychain: {e}")),
    }
}

pub fn delete_key() {
    let _ = delete_generic_password(SERVICE, ACCOUNT);
}

/// Touch ID or the Mac password can verify the user.
pub fn owner_auth_available() -> bool {
    // SAFETY: a fresh context, asked a yes/no question on this thread.
    unsafe {
        LAContext::new()
            .canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthentication)
            .is_ok()
    }
}

/// Shows the Touch ID / password prompt with `reason` and waits for the answer.
pub fn verify_owner(reason: &str) -> Result<(), LockError> {
    // SAFETY: the context lives until the reply came (it is dropped after `recv`).
    let context = unsafe { LAContext::new() };
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), isize>>();
    let reply = RcBlock::new(move |ok: Bool, error: *mut NSError| {
        let result = if ok.as_bool() {
            Ok(())
        } else if error.is_null() {
            Err(0)
        } else {
            // SAFETY: a valid NSError for the duration of the callback.
            Err(unsafe { (*error).code() })
        };
        let _ = tx.send(result);
    });
    let reason = NSString::from_str(if reason.trim().is_empty() {
        "unlock KCIKTV"
    } else {
        reason
    });
    // SAFETY: the reply block only sends on a channel, so it may run on any queue.
    unsafe {
        context.evaluatePolicy_localizedReason_reply(
            LAPolicy::DeviceOwnerAuthentication,
            &reason,
            &reply,
        )
    };
    let answer = rx
        .recv()
        .map_err(|_| LockError::Failed("LocalAuthentication didn't answer".into()))?;
    drop(context);
    match answer {
        Ok(()) => Ok(()),
        Err(code)
            if [
                LAError::UserCancel.0,
                LAError::SystemCancel.0,
                LAError::AppCancel.0,
                LAError::UserFallback.0,
            ]
            .contains(&code) =>
        {
            Err(LockError::Cancelled)
        }
        Err(code) if code == LAError::PasscodeNotSet.0 => Err(LockError::Unavailable(
            "this Mac has no password set".into(),
        )),
        Err(code) if code == LAError::AuthenticationFailed.0 => {
            Err(LockError::Failed("the Mac didn't recognise you".into()))
        }
        Err(code) => Err(LockError::Failed(format!(
            "LocalAuthentication error {code}"
        ))),
    }
}

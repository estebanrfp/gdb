//! Consuming libgenosdb's IDENTITY LIFECYCLE through the C ABI.
//!
//! The page's verbs, mapped honestly — what protects the key natively is
//! NOT WebAuthn but the OS credential store (Keychain / Credential
//! Manager / Secret Service), optionally behind the machine's biometric
//! gate. Same guarantee: the key is never at rest in the clear.
//!
//! | browser                                    | here                       |
//! |--------------------------------------------|----------------------------|
//! | `startNewUserRegistration()` + display     | [`generate`]               |
//! | `loginOrRecoverUserWithMnemonic(phrase)`   | [`sm_address`] + [`Db::open`] |
//! | `protectCurrentIdentityWithWebAuthn()`     | [`vault_protect`]          |
//! | `loginCurrentUserWithWebAuthn()`           | [`vault_unlock_biometric`] |
//! | `hasWebAuthnHardwareRegistration`          | [`vault_status`]           |
//! | forget the stored identity                 | [`vault_forget`]           |

use std::ffi::{c_char, c_int, CStr, CString};

#[repr(C)]
pub struct GdbHandle {
    _opaque: [u8; 0],
}

extern "C" {
    fn gdb_open(cfg_json: *const c_char) -> *mut GdbHandle;
    fn gdb_close(h: *mut GdbHandle);
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_sm_address(private_key: *const c_char) -> *mut c_char;
    fn gdb_sm_generate() -> *mut c_char;
    fn gdb_vault_protect(
        service: *const c_char,
        account: *const c_char,
        private_key: *const c_char,
        passphrase: *const c_char,
    ) -> c_int;
    fn gdb_vault_unlock(
        service: *const c_char,
        account: *const c_char,
        passphrase: *const c_char,
    ) -> *mut c_char;
    fn gdb_vault_unlock_biometric(
        service: *const c_char,
        account: *const c_char,
        passphrase: *const c_char,
        reason: *const c_char,
    ) -> *mut c_char;
    fn gdb_vault_status(service: *const c_char, account: *const c_char) -> c_int;
    fn gdb_vault_forget(service: *const c_char, account: *const c_char) -> c_int;
    fn gdb_free_string(s: *mut c_char);
    fn gdb_last_error() -> *const c_char;
    fn gdb_version() -> *const c_char;
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(gdb_last_error()) }
        .to_string_lossy()
        .into_owned()
}

fn take_string(raw: *mut c_char) -> Option<String> {
    if raw.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    unsafe { gdb_free_string(raw) };
    Some(s)
}

pub fn version() -> String {
    unsafe { CStr::from_ptr(gdb_version()) }
        .to_string_lossy()
        .into_owned()
}

/// `new Wallet(phrase).address` — validate a phrase without opening.
pub fn sm_address(private_key: &str) -> Result<String, String> {
    let key = CString::new(private_key).map_err(|e| e.to_string())?;
    take_string(unsafe { gdb_sm_address(key.as_ptr()) }).ok_or_else(last_error)
}

/// A fresh identity: `(mnemonic, address)`. Show the words ONCE.
pub fn generate() -> Result<(String, String), String> {
    let raw = take_string(unsafe { gdb_sm_generate() }).ok_or_else(last_error)?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    Ok((
        parsed["mnemonic"].as_str().unwrap_or_default().to_string(),
        parsed["address"].as_str().unwrap_or_default().to_string(),
    ))
}

fn c(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|e| e.to_string())
}

/// Store the identity in the OS credential store (no extra passphrase:
/// the store itself — and the biometric gate at unlock — is the shield,
/// which is the page's passkey arrangement translated).
pub fn vault_protect(service: &str, account: &str, private_key: &str) -> Result<(), String> {
    let (service, account, key) = (c(service)?, c(account)?, c(private_key)?);
    match unsafe {
        gdb_vault_protect(service.as_ptr(), account.as_ptr(), key.as_ptr(), std::ptr::null())
    } {
        0 => Ok(()),
        _ => Err(last_error()),
    }
}

/// Unlock behind the machine's biometric gate (the library itself falls
/// back to the plain store ONLY on machines without a gate — cancelling
/// an existing gate means not entering). Returns `(address, private_key)`.
pub fn vault_unlock(service: &str, account: &str, reason: &str) -> Result<(String, String), String> {
    let (service, account, reason) = (c(service)?, c(account)?, c(reason)?);
    let raw = take_string(unsafe {
        gdb_vault_unlock_biometric(
            service.as_ptr(),
            account.as_ptr(),
            std::ptr::null(),
            reason.as_ptr(),
        )
    })
    .ok_or_else(last_error)?;
    let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    Ok((
        parsed["address"].as_str().unwrap_or_default().to_string(),
        parsed["privateKey"].as_str().unwrap_or_default().to_string(),
    ))
}

/// Is an identity stored on this device?
pub fn vault_status(service: &str, account: &str) -> bool {
    match (c(service), c(account)) {
        (Ok(service), Ok(account)) => {
            let status = unsafe { gdb_vault_status(service.as_ptr(), account.as_ptr()) };
            status == 1
        }
        _ => false,
    }
}

/// Forget the stored identity — idempotent.
pub fn vault_forget(service: &str, account: &str) -> Result<(), String> {
    let (service, account) = (c(service)?, c(account)?);
    match unsafe { gdb_vault_forget(service.as_ptr(), account.as_ptr()) } {
        0 => Ok(()),
        _ => Err(last_error()),
    }
}

/// The handle, held safely: owned by one thread, closed on drop.
pub struct Db(*mut GdbHandle);

impl Db {
    /// The page's boot: `gdb("genosdb-webauthn-demo", { rtc: true, sm: {
    /// superAdmins } })` plus this session's identity.
    pub fn open(
        name: &str,
        relays: &[String],
        private_key: &str,
        super_admins: &[&str],
    ) -> Result<Self, String> {
        let mut cfg = serde_json::json!({
            "name": name,
            "sm": { "privateKey": private_key, "superAdmins": super_admins },
        });
        if relays.is_empty() {
            cfg["rtc"] = serde_json::json!(true);
        } else {
            cfg["relayUrls"] = serde_json::json!(relays);
        }
        let cfg = CString::new(cfg.to_string()).unwrap();
        let handle = unsafe { gdb_open(cfg.as_ptr()) };
        if handle.is_null() {
            return Err(last_error());
        }
        Ok(Self(handle))
    }

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { gdb_close(self.0) };
    }
}

//! Consuming libgenosdb's SECURITY MANAGER surface through the C ABI.
//!
//! The browser's `sm` block rides the open cfg with its own key names —
//! identity, constitution, governance rules — and from there every write
//! is signed and every incoming op verified. The ladder itself runs
//! inside the library (the reference's 4-second cycle) for the handle's
//! lifetime. Same five rules as any FFI consumer: declare, own the
//! handle on one thread, copy-and-free strings, check `gdb_last_error`,
//! forward events into a channel.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::mpsc::Sender;

#[repr(C)]
pub struct GdbHandle {
    _opaque: [u8; 0],
}

type GdbEventCallback = unsafe extern "C" fn(*const c_char, *mut c_void);

extern "C" {
    fn gdb_open(cfg_json: *const c_char) -> *mut GdbHandle;
    fn gdb_close(h: *mut GdbHandle);
    fn gdb_put(h: *mut GdbHandle, value_json: *const c_char, id: *const c_char) -> *mut c_char;
    fn gdb_map(h: *mut GdbHandle, opts_json: *const c_char) -> *mut c_char;
    fn gdb_map_watch(
        h: *mut GdbHandle,
        opts_json: *const c_char,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> i64;
    fn gdb_announce(h: *mut GdbHandle) -> c_int;
    fn gdb_resync(h: *mut GdbHandle) -> c_int;
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_sm_address(private_key: *const c_char) -> *mut c_char;
    fn gdb_set_event_callback(
        h: *mut GdbHandle,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> c_int;
    fn gdb_free_string(s: *mut c_char);
    fn gdb_last_error() -> *const c_char;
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

/// `new Wallet(phrase).address` — validate an identity and learn its
/// address without opening anything.
pub fn sm_address(private_key: &str) -> Result<String, String> {
    let key = CString::new(private_key).map_err(|e| e.to_string())?;
    take_string(unsafe { gdb_sm_address(key.as_ptr()) }).ok_or_else(last_error)
}

/// The handle, held safely: owned by one thread, closed on drop.
pub struct Db(*mut GdbHandle);

impl Db {
    /// The browser's own call, verbatim:
    /// `gdb(name, { rtc, sm: { privateKey, superAdmins, governanceRules } })`.
    pub fn open(
        name: &str,
        relays: &[String],
        private_key: &str,
        super_admins: &[&str],
        governance_rules: serde_json::Value,
    ) -> Result<Self, String> {
        let mut cfg = serde_json::json!({
            "name": name,
            "sm": {
                "privateKey": private_key,
                "superAdmins": super_admins,
                "governanceRules": governance_rules,
            },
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

    /// `db.put(value, id)` — signed by the session identity.
    pub fn put(&self, value: &serde_json::Value, id: &str) -> Option<String> {
        let value = CString::new(value.to_string()).ok()?;
        let id = CString::new(id).ok()?;
        take_string(unsafe { gdb_put(self.0, value.as_ptr(), id.as_ptr()) })
    }

    /// `db.map({ query: {} })` — the one-shot half, kept beside the
    /// reactive one so the didactic surface shows both.
    #[allow(dead_code)]
    pub fn map_all(&self) -> Vec<(String, serde_json::Value)> {
        let Some(raw) = take_string(unsafe { gdb_map(self.0, std::ptr::null()) }) else {
            return Vec::new();
        };
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return Vec::new();
        };
        parsed["results"]
            .as_array()
            .map(|nodes| {
                nodes
                    .iter()
                    .filter_map(|node| {
                        Some((
                            node["id"].as_str()?.to_string(),
                            node.get("value").cloned().unwrap_or_default(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `db.map(options, callback)` — the reactive half: initial results
    /// first (`action: "initial"`), then every change the engine applies,
    /// query-filtered by the engine itself. The page's own subscription.
    pub fn map_watch(
        &self,
        opts_json: Option<&str>,
        tx: Sender<serde_json::Value>,
    ) -> Result<(), String> {
        unsafe extern "C" fn trampoline(event_json: *const c_char, user_data: *mut c_void) {
            let tx = &*(user_data as *const Sender<serde_json::Value>);
            if let Ok(text) = CStr::from_ptr(event_json).to_str() {
                if let Ok(parsed) = serde_json::from_str(text) {
                    let _ = tx.send(parsed);
                }
            }
        }
        let user_data = Box::into_raw(Box::new(tx)) as *mut c_void;
        let opts = opts_json.and_then(|o| CString::new(o).ok());
        let opts_ptr = opts.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        let id = unsafe { gdb_map_watch(self.0, opts_ptr, trampoline, user_data) };
        if id > 0 {
            Ok(())
        } else {
            Err(last_error())
        }
    }

    pub fn announce(&self) {
        unsafe { gdb_announce(self.0) };
    }

    pub fn resync(&self) {
        unsafe { gdb_resync(self.0) };
    }

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }

    /// Forward every room event (the full JSON) into `tx`.
    pub fn events_into(&self, tx: Sender<String>) -> Result<(), String> {
        unsafe extern "C" fn trampoline(event_json: *const c_char, user_data: *mut c_void) {
            let tx = &*(user_data as *const Sender<String>);
            if let Ok(json) = CStr::from_ptr(event_json).to_str() {
                let _ = tx.send(json.to_string());
            }
        }
        let user_data = Box::into_raw(Box::new(tx)) as *mut c_void;
        match unsafe { gdb_set_event_callback(self.0, trampoline, user_data) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { gdb_close(self.0) };
    }
}

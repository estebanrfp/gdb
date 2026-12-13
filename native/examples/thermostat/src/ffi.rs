//! The public C ABI, bound by hand — the whole dependency of this app.
//!
//! The slice a synced IoT dial needs: `put`, the REACTIVE `get`
//! (`gdb_get_watch` — the browser's `db.get(id, callback)`), and the room
//! surface for the peer counter. Same five rules as every example: pass
//! CStrings, free returned strings, check `gdb_last_error`, hand callbacks
//! a leaked closure, let one thread own the handle.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

#[repr(C)]
pub struct GdbHandle {
    _private: [u8; 0],
}

type GdbCallback = unsafe extern "C" fn(*const c_char, *mut c_void);

/// What the trampolines hand the app — a boxed closure the library's
/// thread calls directly; the app chooses where the event goes.
type Sink = Box<dyn Fn(String) + Send>;

extern "C" {
    fn gdb_open(cfg_json: *const c_char) -> *mut GdbHandle;
    fn gdb_close(h: *mut GdbHandle);
    fn gdb_put(h: *mut GdbHandle, value_json: *const c_char, id: *const c_char) -> *mut c_char;
    fn gdb_get_watch(
        h: *mut GdbHandle,
        id: *const c_char,
        callback: GdbCallback,
        user_data: *mut c_void,
    ) -> i64;
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_set_event_callback(
        h: *mut GdbHandle,
        callback: GdbCallback,
        user_data: *mut c_void,
    ) -> c_int;
    fn gdb_free_string(s: *mut c_char);
    fn gdb_last_error() -> *const c_char;
    fn gdb_version() -> *const c_char;
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(gdb_last_error()) }
        .to_string_lossy()
        .into_owned()
}

unsafe fn take_string(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let owned = CStr::from_ptr(ptr).to_string_lossy().into_owned();
    gdb_free_string(ptr);
    Some(owned)
}

/// The handle, held safely: owned by one thread, closed on drop.
pub struct Db(*mut GdbHandle);

impl Db {
    /// `gdb('thermostat-sync', { rtc: true })` — the page's own room — or
    /// explicit relays for a local test rig. Empty list = the published relays.
    pub fn open(name: &str, relays: &[String]) -> Result<Self, String> {
        let cfg = if relays.is_empty() {
            serde_json::json!({ "name": name, "rtc": true })
        } else {
            serde_json::json!({ "name": name, "relayUrls": relays })
        };
        let cfg = CString::new(cfg.to_string()).map_err(|e| e.to_string())?;
        let handle = unsafe { gdb_open(cfg.as_ptr()) };
        if handle.is_null() {
            return Err(last_error());
        }
        Ok(Self(handle))
    }

    pub fn version() -> String {
        unsafe { CStr::from_ptr(gdb_version()) }
            .to_string_lossy()
            .into_owned()
    }

    pub fn put(&self, value: &serde_json::Value, id: &str) -> Result<(), String> {
        let value = CString::new(value.to_string()).map_err(|e| e.to_string())?;
        let id = CString::new(id).map_err(|e| e.to_string())?;
        match unsafe { take_string(gdb_put(self.0, value.as_ptr(), id.as_ptr())) } {
            Some(_) => Ok(()),
            None => Err(last_error()),
        }
    }

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }

    /// `db.get(id, callback)` — the reactive read. The sink receives the
    /// node JSON, or `null` when this peer does not hold the node yet (the
    /// watch stays and fires when it arrives) or when a node once held is
    /// removed (the watch then ends). Returns the watch id.
    pub fn get_watch(
        &self,
        id: &str,
        sink: impl Fn(serde_json::Value) + Send + 'static,
    ) -> Result<i64, String> {
        unsafe extern "C" fn trampoline(node_json: *const c_char, user_data: *mut c_void) {
            let sink = &*(user_data as *const Sink);
            if let Ok(text) = CStr::from_ptr(node_json).to_str() {
                sink(text.to_string());
            }
        }
        let sink: Sink = Box::new(move |text: String| {
            if let Ok(parsed) = serde_json::from_str(&text) {
                sink(parsed);
            }
        });
        let user_data = Box::into_raw(Box::new(sink)) as *mut c_void;
        let id = CString::new(id).map_err(|e| e.to_string())?;
        match unsafe { gdb_get_watch(self.0, id.as_ptr(), trampoline, user_data) } {
            n if n > 0 => Ok(n),
            _ => Err(last_error()),
        }
    }

    /// Room events — presence for the peer counter.
    pub fn on_event(&self, sink: impl Fn(String) + Send + 'static) -> Result<(), String> {
        unsafe extern "C" fn trampoline(event_json: *const c_char, user_data: *mut c_void) {
            let sink = &*(user_data as *const Sink);
            if let Ok(json) = CStr::from_ptr(event_json).to_str() {
                sink(json.to_string());
            }
        }
        let user_data = Box::into_raw(Box::new(Box::new(sink) as Sink)) as *mut c_void;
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

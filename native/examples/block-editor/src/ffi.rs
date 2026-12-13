//! The public C ABI, bound by hand — the whole dependency of this app.
//!
//! Copy this file into your own project and you have GenosDB in Rust: the
//! five rules are the same everywhere — pass CStrings, free returned
//! strings with `gdb_free_string`, check `gdb_last_error` on failure, hand
//! callbacks a leaked closure, and let one thread own the handle.
//!
//! This slice is what a collaborative editor needs: the graph verbs
//! (`put`/`remove`/`get`), the reactive query (`map_watch`), and the
//! ephemeral lane (`channel_open`/`channel_send`) that carries awareness
//! without ever touching the database.

use std::ffi::{c_char, c_int, c_void, CStr, CString};

#[repr(C)]
pub struct GdbHandle {
    _private: [u8; 0],
}

type GdbEventCallback = unsafe extern "C" fn(*const c_char, *mut c_void);

/// What the trampolines hand the app. A boxed closure instead of a channel:
/// the library's thread calls it directly, so the app chooses where the
/// event goes — one shared queue here, so a local write wakes the worker as
/// fast as a remote one does.
type EventSink = Box<dyn Fn(String) + Send>;
type ChangeSink = Box<dyn Fn(serde_json::Value) + Send>;

extern "C" {
    fn gdb_open(cfg_json: *const c_char) -> *mut GdbHandle;
    fn gdb_close(h: *mut GdbHandle);
    fn gdb_put(h: *mut GdbHandle, value_json: *const c_char, id: *const c_char) -> *mut c_char;
    fn gdb_get(h: *mut GdbHandle, id: *const c_char) -> *mut c_char;
    fn gdb_remove(h: *mut GdbHandle, id: *const c_char) -> c_int;
    fn gdb_map_watch(
        h: *mut GdbHandle,
        opts_json: *const c_char,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> i64;
    fn gdb_channel_open(h: *mut GdbHandle, name: *const c_char) -> c_int;
    fn gdb_channel_send(
        h: *mut GdbHandle,
        name: *const c_char,
        payload_json: *const c_char,
    ) -> c_int;
    fn gdb_channel_send_to(
        h: *mut GdbHandle,
        name: *const c_char,
        targets_json: *const c_char,
        payload_json: *const c_char,
    ) -> c_int;
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_peer_id(h: *mut GdbHandle) -> *mut c_char;
    fn gdb_set_event_callback(
        h: *mut GdbHandle,
        callback: GdbEventCallback,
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

/// Take ownership of a string the library allocated, then free it there.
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
    /// `gdb('blockEditor', { rtc: true })` — the page's own room — or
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

    /// `db.put(value, id?)` — returns the node id (minted when id is None).
    pub fn put(&self, value: &serde_json::Value, id: Option<&str>) -> Result<String, String> {
        let value = CString::new(value.to_string()).map_err(|e| e.to_string())?;
        let id = id.map(|i| CString::new(i).unwrap());
        let id_ptr = id.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        match unsafe { take_string(gdb_put(self.0, value.as_ptr(), id_ptr)) } {
            Some(id) => Ok(id),
            None => Err(last_error()),
        }
    }

    /// `db.get(id)` — the node's value, or None when it is absent.
    pub fn get(&self, id: &str) -> Option<serde_json::Value> {
        let id = CString::new(id).ok()?;
        let raw = unsafe { take_string(gdb_get(self.0, id.as_ptr()))? };
        let parsed: serde_json::Value = serde_json::from_str(&raw).ok()?;
        parsed.get("value").cloned()
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let id = CString::new(id).map_err(|e| e.to_string())?;
        match unsafe { gdb_remove(self.0, id.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }

    /// This peer's own session id — the identity awareness travels under.
    pub fn peer_id(&self) -> String {
        unsafe { take_string(gdb_peer_id(self.0)) }.unwrap_or_default()
    }

    /// `db.room.channel(name)` — idempotent; inbound payloads then arrive
    /// as `channelMessage` events.
    pub fn channel_open(&self, name: &str) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_open(self.0, name.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// `channel.send(data)` — reaches every connected peer holding the
    /// channel open.
    pub fn channel_send(&self, name: &str, payload: &serde_json::Value) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let payload = CString::new(payload.to_string()).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_send(self.0, name.as_ptr(), payload.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// `channel.send(data, peerId)` — ONE peer: how the page hands a
    /// newcomer the current caret on `peer:join`, and nobody else.
    pub fn channel_send_to(
        &self,
        name: &str,
        peer_id: &str,
        payload: &serde_json::Value,
    ) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let target = CString::new(peer_id).map_err(|e| e.to_string())?;
        let payload = CString::new(payload.to_string()).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_send_to(self.0, name.as_ptr(), target.as_ptr(), payload.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// Room events — presence and every inbound channel message.
    pub fn on_event(&self, sink: impl Fn(String) + Send + 'static) -> Result<(), String> {
        unsafe extern "C" fn trampoline(event_json: *const c_char, user_data: *mut c_void) {
            let sink = &*(user_data as *const EventSink);
            if let Ok(json) = CStr::from_ptr(event_json).to_str() {
                sink(json.to_string());
            }
        }
        let user_data = Box::into_raw(Box::new(Box::new(sink) as EventSink)) as *mut c_void;
        match unsafe { gdb_set_event_callback(self.0, trampoline, user_data) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// `db.map(options, callback)` — initial results first (`action:
    /// "initial"`), then every change the engine applies, query-filtered.
    /// The sink is leaked on purpose: it must outlive us up to `gdb_close`.
    pub fn map_watch(
        &self,
        opts_json: Option<&str>,
        sink: impl Fn(serde_json::Value) + Send + 'static,
    ) -> Result<(), String> {
        unsafe extern "C" fn trampoline(event_json: *const c_char, user_data: *mut c_void) {
            let sink = &*(user_data as *const ChangeSink);
            if let Ok(text) = CStr::from_ptr(event_json).to_str() {
                if let Ok(parsed) = serde_json::from_str(text) {
                    sink(parsed);
                }
            }
        }
        let user_data = Box::into_raw(Box::new(Box::new(sink) as ChangeSink)) as *mut c_void;
        let opts = opts_json.and_then(|o| CString::new(o).ok());
        let opts_ptr = opts.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        match unsafe { gdb_map_watch(self.0, opts_ptr, trampoline, user_data) } {
            id if id > 0 => Ok(()),
            _ => Err(last_error()),
        }
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { gdb_close(self.0) };
    }
}

//! The public C ABI, bound by hand — the whole dependency of this app.
//!
//! Copy this file into your own project and you have GenosDB in Rust: the
//! five rules are the same everywhere — pass CStrings, free returned
//! strings with `gdb_free_string`, check `gdb_last_error` on failure, hand
//! callbacks a leaked closure, and let one thread own the handle.
//!
//! This slice is what a two-player game needs: the ephemeral lane
//! (`channel_open`/`channel_send`) that carries every move, presence
//! (`connected_peers`) and the event callback — the graph is never
//! touched.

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

extern "C" {
    fn gdb_open(cfg_json: *const c_char) -> *mut GdbHandle;
    fn gdb_close(h: *mut GdbHandle);
    fn gdb_channel_open(h: *mut GdbHandle, name: *const c_char) -> c_int;
    fn gdb_channel_send(
        h: *mut GdbHandle,
        name: *const c_char,
        payload_json: *const c_char,
    ) -> c_int;
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_set_event_callback(
        h: *mut GdbHandle,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> c_int;
    fn gdb_last_error() -> *const c_char;
    fn gdb_version() -> *const c_char;
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(gdb_last_error()) }
        .to_string_lossy()
        .into_owned()
}


/// The handle, held safely: owned by one thread, closed on drop.
pub struct Db(*mut GdbHandle);

impl Db {
    /// `gdb('tic-tac-toe', { rtc: true })` — the page's own room — or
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

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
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
    /// channel open. (`gdb_channel_send_to` addresses one peer or a list;
    /// this page only ever broadcasts.)
    pub fn channel_send(&self, name: &str, payload: &serde_json::Value) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let payload = CString::new(payload.to_string()).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_send(self.0, name.as_ptr(), payload.as_ptr()) } {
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
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { gdb_close(self.0) };
    }
}

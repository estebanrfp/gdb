//! Consuming libgenosdb's CHANNEL surface through the C ABI.
//!
//! The todolist example shows the graph surface (put/get/map); this one
//! shows the ephemeral lane: `gdb_channel_open` + `gdb_channel_send`, with
//! every inbound payload arriving through the event callback as a
//! `channelMessage` that carries the parsed JSON. Same five rules as any
//! FFI consumer: declare, own the handle on one thread, copy-and-free
//! strings, check `gdb_last_error`, forward events into a channel.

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
    fn gdb_channel_open(h: *mut GdbHandle, name: *const c_char) -> c_int;
    fn gdb_channel_send(
        h: *mut GdbHandle,
        name: *const c_char,
        payload_json: *const c_char,
    ) -> c_int;
    fn gdb_announce(h: *mut GdbHandle) -> c_int;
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
    /// `gdb('cursormove', { rtc: true })` — or explicit relays for a local
    /// test rig. Empty list = the published relays, the page's own rooms.
    pub fn open(name: &str, relays: &[String]) -> Result<Self, String> {
        let cfg = if relays.is_empty() {
            serde_json::json!({ "name": name, "rtc": true })
        } else {
            serde_json::json!({ "name": name, "relayUrls": relays })
        };
        let cfg = CString::new(cfg.to_string()).unwrap();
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

    /// `db.room.channel(name)` — idempotent; inbound payloads then arrive
    /// through the event callback.
    pub fn channel_open(&self, name: &str) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_open(self.0, name.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// `channel.send(data)`.
    pub fn channel_send(&self, name: &str, payload: &serde_json::Value) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let payload = CString::new(payload.to_string()).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_send(self.0, name.as_ptr(), payload.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// Re-announce on the room topic — presence is announce-driven, and a
    /// browser that joined first only dials peers it keeps hearing.
    pub fn announce(&self) {
        unsafe { gdb_announce(self.0) };
    }

    /// Forward every room event (the full JSON) into `tx`. The callback
    /// fires on the library's thread; the sender is leaked on purpose — it
    /// must outlive us right up to `gdb_close`.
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

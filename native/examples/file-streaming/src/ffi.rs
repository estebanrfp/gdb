//! Consuming libgenosdb's FILE surface through the C ABI.
//!
//! The cursor example shows plain channel payloads; this one shows the
//! file lane: `gdb_channel_send_file` streams a file from disk, the
//! sender watches `fileSendProgress` events, the receiver watches
//! `channelProgress` ticks (the meta — filename, type — arrives with the
//! first frame, before the bytes) and finally the `channelMessage`
//! carrying the whole payload and its meta. Same five rules as any FFI
//! consumer: declare, own the handle on one thread, copy-and-free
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
    fn gdb_channel_send_file(
        h: *mut GdbHandle,
        name: *const c_char,
        path: *const c_char,
        meta_json: *const c_char,
        targets_json: *const c_char,
    ) -> c_int;
    fn gdb_announce(h: *mut GdbHandle) -> c_int;
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_set_event_callback(
        h: *mut GdbHandle,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> c_int;
    fn gdb_last_error() -> *const c_char;
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(gdb_last_error()) }
        .to_string_lossy()
        .into_owned()
}

/// The handle, held safely: owned by one thread, closed on drop.
pub struct Db(*mut GdbHandle);

impl Db {
    /// `gdb('file-room', { rtc: true })` — or explicit relays for a local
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

    /// `db.room.channel(name)` — idempotent; inbound payloads and progress
    /// ticks then arrive through the event callback.
    pub fn channel_open(&self, name: &str) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_open(self.0, name.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// `channel.sendFile(bytes, meta)` — the library reads the path and
    /// streams it to every peer with the channel open (the last argument
    /// narrows it to `targets`; NULL = everyone); delivery ticks arrive as
    /// `fileSendProgress` events.
    pub fn channel_send_file(
        &self,
        name: &str,
        path: &str,
        meta: &serde_json::Value,
    ) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let path = CString::new(path).map_err(|e| e.to_string())?;
        let meta = CString::new(meta.to_string()).map_err(|e| e.to_string())?;
        match unsafe {
            gdb_channel_send_file(
                self.0,
                name.as_ptr(),
                path.as_ptr(),
                meta.as_ptr(),
                std::ptr::null(),
            )
        } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// Re-announce on the room topic — presence is announce-driven.
    pub fn announce(&self) {
        unsafe { gdb_announce(self.0) };
    }

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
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

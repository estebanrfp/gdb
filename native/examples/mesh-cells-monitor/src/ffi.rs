//! Consuming libgenosdb for a Cellular Mesh peer through the C ABI.
//!
//! On top of the graph pattern (todolist) and the channel pattern (cursor),
//! this example uses the mesh surface: cells mode configured through the
//! browser's own cfg shape (`"rtc": {"cells": true}`), `gdb_mesh_send` for
//! room-wide chat, and the sealed topology reconstructed ENTIRELY from the
//! event callback (`meshState`, `meshPeerState`, `channelOpen`, `peerLeft`,
//! `meshMessage`) — the same events the browser monitors live on.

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
    fn gdb_map(h: *mut GdbHandle, opts_json: *const c_char) -> *mut c_char;
    fn gdb_mesh_send(h: *mut GdbHandle, data_json: *const c_char) -> c_int;
    fn gdb_resync(h: *mut GdbHandle) -> c_int;
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_peer_id(h: *mut GdbHandle) -> *mut c_char;
    fn gdb_set_event_callback(
        h: *mut GdbHandle,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> c_int;
    fn gdb_last_error() -> *const c_char;
    fn gdb_version() -> *const c_char;
    fn gdb_free_string(s: *mut c_char);
}

unsafe fn take_string(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
    gdb_free_string(ptr);
    Some(s)
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(gdb_last_error()) }
        .to_string_lossy()
        .into_owned()
}

/// The handle, held safely: owned by one thread, closed on drop.
pub struct Db(*mut GdbHandle);

impl Db {
    /// `gdb(name, { rtc: { cells: true } })` — Cellular Mesh on, the
    /// browser's published relays unless explicit ones are given. The peers
    /// of a room must agree on cells mode or they go deaf to each other.
    pub fn open(name: &str, relays: &[String]) -> Result<Self, String> {
        let rtc = if relays.is_empty() {
            serde_json::json!({ "cells": true })
        } else {
            serde_json::json!({ "cells": true, "relayUrls": relays })
        };
        let cfg = CString::new(serde_json::json!({ "name": name, "rtc": rtc }).to_string())
            .map_err(|e| e.to_string())?;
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

    /// Our own 20-char session id — the one other peers see in rosters.
    pub fn peer_id(&self) -> Option<String> {
        unsafe { take_string(gdb_peer_id(self.0)) }
    }

    /// `db.room.mesh.send(data)` — room-wide chat through the overlay.
    pub fn mesh_send(&self, data: &serde_json::Value) -> Result<(), String> {
        let data = CString::new(data.to_string()).map_err(|e| e.to_string())?;
        match unsafe { gdb_mesh_send(self.0, data.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// Re-ask every connected peer for state.
    pub fn resync(&self) {
        unsafe { gdb_resync(self.0) };
    }

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }

    /// How many nodes the local replica holds (`db.map().length`).
    pub fn nodes_held(&self) -> usize {
        let out = unsafe { gdb_map(self.0, std::ptr::null()) };
        let Some(json) = (unsafe { take_string(out) }) else {
            return 0;
        };
        serde_json::from_str::<serde_json::Value>(&json)
            .ok()
            .and_then(|v| v["results"].as_array().map(|r| r.len()))
            .unwrap_or(0)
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

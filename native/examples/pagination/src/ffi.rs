//! Consuming libgenosdb's GRAPH surface through the C ABI.
//!
//! The page's own verbs, verbatim:
//!
//! | browser                          | here              |
//! |----------------------------------|-------------------|
//! | `db.put(value, id)`              | [`Db::put`]       |
//! | `db.link(from, to)`              | [`Db::link`]      |
//! | `db.unlink(from, to)`  (genosdb 0.26.0)  | [`Db::unlink`]    |
//! | `db.remove(id)`                  | [`Db::remove`]    |
//! | `db.map({ query })`              | [`Db::map`]       |
//! | `db.map({}, callback)` (reactive)| [`Db::map_watch`] |
//!
//! `unlink` is `link`'s inverse: the directed edge goes, both nodes stay —
//! the source node itself is the record, so peers converge without any
//! tombstone.

use std::ffi::{c_char, c_int, CStr, CString};

#[repr(C)]
pub struct GdbHandle {
    _opaque: [u8; 0],
}


extern "C" {
    fn gdb_open(cfg_json: *const c_char) -> *mut GdbHandle;
    fn gdb_close(h: *mut GdbHandle);
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_put(h: *mut GdbHandle, value_json: *const c_char, id: *const c_char) -> *mut c_char;
    fn gdb_map(h: *mut GdbHandle, opts_json: *const c_char) -> *mut c_char;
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

/// The handle, held safely: owned by one thread, closed on drop.
pub struct Db(*mut GdbHandle);

impl Db {
    /// `gdb('blog-grid-persistent-db', { rtc: true })` — the page's own room — or
    /// explicit relays for a local test rig. Empty list = the published relays.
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

    /// `db.put(value, id?)` — returns the node id the engine minted.
    pub fn put(&self, value: &serde_json::Value, id: Option<&str>) -> Result<String, String> {
        let value = CString::new(value.to_string()).map_err(|e| e.to_string())?;
        let id = id.and_then(|i| CString::new(i).ok());
        let id_ptr = id.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        match take_string(unsafe { gdb_put(self.0, value.as_ptr(), id_ptr) }) {
            Some(id) => Ok(id),
            None => Err(last_error()),
        }
    }

    /// `db.room.getPeers().length`.
    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }

    /// `db.map(options)` — `None` is "everything". Returns the raw results
    /// array: `[{ id, value, edges, timestamp }, …]`.
    pub fn map(&self, opts_json: Option<&str>) -> Result<Vec<serde_json::Value>, String> {
        let opts = opts_json.and_then(|o| CString::new(o).ok());
        let opts_ptr = opts.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        let raw = take_string(unsafe { gdb_map(self.0, opts_ptr) }).ok_or_else(last_error)?;
        let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        Ok(parsed["results"].as_array().cloned().unwrap_or_default())
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { gdb_close(self.0) };
    }
}

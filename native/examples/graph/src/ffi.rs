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

use std::ffi::{c_char, c_int, c_void, CStr, CString};

#[repr(C)]
pub struct GdbHandle {
    _opaque: [u8; 0],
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
    fn gdb_remove(h: *mut GdbHandle, id: *const c_char) -> c_int;
    fn gdb_link(h: *mut GdbHandle, source_id: *const c_char, target_id: *const c_char) -> c_int;
    fn gdb_unlink(h: *mut GdbHandle, source_id: *const c_char, target_id: *const c_char) -> c_int;
    fn gdb_map(h: *mut GdbHandle, opts_json: *const c_char) -> *mut c_char;
    fn gdb_map_watch(
        h: *mut GdbHandle,
        opts_json: *const c_char,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> i64;
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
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
    /// `gdb('genosdb-graph', { rtc: true })` — the page's own open — or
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

    /// `db.put(value, id?)`.
    pub fn put(&self, value: &serde_json::Value, id: Option<&str>) -> Result<(), String> {
        let value = CString::new(value.to_string()).map_err(|e| e.to_string())?;
        let id = id.and_then(|i| CString::new(i).ok());
        let id_ptr = id.as_ref().map_or(std::ptr::null(), |c| c.as_ptr());
        match take_string(unsafe { gdb_put(self.0, value.as_ptr(), id_ptr) }) {
            Some(_) => Ok(()),
            None => Err(last_error()),
        }
    }

    /// `db.remove(id)`.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let id = CString::new(id).map_err(|e| e.to_string())?;
        match unsafe { gdb_remove(self.0, id.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// `db.link(from, to)`.
    pub fn link(&self, source: &str, target: &str) -> Result<(), String> {
        let s = CString::new(source).map_err(|e| e.to_string())?;
        let t = CString::new(target).map_err(|e| e.to_string())?;
        match unsafe { gdb_link(self.0, s.as_ptr(), t.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// `db.unlink(from, to)` — the edge goes, both nodes stay (genosdb 0.26.0).
    pub fn unlink(&self, source: &str, target: &str) -> Result<(), String> {
        let s = CString::new(source).map_err(|e| e.to_string())?;
        let t = CString::new(target).map_err(|e| e.to_string())?;
        match unsafe { gdb_unlink(self.0, s.as_ptr(), t.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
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

    /// `db.map(options, callback)` — the reactive half: initial results
    /// first (`action: "initial"`), then every change the engine applies,
    /// exactly the subscription the page paints from. The stream lives for
    /// the handle's lifetime here — this app watches one graph, start to
    /// finish.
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
        let id = unsafe { gdb_map_watch(self.0, opts_ptr, trampoline, user_data) };
        if id > 0 {
            Ok(())
        } else {
            Err(last_error())
        }
    }

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }

    /// Forward every room event (the full JSON) into `tx`.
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

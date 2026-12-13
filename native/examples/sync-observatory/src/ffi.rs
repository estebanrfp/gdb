//! Consuming libgenosdb through the C ABI — the pattern, in one file.
//!
//! This is a faithful Rust rendering of `include/genosdb.h`; any language
//! with an FFI does exactly these five things:
//!
//! 1. Declare the extern functions (here: the `extern "C"` block).
//! 2. Own the handle on ONE thread and call through it (the worker).
//! 3. Copy every returned string, then release it with `gdb_free_string`.
//! 4. Check `gdb_last_error()` when a call answers NULL / -1.
//! 5. Register the event callback once; it fires on the library's own
//!    thread, so forward into a channel and consume on your side.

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
    fn gdb_map(h: *mut GdbHandle, opts_json: *const c_char) -> *mut c_char;
    fn gdb_remove(h: *mut GdbHandle, id: *const c_char) -> c_int;
    fn gdb_connected_peers(h: *mut GdbHandle) -> c_int;
    fn gdb_set_event_callback(
        h: *mut GdbHandle,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> c_int;
    fn gdb_map_watch(
        h: *mut GdbHandle,
        opts_json: *const c_char,
        callback: GdbEventCallback,
        user_data: *mut c_void,
    ) -> i64;
    fn gdb_sync_stats(h: *mut GdbHandle) -> *mut c_char;
    fn gdb_clear(h: *mut GdbHandle) -> c_int;
    fn gdb_last_error() -> *const c_char;
    fn gdb_version() -> *const c_char;
    fn gdb_free_string(s: *mut c_char);
}

/// Copy a library-owned string and release the original.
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
    /// `gdb(name, { rtc: true })`, natively. `rtc: true` joins through
    /// the published relay list — the same rooms the browser reaches — or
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

    /// `db.put(value, id?)` — returns the node id.
    pub fn put(&self, value: &serde_json::Value, id: Option<&str>) -> Result<String, String> {
        let value = CString::new(value.to_string()).map_err(|e| e.to_string())?;
        let id_c = id.map(|i| CString::new(i).unwrap());
        let assigned = unsafe {
            gdb_put(
                self.0,
                value.as_ptr(),
                id_c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
            )
        };
        unsafe { take_string(assigned) }.ok_or_else(last_error)
    }

    /// `db.map(options?)` — nodes, as parsed JSON. `None` is everything in
    /// the engine's own order; pass the browser's option names to filter,
    /// sort or page (`{"query":…,"field":…,"order":…,"limit":…}`).
    pub fn map(&self, opts_json: Option<&str>) -> Result<Vec<serde_json::Value>, String> {
        let opts = opts_json.map(|o| CString::new(o).unwrap());
        let out = unsafe {
            gdb_map(
                self.0,
                opts.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
            )
        };
        let json = unsafe { take_string(out) }.ok_or_else(last_error)?;
        let parsed: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        Ok(parsed["results"].as_array().cloned().unwrap_or_default())
    }

    /// `db.remove(id)`.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let id = CString::new(id).map_err(|e| e.to_string())?;
        match unsafe { gdb_remove(self.0, id.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// Peers with an open transport right now.
    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }

    /// The sync layer's live counters: (digest gate, delta sent, full sent) —
    /// what the browser page reads from its `debug: true` log stream.
    pub fn sync_stats(&self) -> (u64, u64, u64) {
        let raw = unsafe { gdb_sync_stats(self.0) };
        let Some(json) = (unsafe { take_string(raw) }) else {
            return (0, 0, 0);
        };
        let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        (
            v["digestGate"].as_u64().unwrap_or(0),
            v["deltaSent"].as_u64().unwrap_or(0),
            v["fullStateSent"].as_u64().unwrap_or(0),
        )
    }

    /// `db.clear()` — empty THIS replica and reset its sync watermark.
    /// Local by design: it broadcasts nothing, and reconnected peers send
    /// their state straight back.
    pub fn clear(&self) -> Result<(), String> {
        match unsafe { gdb_clear(self.0) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// Forward every room event's `type` into `tx`. The callback fires on
    /// the library's thread for the handle's whole lifetime; the sink is
    /// leaked on purpose — it must outlive us right up to `gdb_close`.
    pub fn on_event(&self, sink: impl Fn(String) + Send + 'static) -> Result<(), String> {
        unsafe extern "C" fn trampoline(event_json: *const c_char, user_data: *mut c_void) {
            let sink = &*(user_data as *const EventSink);
            if let Ok(json) = CStr::from_ptr(event_json).to_str() {
                if let Ok(event) = serde_json::from_str::<serde_json::Value>(json) {
                    if let Some(kind) = event["type"].as_str() {
                        sink(kind.to_string());
                    }
                }
            }
        }
        let user_data = Box::into_raw(Box::new(Box::new(sink) as EventSink)) as *mut c_void;
        match unsafe { gdb_set_event_callback(self.0, trampoline, user_data) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }
}

impl Db {
    /// `db.map(options, callback)` — the reactive half (genosdb 0.26): initial
    /// results arrive first (`action: "initial"`), then every change the
    /// engine applies, query-filtered. The stream lives for the handle's
    /// lifetime here — the app watches one list, start to finish.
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
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { gdb_close(self.0) };
    }
}

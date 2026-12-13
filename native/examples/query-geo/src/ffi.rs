//! Consuming libgenosdb through the C ABI — the minimal slice this page
//! needs: open (no transport), put, one-shot map, version. See the todolist
//! example's ffi.rs for the full pattern with events and reactive queries.

use std::ffi::{c_char, CStr, CString};

#[repr(C)]
pub struct GdbHandle {
    _opaque: [u8; 0],
}

extern "C" {
    fn gdb_open(cfg_json: *const c_char) -> *mut GdbHandle;
    fn gdb_close(h: *mut GdbHandle);
    fn gdb_put(h: *mut GdbHandle, value_json: *const c_char, id: *const c_char) -> *mut c_char;
    fn gdb_map(h: *mut GdbHandle, opts_json: *const c_char) -> *mut c_char;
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

/// The handle. This page is about the QUERY ENGINE, not the transport —
/// `rtc: false`, exactly like the browser page's bare `gdb(name)`.
pub struct Db(*mut GdbHandle);

impl Db {
    pub fn open(name: &str) -> Result<Self, String> {
        let cfg = CString::new(format!(r#"{{"name":"{name}","rtc":false}}"#)).unwrap();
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

    /// `db.put(value, id)` — the seed writes, addressed by place name.
    pub fn put(&self, value: &serde_json::Value, id: &str) -> Result<(), String> {
        let value = CString::new(value.to_string()).map_err(|e| e.to_string())?;
        let id = CString::new(id).map_err(|e| e.to_string())?;
        let out = unsafe { gdb_put(self.0, value.as_ptr(), id.as_ptr()) };
        unsafe { take_string(out) }
            .map(drop)
            .ok_or_else(last_error)
    }

    /// `db.map(options)` — one shot: the geo query runs on the local graph.
    pub fn map(&self, opts_json: &str) -> Result<Vec<serde_json::Value>, String> {
        let opts = CString::new(opts_json).map_err(|e| e.to_string())?;
        let out = unsafe { gdb_map(self.0, opts.as_ptr()) };
        let json = unsafe { take_string(out) }.ok_or_else(last_error)?;
        let parsed: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
        Ok(parsed["results"].as_array().cloned().unwrap_or_default())
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        unsafe { gdb_close(self.0) };
    }
}

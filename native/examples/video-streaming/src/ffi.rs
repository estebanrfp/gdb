//! Consuming libgenosdb's MEDIA surface through the C ABI — the
//! comfortable lane.
//!
//! The whole browser flow, verb for verb:
//!
//! | browser                                   | here                        |
//! |-------------------------------------------|-----------------------------|
//! | `getUserMedia({audio,video})` + `addStream` | [`Db::get_user_media`]     |
//! | `track.stop()` + `removeStream`           | [`Db::media_stop`]          |
//! | painting a remote `<video>`               | [`Db::video_frames_into`]   |
//! | remote audio just playing                 | [`Db::play_audio`]          |
//!
//! No codecs in this application: the library captures, encodes, decodes
//! and mixes. Same five rules as any FFI consumer: declare, own the
//! handle on one thread, copy-and-free strings, check `gdb_last_error`,
//! forward events into a channel.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::mpsc::Sender;

#[repr(C)]
pub struct GdbHandle {
    _opaque: [u8; 0],
}

type GdbEventCallback = unsafe extern "C" fn(*const c_char, *mut c_void);
type GdbVideoFrameCallback =
    unsafe extern "C" fn(*const c_char, c_int, c_int, *const u8, usize, *mut c_void);

extern "C" {
    fn gdb_open(cfg_json: *const c_char) -> *mut GdbHandle;
    fn gdb_close(h: *mut GdbHandle);
    fn gdb_channel_open(h: *mut GdbHandle, name: *const c_char) -> c_int;
    fn gdb_channel_send(
        h: *mut GdbHandle,
        name: *const c_char,
        payload_json: *const c_char,
    ) -> c_int;
    fn gdb_get_user_media(h: *mut GdbHandle, audio: c_int, video: c_int) -> c_int;
    fn gdb_media_stop(h: *mut GdbHandle) -> c_int;
    fn gdb_media_sources(h: *mut GdbHandle) -> *mut c_char;
    fn gdb_free_string(s: *mut c_char);
    fn gdb_media_play_audio(h: *mut GdbHandle) -> c_int;
    fn gdb_set_video_callback(
        h: *mut GdbHandle,
        callback: GdbVideoFrameCallback,
        user_data: *mut c_void,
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

/// One decoded remote picture — RGB8, ready to paint.
pub struct VideoFrame {
    pub peer_id: String,
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

/// The handle, held safely: owned by one thread, closed on drop.
pub struct Db(*mut GdbHandle);

impl Db {
    /// `gdb('video-room', { rtc: true })` — or explicit relays for a local
    /// test rig.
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

    pub fn channel_open(&self, name: &str) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_open(self.0, name.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    pub fn channel_send(&self, name: &str, payload: &serde_json::Value) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let payload = CString::new(payload.to_string()).map_err(|e| e.to_string())?;
        match unsafe { gdb_channel_send(self.0, name.as_ptr(), payload.as_ptr()) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// The browser's two lines in one call — camera + microphone captured,
    /// encoded and streaming to every current and future peer.
    pub fn get_user_media(&self, audio: bool, video: bool) -> Result<(), String> {
        match unsafe { gdb_get_user_media(self.0, audio as c_int, video as c_int) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// What actually opened — the page's `stream.getTracks()` names:
    /// `["camera", "microphone"]`, or just one when the other failed.
    pub fn media_sources(&self) -> Vec<String> {
        let raw = unsafe { gdb_media_sources(self.0) };
        if raw.is_null() {
            return Vec::new();
        }
        let json = unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned();
        unsafe { gdb_free_string(raw) };
        serde_json::from_str(&json).unwrap_or_default()
    }

    /// `track.stop()` + `removeStream` — releases the devices.
    pub fn media_stop(&self) -> Result<(), String> {
        match unsafe { gdb_media_stop(self.0) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// Remote audio, straight to the speakers — the `<video>` element's
    /// implicit playback. Call once, before media arrives.
    pub fn play_audio(&self) -> Result<(), String> {
        match unsafe { gdb_media_play_audio(self.0) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    /// Decoded remote video into `tx` — the `video.srcObject = stream` of
    /// the C ABI. Register once, before media arrives. The callback fires
    /// on the library's thread; the sender is leaked on purpose — it must
    /// outlive us right up to `gdb_close`.
    pub fn video_frames_into(&self, tx: Sender<VideoFrame>) -> Result<(), String> {
        unsafe extern "C" fn trampoline(
            peer_id: *const c_char,
            width: c_int,
            height: c_int,
            rgb: *const u8,
            len: usize,
            user_data: *mut c_void,
        ) {
            let tx = &*(user_data as *const Sender<VideoFrame>);
            let peer_id = CStr::from_ptr(peer_id).to_string_lossy().into_owned();
            let rgb = std::slice::from_raw_parts(rgb, len).to_vec();
            let _ = tx.send(VideoFrame {
                peer_id,
                width: width as usize,
                height: height as usize,
                rgb,
            });
        }
        let user_data = Box::into_raw(Box::new(tx)) as *mut c_void;
        match unsafe { gdb_set_video_callback(self.0, trampoline, user_data) } {
            0 => Ok(()),
            _ => Err(last_error()),
        }
    }

    pub fn announce(&self) {
        unsafe { gdb_announce(self.0) };
    }

    pub fn connected_peers(&self) -> i32 {
        unsafe { gdb_connected_peers(self.0) }
    }

    /// Forward every room event (the full JSON) into `tx`.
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

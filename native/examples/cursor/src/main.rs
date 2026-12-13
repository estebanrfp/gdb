//! GenosDB native cursors — a peer of `examples/cursor.html`.
//!
//! Same database (`cursormove`), same application channel (`cursor`), same
//! payload (`{x, y}`): move the mouse here and a colored dot follows on
//! every browser page; every browser's mouse paints a dot in this window.
//! Nothing touches the graph — this is the ephemeral lane, over the public
//! artifact only (libgenosdb + genosdb.h; ffi.rs is the channel pattern).
//!
//! Faithful quirks, kept on purpose (the page is the spec):
//! - Coordinates are the sender's own viewport pixels, unscaled.
//! - A remote cursor's color is chosen locally at random (the page's
//!   hsla(random hue, 90%, 70%, .8)); the label is 4 chars of the peer id.
//! - Nothing is sent until the local mouse actually moves.

mod ffi;

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use ffi::Db;

const DB_NAME: &str = "cursormove";
const CHANNEL: &str = "cursor";
/// The page's canvas background (`#1e1e1e`).
const CANVAS: egui::Color32 = egui::Color32::from_rgb(0x1e, 0x1e, 0x1e);
/// Cursor dot size, the page's 25 px circle.
const DOT: f32 = 25.0;

struct RemoteCursor {
    x: f32,
    y: f32,
    color: egui::Color32,
    label: String,
}

#[derive(Default)]
struct Shared {
    /// Local pointer position, updated by the UI thread every frame.
    my_pos: Option<(f32, f32)>,
    /// peer id → its cursor, created on join, updated per message.
    remote: HashMap<String, RemoteCursor>,
    peers: i32,
}

/// The peer: joins, opens the page's channel, pumps cursors both ways.
fn worker(shared: Arc<Mutex<Shared>>, repaint: egui::Context, relays: Vec<String>) {
    let db = match Db::open(DB_NAME, &relays) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("[cursor] could not join: {e}");
            return;
        }
    };
    if let Err(e) = db.channel_open(CHANNEL) {
        eprintln!("[cursor] could not open the {CHANNEL} channel: {e}");
        return;
    }
    let (events_tx, events): (_, Receiver<String>) = channel();
    if let Err(e) = db.events_into(events_tx) {
        eprintln!("[cursor] event callback: {e}");
    }
    eprintln!(
        "[cursor] libgenosdb {} in the room — move the mouse here and watch the browsers",
        Db::version()
    );

    let mut last_sent: Option<(f32, f32)> = None;
    let mut last_announce = Instant::now();

    loop {
        // Inbound events, without blocking the send pump for long.
        while let Ok(json) = events.try_recv() {
            let Ok(event) = serde_json::from_str::<serde_json::Value>(&json) else {
                continue;
            };
            if event["room"] != "app" {
                continue; // the graph plane is somebody else's lesson
            }
            match event["type"].as_str() {
                Some("channelMessage") if event["channel"] == CHANNEL => {
                    let (Some(peer), Some(x), Some(y)) = (
                        event["peerId"].as_str(),
                        event["data"]["x"].as_f64(),
                        event["data"]["y"].as_f64(),
                    ) else {
                        continue;
                    };
                    let mut state = shared.lock().unwrap();
                    let cursor = state
                        .remote
                        .entry(peer.to_string())
                        .or_insert_with(|| new_remote(peer));
                    cursor.x = x as f32;
                    cursor.y = y as f32;
                    drop(state);
                    repaint.request_repaint();
                }
                // Presence: a dot on join, gone on leave — the page's own
                // peer:join / peer:leave behavior.
                Some("channelOpen") => {
                    if let Some(peer) = event["peerId"].as_str() {
                        let mut state = shared.lock().unwrap();
                        state
                            .remote
                            .entry(peer.to_string())
                            .or_insert_with(|| new_remote(peer));
                        state.peers = state.remote.len() as i32;
                        drop(state);
                        repaint.request_repaint();
                    }
                }
                Some("peerLeft") => {
                    if let Some(peer) = event["peerId"].as_str() {
                        let mut state = shared.lock().unwrap();
                        state.remote.remove(peer);
                        state.peers = state.remote.len() as i32;
                        drop(state);
                        repaint.request_repaint();
                    }
                }
                _ => {}
            }
        }

        // Our own cursor, sent only when it moves — the page sends per
        // mousemove; per-tick-on-change is the native equivalent.
        let pos = shared.lock().unwrap().my_pos;
        if let Some((x, y)) = pos {
            if last_sent != Some((x, y)) {
                last_sent = Some((x, y));
                let _ = db.channel_send(CHANNEL, &serde_json::json!({ "x": x, "y": y }));
            }
        }

        // Presence is announce-driven: keep saying we are here, or a
        // browser that joined first never dials us.
        if last_announce.elapsed() >= Duration::from_secs(2) {
            last_announce = Instant::now();
            db.announce();
        }

        std::thread::sleep(Duration::from_millis(16));
    }
}

/// The page's `getRandomColor`: hsla(random hue, 90%, 70%, 0.8).
fn new_remote(peer_id: &str) -> RemoteCursor {
    let hue = rand::Rng::gen_range(&mut rand::thread_rng(), 0.0..360.0);
    RemoteCursor {
        x: 0.0,
        y: 0.0,
        color: hsl(hue, 0.9, 0.7, 204),
        label: peer_id.chars().take(4).collect(),
    }
}

/// HSL → RGB, enough for the page's palette.
fn hsl(h: f32, s: f32, l: f32, alpha: u8) -> egui::Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    egui::Color32::from_rgba_unmultiplied(
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
        alpha,
    )
}

struct App {
    shared: Arc<Mutex<Shared>>,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // The page hides the system cursor (`cursor: none`) — so do we.
        ctx.output_mut(|o| o.cursor_icon = egui::CursorIcon::None);

        let hover = ctx.input(|i| i.pointer.hover_pos());
        if let Some(pos) = hover {
            self.shared.lock().unwrap().my_pos = Some((pos.x, pos.y));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(CANVAS))
            .show(ctx, |ui| {
                let painter = ui.painter();

                let state = self.shared.lock().unwrap();
                for cursor in state.remote.values() {
                    let center = egui::pos2(cursor.x, cursor.y);
                    painter.circle_filled(center, DOT / 2.0, cursor.color);
                    painter.text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        &cursor.label,
                        egui::FontId::monospace(10.0),
                        egui::Color32::WHITE,
                    );
                }
                let peers = state.peers;
                drop(state);

                painter.text(
                    ui.max_rect().right_bottom() - egui::vec2(12.0, 12.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("{peers} peer(s)"),
                    egui::FontId::monospace(11.0),
                    egui::Color32::from_gray(120),
                );

                // Our own: the page's half-transparent white dot.
                if let Some(pos) = hover {
                    painter.circle_filled(
                        pos,
                        DOT / 2.0,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 128),
                    );
                }
            });

        // Keep painting: remote cursors move between our input events.
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

fn main() -> eframe::Result<()> {
    let relays: Vec<String> = {
        let argv: Vec<String> = std::env::args().skip(1).collect();
        argv.windows(2)
            .filter(|w| w[0] == "--relay")
            .map(|w| w[1].clone())
            .collect()
    };
    let shared = Arc::new(Mutex::new(Shared::default()));
    let ui_state = shared.clone();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "GenosDB · Real-time cursors (native)",
        options,
        Box::new(move |cc| {
            let repaint = cc.egui_ctx.clone();
            std::thread::Builder::new()
                .name("genosdb-worker".into())
                .spawn(move || worker(shared, repaint, relays))
                .expect("worker thread");
            Ok(Box::new(App { shared: ui_state }))
        }),
    )
}

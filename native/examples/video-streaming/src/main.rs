//! Video streaming, native — the peer of `examples/video-streaming.html`,
//! built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//! Same room (`video-room`), same control channel (`videocontrol`), same
//! behaviour: press *Start* here and every browser tab shows this
//! machine's camera; press *Start Streaming* on a page and its camera
//! plays here, its voice on these speakers. No codecs in this code — the
//! library is the media stack, this file is tiles and two buttons
//! ([src/ffi.rs](ffi.rs) is the whole surface).
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run -- --relay ws://127.0.0.1:8080   # a local test relay

mod ffi;

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use ffi::{Db, VideoFrame};
use serde_json::{json, Value};

const ROOM: &str = "video-room";
const CHANNEL: &str = "videocontrol";

/// One remote peer's tile state.
#[derive(Default)]
struct PeerTile {
    /// The freshest decoded picture, waiting for the UI to upload it.
    pending: Option<egui::ColorImage>,
    frames: u64,
}

#[derive(Default)]
struct Shared {
    peers: i32,
    emitting: bool,
    status: String,
    tiles: BTreeMap<String, PeerTile>,
}

enum Cmd {
    Start,
    Stop,
}

fn main() -> eframe::Result<()> {
    let relays = relays_from_args();
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([900.0, 640.0])
            .with_min_inner_size([520.0, 420.0]),
        ..Default::default()
    };

    let shared_ui = shared.clone();
    eframe::run_native(
        "GenosDB · Video (native)",
        options,
        Box::new(move |cc| {
            apply_style(&cc.egui_ctx);

            let ctx = cc.egui_ctx.clone();
            let shared_bg = shared.clone();
            std::thread::spawn(move || worker(relays, shared_bg, ctx, cmd_rx));

            Ok(Box::new(VideoApp {
                shared: shared_ui,
                cmd: cmd_tx,
                textures: BTreeMap::new(),
            }))
        }),
    )
}

/// The peer: joins the room through the C ABI, arms the comfortable lane
/// (decoded frames in, speakers on), and loops over commands and events.
fn worker(
    relays: Vec<String>,
    shared: Arc<Mutex<Shared>>,
    ctx: egui::Context,
    cmd_rx: Receiver<Cmd>,
) {
    let db = match Db::open(ROOM, &relays) {
        Ok(db) => db,
        Err(e) => return set_status(&shared, &ctx, format!("could not join: {e}")),
    };
    let (ev_tx, ev_rx): (Sender<String>, Receiver<String>) = std::sync::mpsc::channel();
    if let Err(e) = db.events_into(ev_tx) {
        return set_status(&shared, &ctx, format!("callback failed: {e}"));
    }
    // Arm BOTH receive lanes before any media exists — a track picks its
    // lane when it opens.
    let (frame_tx, frame_rx) = std::sync::mpsc::channel::<VideoFrame>();
    if let Err(e) = db.video_frames_into(frame_tx) {
        return set_status(&shared, &ctx, format!("video callback failed: {e}"));
    }
    if let Err(e) = db.play_audio() {
        // No output device is a degraded mode, not a failure.
        set_status(&shared, &ctx, format!("no speakers: {e}"));
    }
    if let Err(e) = db.channel_open(CHANNEL) {
        return set_status(&shared, &ctx, format!("could not open '{CHANNEL}': {e}"));
    }
    set_status(&shared, &ctx, "joined — waiting for peers".into());

    let mut announce = Instant::now();
    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                Cmd::Start => match db.get_user_media(true, true) {
                    Ok(()) => {
                        // Honest UI: report what actually opened — a camera
                        // blocked by OS permissions still streams the mic.
                        let sources = db.media_sources();
                        if let Ok(mut s) = shared.lock() {
                            s.emitting = true;
                            s.status = if sources.iter().any(|s| s == "camera") {
                                format!("streaming {}", sources.join(" + "))
                            } else {
                                "streaming microphone — camera unavailable \
                                 (check System Settings → Privacy → Camera)"
                                    .into()
                            };
                        }
                    }
                    Err(e) => set_status(&shared, &ctx, format!("getUserMedia: {e}")),
                },
                Cmd::Stop => {
                    let _ = db.media_stop();
                    // The page's own farewell so browsers drop our tile now.
                    let _ = db.channel_send(CHANNEL, &json!({ "action": "stop_stream" }));
                    if let Ok(mut s) = shared.lock() {
                        s.emitting = false;
                        s.status = "stopped".into();
                    }
                }
            }
            ctx.request_repaint();
        }

        // Decoded pictures: keep only the freshest per peer — painting
        // every intermediate frame is the UI thread's job to decline.
        let mut got_frame = false;
        while let Ok(frame) = frame_rx.try_recv() {
            if let Ok(mut s) = shared.lock() {
                let tile = s.tiles.entry(frame.peer_id.clone()).or_default();
                tile.pending = Some(egui::ColorImage::from_rgb(
                    [frame.width, frame.height],
                    &frame.rgb,
                ));
                tile.frames += 1;
                got_frame = true;
            }
        }
        if got_frame {
            ctx.request_repaint();
        }

        match ev_rx.recv_timeout(Duration::from_millis(30)) {
            Ok(json) => {
                if let Ok(event) = serde_json::from_str::<Value>(&json) {
                    on_event(&event, &shared, &ctx);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        if announce.elapsed() >= Duration::from_secs(3) {
            db.announce();
            announce = Instant::now();
            if let Ok(mut s) = shared.lock() {
                s.peers = db.connected_peers().max(0);
            }
            ctx.request_repaint();
        }
    }
}

fn on_event(event: &Value, shared: &Arc<Mutex<Shared>>, ctx: &egui::Context) {
    if event["room"] != "app" {
        return;
    }
    match event["type"].as_str() {
        // The page removes a peer's tile on peer:leave and on its
        // stop_stream farewell — mirror both.
        Some("peerLeft") => {
            let peer = event["peerId"].as_str().unwrap_or_default();
            if let Ok(mut s) = shared.lock() {
                s.tiles.remove(peer);
            }
            ctx.request_repaint();
        }
        Some("channelMessage") if event["channel"] == CHANNEL => {
            if event["data"]["action"] == "stop_stream" {
                let peer = event["peerId"].as_str().unwrap_or_default();
                if let Ok(mut s) = shared.lock() {
                    s.tiles.remove(peer);
                }
                ctx.request_repaint();
            }
        }
        // A tile appears when media arrives, not when a peer joins — the
        // page creates its <video> on stream:add; trackAdd is our cue.
        Some("trackAdd") if event["kind"] == "video" => {
            let peer = event["peerId"].as_str().unwrap_or_default().to_string();
            if let Ok(mut s) = shared.lock() {
                s.tiles.entry(peer).or_default();
            }
            ctx.request_repaint();
        }
        _ => {}
    }
}

fn set_status(shared: &Arc<Mutex<Shared>>, ctx: &egui::Context, status: String) {
    if let Ok(mut s) = shared.lock() {
        s.status = status;
    }
    ctx.request_repaint();
}

fn short(peer_id: &str) -> String {
    peer_id.chars().take(6).collect()
}

/// Catppuccin Mocha plus a readable type scale — the family style.
fn apply_style(ctx: &egui::Context) {
    // Arrows and dots: of egui's default faces only Hack, the monospace one,
    // has them. Let proportional text fall back to it instead of a box.
    let mut fonts = egui::FontDefinitions::default();
    fonts.families.entry(egui::FontFamily::Proportional).or_default().push("Hack".into());
    ctx.set_fonts(fonts);
    catppuccin_egui::set_theme(ctx, catppuccin_egui::MOCHA);
    let mut style = (*ctx.style()).clone();
    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::new(28.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(16.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(16.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(15.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.interact_size.y = 34.0;
    ctx.set_style(style);
}

/// The immediate-mode UI: a Start/Stop button and one tile per remote
/// stream, exactly like the page's #videos grid.
struct VideoApp {
    shared: Arc<Mutex<Shared>>,
    cmd: std::sync::mpsc::Sender<Cmd>,
    /// GPU textures live on the UI side; the worker only stages images.
    textures: BTreeMap<String, egui::TextureHandle>,
}

impl eframe::App for VideoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mocha = catppuccin_egui::MOCHA;
        let panel = egui::Frame::default()
            .fill(mocha.base)
            .inner_margin(egui::Margin::same(18.0));

        egui::CentralPanel::default().frame(panel).show(ctx, |ui| {
            // Upload pending pictures and snapshot state, lock kept tight.
            let (peers, emitting, status, tiles): (i32, bool, String, Vec<(String, u64)>) = {
                let mut s = self.shared.lock().unwrap();
                let mut order = Vec::new();
                let mut gone: Vec<String> = self
                    .textures
                    .keys()
                    .filter(|k| !s.tiles.contains_key(*k))
                    .cloned()
                    .collect();
                for (peer, tile) in s.tiles.iter_mut() {
                    if let Some(image) = tile.pending.take() {
                        match self.textures.get_mut(peer) {
                            Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                            None => {
                                let texture = ctx.load_texture(
                                    format!("video-{peer}"),
                                    image,
                                    egui::TextureOptions::LINEAR,
                                );
                                self.textures.insert(peer.clone(), texture);
                            }
                        }
                    }
                    order.push((peer.clone(), tile.frames));
                }
                for peer in gone.drain(..) {
                    self.textures.remove(&peer);
                }
                (s.peers, s.emitting, s.status.clone(), order)
            };

            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("Video").color(mocha.text).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (dot, label) = if peers > 0 {
                        (mocha.green, format!("{peers} peer{}", if peers == 1 { "" } else { "s" }))
                    } else {
                        (mocha.overlay0, "alone".to_string())
                    };
                    ui.label(egui::RichText::new(label).small().color(mocha.subtext0));
                    ui.label(egui::RichText::new("●").small().color(dot));
                });
            });
            ui.label(
                egui::RichText::new("a native GenosDB peer · room \"video-room\"")
                    .small()
                    .color(mocha.subtext0),
            );
            ui.add_space(12.0);

            let (label, fill) = if emitting {
                ("⏹  Stop streaming", mocha.red)
            } else {
                ("🎥  Start streaming", mocha.mauve)
            };
            let button = egui::Button::new(
                egui::RichText::new(label).color(mocha.crust).strong(),
            )
            .fill(fill)
            .rounding(egui::Rounding::same(10.0));
            if ui.add_sized([ui.available_width(), 44.0], button).clicked() {
                let _ = self.cmd.send(if emitting { Cmd::Stop } else { Cmd::Start });
            }
            if !status.is_empty() {
                ui.add_space(2.0);
                ui.label(egui::RichText::new(&status).small().color(mocha.subtext0));
            }
            ui.add_space(10.0);

            if tiles.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("📺").size(30.0));
                    ui.label(
                        egui::RichText::new(
                            "No remote streams yet — open video-streaming.html \
                             in a browser and press Start Streaming.",
                        )
                        .color(mocha.subtext0),
                    );
                });
                return;
            }

            // The #videos grid: two tiles per row, 16:9-ish.
            egui::ScrollArea::vertical().show(ui, |ui| {
                let tile_w = (ui.available_width() - 10.0) / 2.0;
                let tile_h = tile_w * 9.0 / 16.0;
                egui::Grid::new("tiles").num_columns(2).spacing([10.0, 10.0]).show(
                    ui,
                    |ui| {
                        for (i, (peer, frames)) in tiles.iter().enumerate() {
                            ui.vertical(|ui| {
                                match self.textures.get(peer) {
                                    Some(texture) => {
                                        ui.add(
                                            egui::Image::new(texture)
                                                .fit_to_exact_size([tile_w, tile_h].into())
                                                .rounding(egui::Rounding::same(8.0)),
                                        );
                                    }
                                    None => {
                                        let (rect, _) = ui.allocate_exact_size(
                                            [tile_w, tile_h].into(),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            rect,
                                            egui::Rounding::same(8.0),
                                            mocha.surface0,
                                        );
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "connecting…",
                                            egui::FontId::proportional(14.0),
                                            mocha.subtext0,
                                        );
                                    }
                                }
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} · {frames} frames",
                                        short(peer)
                                    ))
                                    .small()
                                    .color(mocha.subtext0),
                                );
                            });
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    },
                );
            });
        });
    }
}

fn relays_from_args() -> Vec<String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut relays = Vec::new();
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--relay" if i + 1 < argv.len() => {
                relays.push(argv[i + 1].clone());
                i += 2;
            }
            other => {
                eprintln!("[video] ignoring argument {other}");
                i += 1;
            }
        }
    }
    relays // empty = the published public relays (rtc: true)
}

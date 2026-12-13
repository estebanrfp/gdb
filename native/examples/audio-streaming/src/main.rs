//! Audio streaming, native — the peer of `examples/audio-streaming.html`,
//! built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//! Same room (`audio-room`), same control channel (`audiocontrol`), same
//! behaviour: press *Start* here and every browser tab hears this
//! machine's microphone; press *Start Streaming* on a page and its voice
//! plays on these speakers. No codecs in this code — the library is the
//! media stack ([src/ffi.rs](ffi.rs) is the whole surface).
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run -- --relay ws://127.0.0.1:8080   # a local test relay

mod ffi;

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use ffi::Db;
use serde_json::{json, Value};

const ROOM: &str = "audio-room";
const CHANNEL: &str = "audiocontrol";

#[derive(Default)]
struct Shared {
    peers: i32,
    emitting: bool,
    status: String,
    /// peer id → its voice is live (a `trackAdd audio` arrived and no
    /// farewell since). The page keeps an <audio> element per peer; this
    /// list is that, visible.
    voices: BTreeMap<String, ()>,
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
            .with_inner_size([440.0, 560.0])
            .with_min_inner_size([360.0, 420.0]),
        ..Default::default()
    };

    let shared_ui = shared.clone();
    eframe::run_native(
        "GenosDB · Voice (native)",
        options,
        Box::new(move |cc| {
            apply_style(&cc.egui_ctx);

            let ctx = cc.egui_ctx.clone();
            let shared_bg = shared.clone();
            std::thread::spawn(move || worker(relays, shared_bg, ctx, cmd_rx));

            Ok(Box::new(VoiceApp {
                shared: shared_ui,
                cmd: cmd_tx,
            }))
        }),
    )
}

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
    // Speakers on before any voice exists — a track picks its lane when
    // it opens.
    if let Err(e) = db.play_audio() {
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
                // The page's getUserMedia({ audio: true }): voice only.
                Cmd::Start => match db.get_user_media(true, false) {
                    Ok(()) => {
                        if let Ok(mut s) = shared.lock() {
                            s.emitting = true;
                            s.status = "streaming microphone".into();
                        }
                    }
                    Err(e) => set_status(&shared, &ctx, format!("getUserMedia: {e}")),
                },
                Cmd::Stop => {
                    let _ = db.media_stop();
                    let _ = db.channel_send(CHANNEL, &json!({ "action": "stop_stream" }));
                    if let Ok(mut s) = shared.lock() {
                        s.emitting = false;
                        s.status = "stopped".into();
                    }
                }
            }
            ctx.request_repaint();
        }

        match ev_rx.recv_timeout(Duration::from_millis(100)) {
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
        Some("trackAdd") if event["kind"] == "audio" => {
            let peer = event["peerId"].as_str().unwrap_or_default().to_string();
            if let Ok(mut s) = shared.lock() {
                s.voices.insert(peer, ());
            }
            ctx.request_repaint();
        }
        Some("peerLeft") => {
            let peer = event["peerId"].as_str().unwrap_or_default();
            if let Ok(mut s) = shared.lock() {
                s.voices.remove(peer);
            }
            ctx.request_repaint();
        }
        Some("channelMessage") if event["channel"] == CHANNEL => {
            if event["data"]["action"] == "stop_stream" {
                let peer = event["peerId"].as_str().unwrap_or_default();
                if let Ok(mut s) = shared.lock() {
                    s.voices.remove(peer);
                }
                ctx.request_repaint();
            }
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

/// A rounded surface card.
fn card<R>(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(catppuccin_egui::MOCHA.surface0)
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(12.0, 10.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

struct VoiceApp {
    shared: Arc<Mutex<Shared>>,
    cmd: std::sync::mpsc::Sender<Cmd>,
}

impl eframe::App for VoiceApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mocha = catppuccin_egui::MOCHA;
        let panel = egui::Frame::default()
            .fill(mocha.base)
            .inner_margin(egui::Margin::same(18.0));

        egui::CentralPanel::default().frame(panel).show(ctx, |ui| {
            let (peers, emitting, status, voices): (i32, bool, String, Vec<String>) = {
                let s = self.shared.lock().unwrap();
                (
                    s.peers,
                    s.emitting,
                    s.status.clone(),
                    s.voices.keys().cloned().collect(),
                )
            };

            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("Voice").color(mocha.text).strong());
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
                egui::RichText::new("a native GenosDB peer · room \"audio-room\"")
                    .small()
                    .color(mocha.subtext0),
            );
            ui.add_space(12.0);

            let (label, fill) = if emitting {
                ("🔇  Stop streaming", mocha.red)
            } else {
                ("🎤  Start streaming", mocha.mauve)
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

            if voices.is_empty() {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(egui::RichText::new("🎧").size(30.0));
                    ui.label(
                        egui::RichText::new(
                            "No voices yet — open audio-streaming.html in a \
                             browser and press Start Streaming.",
                        )
                        .color(mocha.subtext0),
                    );
                });
                return;
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
                for peer in voices {
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("🔊").color(mocha.green));
                            ui.label(
                                egui::RichText::new(short(&peer)).color(mocha.text).strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new("on the speakers")
                                            .small()
                                            .color(mocha.subtext0),
                                    );
                                },
                            );
                        });
                    });
                }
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
                eprintln!("[voice] ignoring argument {other}");
                i += 1;
            }
        }
    }
    relays
}

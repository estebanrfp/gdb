//! File Drop — the native peer of `examples/file-streaming.html`, built
//! ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//! Same room (`file-room`), same `file` channel, same payloads: a binary
//! body plus a `{filename, type}` meta, with live progress in both
//! directions. The whole engine surface this app touches lives in
//! [`ffi.rs`](ffi.rs).
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run
//!   cargo run -- --relay ws://127.0.0.1:8080   # a local test relay

mod ffi;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use eframe::egui;
use ffi::Db;
use serde_json::{json, Value};

const ROOM: &str = "file-room";
const CHANNEL: &str = "file";

/// A file another peer sent us, held in memory until saved.
struct ReceivedFile {
    from: String,
    filename: String,
    mime: String,
    bytes: Vec<u8>,
}

/// One live transfer bar, either direction.
struct Transfer {
    key: String,
    label: String,
    percent: f32,
}

#[derive(Default)]
struct Shared {
    peers: i32,
    outgoing: Vec<Transfer>,
    incoming: Vec<Transfer>,
    received: Vec<ReceivedFile>,
    status: String,
}

enum Cmd {
    SendFile(PathBuf),
}

fn main() -> eframe::Result<()> {
    let relays = relays_from_args();
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 680.0])
            .with_min_inner_size([420.0, 480.0]),
        ..Default::default()
    };

    let shared_ui = shared.clone();
    eframe::run_native(
        "GenosDB · File Drop (native)",
        options,
        Box::new(move |cc| {
            apply_style(&cc.egui_ctx);

            let ctx = cc.egui_ctx.clone();
            let shared_bg = shared.clone();
            std::thread::spawn(move || worker(relays, shared_bg, ctx, cmd_rx));

            Ok(Box::new(FileApp {
                shared: shared_ui,
                cmd: cmd_tx,
            }))
        }),
    )
}

/// The peer: opens the database and the `file` channel through the C ABI,
/// then loops over UI commands and the event stream.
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
    if let Err(e) = db.channel_open(CHANNEL) {
        return set_status(&shared, &ctx, format!("could not open '{CHANNEL}': {e}"));
    }
    set_status(&shared, &ctx, "joined — waiting for peers".into());

    // fileSendProgress carries the peer, not the filename: remember what
    // is being sent to label the outgoing bars.
    let mut sending = String::from("file");
    let mut announce = Instant::now();

    loop {
        while let Ok(Cmd::SendFile(path)) = cmd_rx.try_recv() {
            let filename = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".into());
            // The browser sends file.type; the native side names it from
            // the extension — enough for the receiving page's Blob.
            let meta = json!({ "filename": filename, "type": mime_for(&path) });
            match db.channel_send_file(CHANNEL, &path.to_string_lossy(), &meta) {
                Ok(()) => {
                    sending = filename.clone();
                    set_status(&shared, &ctx, format!("sending {filename}…"));
                }
                Err(e) => set_status(&shared, &ctx, format!("send failed: {e}")),
            }
        }

        match ev_rx.recv_timeout(Duration::from_millis(200)) {
            Ok(json) => {
                if let Ok(event) = serde_json::from_str::<Value>(&json) {
                    on_event(&event, &sending, &shared, &ctx);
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

/// One event from the callback — everything this app reacts to.
fn on_event(event: &Value, sending: &str, shared: &Arc<Mutex<Shared>>, ctx: &egui::Context) {
    if event["room"] != "app" {
        return;
    }
    match event["type"].as_str() {
        // Outgoing: one tick per frame per target peer, percent 0..1.
        Some("fileSendProgress") if event["channel"] == CHANNEL => {
            let peer = event["peerId"].as_str().unwrap_or_default().to_string();
            let percent = event["percent"].as_f64().unwrap_or(0.0) as f32;
            upsert_bar(
                shared,
                true,
                &format!("{sending}→{peer}"),
                &format!("{sending} → {}", short(&peer)),
                percent,
            );
            if percent >= 1.0 {
                if let Ok(mut s) = shared.lock() {
                    s.status = format!("{sending} sent");
                }
            }
            ctx.request_repaint();
        }

        // Incoming ticks: the meta rides along from the first frame, so
        // the filename is known before the bytes.
        Some("channelProgress") if event["channel"] == CHANNEL => {
            let peer = event["peerId"].as_str().unwrap_or_default().to_string();
            let percent = event["percent"].as_f64().unwrap_or(0.0) as f32;
            let filename = event["meta"]["filename"].as_str().unwrap_or("incoming");
            if percent < 1.0 {
                upsert_bar(
                    shared,
                    false,
                    &format!("{filename}←{peer}"),
                    &format!("{filename} ← {}", short(&peer)),
                    percent,
                );
                ctx.request_repaint();
            }
        }

        // The delivery: the whole payload plus its meta.
        Some("channelMessage") if event["channel"] == CHANNEL => {
            let Some(meta) = event.get("meta") else { return };
            let peer = event["peerId"].as_str().unwrap_or_default().to_string();
            let filename = meta["filename"].as_str().unwrap_or("unnamed").to_string();
            let mime = meta["type"]
                .as_str()
                .unwrap_or("application/octet-stream")
                .to_string();
            let bytes = decode_payload(&event["data"]);
            if let Ok(mut s) = shared.lock() {
                let key = format!("{filename}←{peer}");
                s.incoming.retain(|t| t.key != key);
                s.status = format!("received {filename} ({})", human(bytes.len()));
                s.received.push(ReceivedFile {
                    from: peer,
                    filename,
                    mime,
                    bytes,
                });
            }
            ctx.request_repaint();
        }

        Some("channelOpen") | Some("peerLeft") => {
            ctx.request_repaint();
        }

        _ => {}
    }
}

/// The callback renders payloads in their friendliest shape: binary files
/// arrive as `{"base64": …}`, but a text file is valid UTF-8 and arrives
/// as a plain string — take bytes from whichever came.
fn decode_payload(data: &Value) -> Vec<u8> {
    if let Some(b64) = data["base64"].as_str() {
        return base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap_or_default();
    }
    if let Some(text) = data.as_str() {
        return text.as_bytes().to_vec();
    }
    data.to_string().into_bytes()
}

fn set_status(shared: &Arc<Mutex<Shared>>, ctx: &egui::Context, status: String) {
    if let Ok(mut s) = shared.lock() {
        s.status = status;
    }
    ctx.request_repaint();
}

fn upsert_bar(shared: &Arc<Mutex<Shared>>, outgoing: bool, key: &str, label: &str, percent: f32) {
    if let Ok(mut s) = shared.lock() {
        let bars = if outgoing { &mut s.outgoing } else { &mut s.incoming };
        match bars.iter_mut().find(|t| t.key == key) {
            Some(bar) => bar.percent = percent,
            None => bars.push(Transfer {
                key: key.to_string(),
                label: label.to_string(),
                percent,
            }),
        }
        if outgoing {
            s.outgoing.retain(|t| t.percent < 1.0 || t.key == key);
        }
    }
}

fn short(peer_id: &str) -> String {
    peer_id.chars().take(6).collect()
}

fn human(bytes: usize) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" => "text/plain",
        "html" => "text/html",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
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

/// The immediate-mode UI: pick and send, watch transfers, save what arrived.
struct FileApp {
    shared: Arc<Mutex<Shared>>,
    cmd: std::sync::mpsc::Sender<Cmd>,
}

impl eframe::App for FileApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mocha = catppuccin_egui::MOCHA;
        let panel = egui::Frame::default()
            .fill(mocha.base)
            .inner_margin(egui::Margin::same(18.0));

        egui::CentralPanel::default().frame(panel).show(ctx, |ui| {
            // Snapshot; keep the lock scope tight. Bytes stay behind the
            // lock — only save copies them out.
            let (peers, status, outgoing, incoming, received): (
                i32,
                String,
                Vec<(String, f32)>,
                Vec<(String, f32)>,
                Vec<(usize, String, String, String, usize)>,
            ) = {
                let s = self.shared.lock().unwrap();
                (
                    s.peers,
                    s.status.clone(),
                    s.outgoing.iter().map(|t| (t.label.clone(), t.percent)).collect(),
                    s.incoming.iter().map(|t| (t.label.clone(), t.percent)).collect(),
                    s.received
                        .iter()
                        .enumerate()
                        .map(|(i, f)| {
                            (i, f.filename.clone(), f.from.clone(), f.mime.clone(), f.bytes.len())
                        })
                        .collect(),
                )
            };

            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("File Drop").color(mocha.text).strong());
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
                egui::RichText::new("a native GenosDB peer · room \"file-room\"")
                    .small()
                    .color(mocha.subtext0),
            );
            ui.add_space(12.0);

            let send = egui::Button::new(
                egui::RichText::new("📂  Send a file…")
                    .color(mocha.crust)
                    .strong(),
            )
            .fill(mocha.mauve)
            .rounding(egui::Rounding::same(10.0));
            if ui.add_sized([ui.available_width(), 44.0], send).clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    let _ = self.cmd.send(Cmd::SendFile(path));
                }
            }
            if !status.is_empty() {
                ui.add_space(2.0);
                ui.label(egui::RichText::new(&status).small().color(mocha.subtext0));
            }
            ui.add_space(8.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                if !outgoing.is_empty() || !incoming.is_empty() {
                    for (label, percent) in outgoing.iter().chain(incoming.iter()) {
                        card(ui, |ui| {
                            ui.label(egui::RichText::new(label).color(mocha.text));
                            ui.add(
                                egui::ProgressBar::new(*percent)
                                    .desired_height(10.0)
                                    .fill(mocha.mauve),
                            );
                        });
                    }
                    ui.add_space(6.0);
                }

                if received.is_empty() && outgoing.is_empty() && incoming.is_empty() {
                    ui.add_space(32.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("📁").size(28.0));
                        ui.label(
                            egui::RichText::new(
                                "Nothing yet — open file-streaming.html in a browser \
                                 and send something either way.",
                            )
                            .color(mocha.subtext0),
                        );
                    });
                }

                for (index, filename, from, mime, size) in received {
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new(&filename).color(mocha.text).strong());
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} · {mime} · from {}",
                                        human(size),
                                        short(&from)
                                    ))
                                    .small()
                                    .color(mocha.subtext0),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let save = egui::Button::new(
                                        egui::RichText::new("Save…").color(mocha.crust),
                                    )
                                    .fill(mocha.green)
                                    .rounding(egui::Rounding::same(8.0));
                                    if ui.add(save).clicked() {
                                        if let Some(target) = rfd::FileDialog::new()
                                            .set_file_name(&filename)
                                            .save_file()
                                        {
                                            let bytes = {
                                                let s = self.shared.lock().unwrap();
                                                s.received.get(index).map(|f| f.bytes.clone())
                                            };
                                            if let Some(bytes) = bytes {
                                                let note = match std::fs::write(&target, bytes) {
                                                    Ok(()) => format!("saved {}", target.display()),
                                                    Err(e) => format!("save failed: {e}"),
                                                };
                                                if let Ok(mut s) = self.shared.lock() {
                                                    s.status = note;
                                                }
                                            }
                                        }
                                    }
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
                eprintln!("[file] ignoring argument {other}");
                i += 1;
            }
        }
    }
    relays // empty = the published public relays (rtc: true)
}

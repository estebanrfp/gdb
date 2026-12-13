//! Collaborative whiteboard — the native peer of `examples/whiteboard.html`.
//!
//! Three verbs and one doctrine:
//!
//!   · db.map({ query }, cb)   — the shapes, live
//!   · db.room.channel(name)   — pointers and drags, ephemeral
//!   · db.put / db.remove      — a shape created, moved (on release) or deleted
//!
//! A drag paints locally first so it never waits on the network, travels to
//! the peers over an ephemeral channel while the finger is down, and becomes
//! ONE write when it is released — not one per frame. The graph carries the
//! truth; the channel carries the motion.
//!
//! Built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run --release -- --relay ws://127.0.0.1:8080

mod ffi;

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use ffi::Db;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const ROOM: &str = "collab-board";
const CURSOR_CHANNEL: &str = "cursor-pos";
const DRAG_CHANNEL: &str = "shape-drag";
/// The page's own drag throttle.
const DRAG_THROTTLE: Duration = Duration::from_millis(30);

const BG: Color32 = Color32::from_rgb(0x0d, 0x0f, 0x12);
const BOARD: Color32 = Color32::from_rgb(0x15, 0x18, 0x1d);
const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xed);
const TEXT_2: Color32 = Color32::from_rgb(0x9a, 0xa3, 0xad);
const TEXT_3: Color32 = Color32::from_rgb(0x5c, 0x65, 0x70);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Circle,
    Square,
    Triangle,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Kind::Circle => "shape/circle",
            Kind::Square => "shape/square",
            Kind::Triangle => "shape/triangle",
        }
    }
    fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "shape/circle" => Some(Kind::Circle),
            "shape/square" => Some(Kind::Square),
            "shape/triangle" => Some(Kind::Triangle),
            _ => None,
        }
    }
}

#[derive(Clone)]
struct Shape {
    kind: Kind,
    x: f32,
    y: f32,
    /// `radius` for circles, `size` for the other two — the page's own field.
    extent: f32,
    color: Color32,
    /// The colour exactly as the page wrote it, so a round-trip through this
    /// peer never rewrites a value it did not mean to change.
    color_raw: String,
}

impl Shape {
    fn hit(&self, p: Pos2) -> bool {
        match self.kind {
            Kind::Circle => (Vec2::new(self.x, self.y) - p.to_vec2()).length() <= self.extent,
            _ => {
                (p.x - self.x).abs() <= self.extent / 2.0
                    && (p.y - self.y).abs() <= self.extent / 2.0
            }
        }
    }
}

enum Command {
    Create(serde_json::Value),
    Move { id: String, shape: Shape },
    Remove(String),
    Clear,
    Cursor(f32, f32),
    Drag { id: String, x: f32, y: f32 },
}

enum Event {
    Changed(serde_json::Value),
    Cursor { peer: String, x: f32, y: f32 },
    Drag { id: String, x: f32, y: f32 },
    Left(String),
    Peers(i32),
    Ready(String),
    Failed(String),
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1040.0, 720.0])
            .with_min_inner_size([600.0, 420.0])
            .with_title("GenosDB — Collaborative Whiteboard"),
        ..Default::default()
    };
    eframe::run_native("genosdb-whiteboard", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

fn worker(commands: Receiver<Command>, events: Sender<Event>, repaint: egui::Context) {
    let emit = |event: Event| {
        let _ = events.send(event);
        repaint.request_repaint();
    };
    let db = match Db::open(ROOM, &relays_from_args()) {
        Ok(db) => db,
        Err(e) => {
            emit(Event::Failed(format!("could not join: {e}")));
            return;
        }
    };
    emit(Event::Ready(Db::version()));

    // The shapes, live — the page's own query.
    {
        let events = events.clone();
        let repaint = repaint.clone();
        let query = serde_json::json!({ "query": { "type": { "$regex": "^shape" } } }).to_string();
        if let Err(e) = db.map_watch(Some(&query), move |change| {
            let _ = events.send(Event::Changed(change));
            repaint.request_repaint();
        }) {
            eprintln!("map watch: {e}");
        }
    }

    for name in [CURSOR_CHANNEL, DRAG_CHANNEL] {
        if let Err(e) = db.channel_open(name) {
            eprintln!("channel {name}: {e}");
        }
    }
    {
        let events = events.clone();
        let repaint = repaint.clone();
        if let Err(e) = db.on_event(move |json| {
            let Ok(event) = serde_json::from_str::<serde_json::Value>(&json) else { return };
            let peer = event["peerId"].as_str().unwrap_or_default().to_string();
            match (event["type"].as_str(), event["channel"].as_str()) {
                (Some("channelMessage"), Some(CURSOR_CHANNEL)) => {
                    let d = &event["data"];
                    let _ = events.send(Event::Cursor {
                        peer,
                        x: d["x"].as_f64().unwrap_or(0.0) as f32,
                        y: d["y"].as_f64().unwrap_or(0.0) as f32,
                    });
                }
                (Some("channelMessage"), Some(DRAG_CHANNEL)) => {
                    let d = &event["data"];
                    let _ = events.send(Event::Drag {
                        id: d["id"].as_str().unwrap_or_default().to_string(),
                        x: d["x"].as_f64().unwrap_or(0.0) as f32,
                        y: d["y"].as_f64().unwrap_or(0.0) as f32,
                    });
                }
                (Some("peerLeft"), _) => {
                    let _ = events.send(Event::Left(peer));
                }
                _ => return,
            }
            repaint.request_repaint();
        }) {
            eprintln!("event callback: {e}");
        }
    }

    let mut last_peers = -1;
    loop {
        match commands.recv_timeout(Duration::from_millis(500)) {
            Ok(Command::Create(value)) => {
                if let Err(e) = db.put(&value, None) {
                    eprintln!("create failed: {e}");
                }
            }
            Ok(Command::Move { id, shape }) => {
                // One signed write per gesture, not per frame.
                let mut value = serde_json::json!({
                    "type": shape.kind.tag(),
                    "x": shape.x, "y": shape.y,
                    "color": shape.color_raw,
                });
                let field = if shape.kind == Kind::Circle { "radius" } else { "size" };
                value[field] = serde_json::json!(shape.extent);
                if let Err(e) = db.put(&value, Some(&id)) {
                    eprintln!("move failed: {e}");
                }
            }
            Ok(Command::Remove(id)) => {
                let _ = db.remove(&id);
            }
            Ok(Command::Clear) => {
                let _ = db.clear();
            }
            Ok(Command::Cursor(x, y)) => {
                let _ = db.channel_send(CURSOR_CHANNEL, &serde_json::json!({ "x": x, "y": y }));
            }
            Ok(Command::Drag { id, x, y }) => {
                let _ = db
                    .channel_send(DRAG_CHANNEL, &serde_json::json!({ "id": id, "x": x, "y": y }));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        let peers = db.connected_peers().max(0);
        if peers != last_peers {
            last_peers = peers;
            emit(Event::Peers(peers));
        }
    }
}

/// `hsl(h, 90%, 70%)` — the page's palette for new shapes.
fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let byte = |v: f32| (((v + m) * 255.0).round().clamp(0.0, 255.0)) as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
}

/// Parse the page's `hsl(h, 90%, 70%)` back into a colour.
fn parse_hsl(raw: &str) -> Color32 {
    let inside = raw.trim_start_matches("hsl(").trim_end_matches(')');
    let parts: Vec<f32> = inside
        .split(',')
        .map(|p| p.trim().trim_end_matches('%').parse::<f32>().unwrap_or(0.0))
        .collect();
    match parts.len() {
        3 => hsl(parts[0], parts[1] / 100.0, parts[2] / 100.0),
        _ => Color32::LIGHT_GRAY,
    }
}

/// Same peer, same colour — the page derives the hue from the peer id.
fn peer_hue(id: &str) -> f32 {
    id.chars().fold(7u32, |h, c| (h.wrapping_mul(31).wrapping_add(c as u32)) % 360) as f32
}

struct App {
    commands: Sender<Command>,
    events: Receiver<Event>,
    shapes: HashMap<String, Shape>,
    /// Insertion order, so the last drawn shape is the one on top — and the
    /// first one hit.
    order: Vec<String>,
    pointers: HashMap<String, Pos2>,
    peers: i32,
    status: String,
    dragging: Option<(String, Vec2)>,
    last_drag_sent: Instant,
    last_pointer: Option<Pos2>,
    rng: u64,
    confirm_clear: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals.dark_mode = true;
        style.visuals.panel_fill = BG;
        style.visuals.override_text_color = Some(TEXT);
        cc.egui_ctx.set_style(style);

        let (commands_tx, commands_rx) = channel();
        let (events_tx, events_rx) = channel();
        let repaint = cc.egui_ctx.clone();
        std::thread::Builder::new()
            .name("genosdb-worker".into())
            .spawn(move || worker(commands_rx, events_tx, repaint))
            .expect("worker thread");
        Self {
            commands: commands_tx,
            events: events_rx,
            shapes: HashMap::new(),
            order: Vec::new(),
            pointers: HashMap::new(),
            peers: 0,
            status: "joining…".into(),
            dragging: None,
            last_drag_sent: Instant::now(),
            last_pointer: None,
            rng: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64 | 1)
                .unwrap_or(0x2545F4914F6CDD1D),
            confirm_clear: false,
        }
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f32 / (1u64 << 53) as f32
    }

    fn drain(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Changed(change) => {
                    let id = change["id"].as_str().unwrap_or_default().to_string();
                    if id.is_empty() {
                        continue;
                    }
                    if change["action"].as_str() == Some("removed") {
                        self.shapes.remove(&id);
                        self.order.retain(|o| o != &id);
                        continue;
                    }
                    let v = &change["value"];
                    let Some(kind) = v["type"].as_str().and_then(Kind::from_tag) else { continue };
                    // A shape being dragged here keeps the local position:
                    // the release will write the truth.
                    let dragging_this = self.dragging.as_ref().is_some_and(|(d, _)| d == &id);
                    let color_raw = v["color"].as_str().unwrap_or("").to_string();
                    let shape = Shape {
                        kind,
                        x: v["x"].as_f64().unwrap_or(0.0) as f32,
                        y: v["y"].as_f64().unwrap_or(0.0) as f32,
                        extent: v["radius"]
                            .as_f64()
                            .or_else(|| v["size"].as_f64())
                            .unwrap_or(40.0) as f32,
                        color: parse_hsl(&color_raw),
                        color_raw,
                    };
                    match self.shapes.get_mut(&id) {
                        Some(existing) if dragging_this => {
                            existing.color = shape.color;
                            existing.extent = shape.extent;
                        }
                        Some(existing) => *existing = shape,
                        None => {
                            self.shapes.insert(id.clone(), shape);
                            self.order.push(id);
                        }
                    }
                }
                Event::Cursor { peer, x, y } => {
                    self.pointers.insert(peer, Pos2::new(x, y));
                }
                Event::Drag { id, x, y } => {
                    // Never apply our own drag back.
                    if self.dragging.as_ref().is_some_and(|(d, _)| d == &id) {
                        continue;
                    }
                    if let Some(shape) = self.shapes.get_mut(&id) {
                        shape.x = x;
                        shape.y = y;
                    }
                }
                Event::Left(peer) => {
                    self.pointers.remove(&peer);
                }
                Event::Peers(n) => self.peers = n,
                Event::Ready(version) => self.status = format!("libgenosdb {version}"),
                Event::Failed(e) => self.status = e,
            }
        }
    }

    fn create(&mut self, kind: Kind, board: Rect) {
        let (rx, ry, hue) = (self.random(), self.random(), self.random() * 360.0);
        let mut value = serde_json::json!({
            "type": kind.tag(),
            "x": board.width() * 0.1 + rx * board.width() * 0.8,
            "y": board.height() * 0.1 + ry * board.height() * 0.8,
            "color": format!("hsl({:.0}, 90%, 70%)", hue),
        });
        let (field, extent) = match kind {
            Kind::Circle => ("radius", 35.0),
            Kind::Square => ("size", 60.0),
            Kind::Triangle => ("size", 70.0),
        };
        value[field] = serde_json::json!(extent);
        self.send(Command::Create(value));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain();

        egui::SidePanel::left("tools")
            .exact_width(190.0)
            .frame(egui::Frame::none().fill(BG).inner_margin(18.0))
            .show(ctx, |ui| {
                ui.label(RichText::new("Whiteboard").size(17.0).strong());
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Shapes live in the graph. Pointers and drags ride an \
                                   ephemeral channel — only the release is written.")
                        .size(11.5)
                        .color(TEXT_2),
                );
                ui.add_space(18.0);
                let board = ctx.available_rect();
                if ui.button(RichText::new("Add circle").size(13.0)).clicked() {
                    self.create(Kind::Circle, board);
                }
                ui.add_space(6.0);
                if ui.button(RichText::new("Add square").size(13.0)).clicked() {
                    self.create(Kind::Square, board);
                }
                ui.add_space(6.0);
                if ui.button(RichText::new("Add triangle").size(13.0)).clicked() {
                    self.create(Kind::Triangle, board);
                }
                ui.add_space(18.0);
                if self.confirm_clear {
                    ui.label(RichText::new("Clear the board?").size(12.0).color(TEXT));
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Yes").size(12.0)).clicked() {
                            self.send(Command::Clear);
                            self.shapes.clear();
                            self.order.clear();
                            self.confirm_clear = false;
                        }
                        if ui.button(RichText::new("No").size(12.0)).clicked() {
                            self.confirm_clear = false;
                        }
                    });
                } else if ui.button(RichText::new("Clear all").size(13.0)).clicked() {
                    self.confirm_clear = !self.shapes.is_empty();
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(RichText::new(&self.status).monospace().size(10.0).color(TEXT_3));
                    ui.label(
                        RichText::new(format!("{} shapes", self.shapes.len()))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_3),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} peer{}",
                            self.peers,
                            if self.peers == 1 { "" } else { "s" }
                        ))
                        .monospace()
                        .size(11.0)
                        .color(if self.peers > 0 { Color32::from_rgb(0x4c, 0xaf, 0x50) } else { TEXT_3 }),
                    );
                    ui.label(
                        RichText::new("double-click a shape to delete")
                            .size(10.5)
                            .color(TEXT_3),
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BOARD))
            .show(ctx, |ui| self.board(ui));
    }
}

impl App {
    fn board(&mut self, ui: &mut egui::Ui) {
        let (response, painter) =
            ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let origin = response.rect.min.to_vec2();
        let local = |p: Pos2| Pos2::new(p.x - origin.x, p.y - origin.y);

        // ── Gestures ───────────────────────────────────────────────────
        if let Some(hover) = response.hover_pos() {
            let here = local(hover);
            // One send per frame, coalesced to the latest position: the
            // mouse moves faster than the display refreshes.
            if self.last_pointer.map_or(true, |p| p.distance(here) > 0.5) {
                self.last_pointer = Some(here);
                self.send(Command::Cursor(here.x, here.y));
            }
        }
        if response.drag_started() {
            if let Some(p) = response.interact_pointer_pos().map(local) {
                if let Some(id) = self.top_shape_at(p) {
                    let shape = &self.shapes[&id];
                    self.dragging = Some((id, Vec2::new(p.x - shape.x, p.y - shape.y)));
                }
            }
        }
        if response.dragged() {
            if let (Some((id, offset)), Some(p)) =
                (self.dragging.clone(), response.interact_pointer_pos().map(local))
            {
                if let Some(shape) = self.shapes.get_mut(&id) {
                    // Paint locally first so the drag never waits on the
                    // network, then tell the peers.
                    shape.x = p.x - offset.x;
                    shape.y = p.y - offset.y;
                    let (x, y) = (shape.x, shape.y);
                    if self.last_drag_sent.elapsed() >= DRAG_THROTTLE {
                        self.last_drag_sent = Instant::now();
                        self.send(Command::Drag { id, x, y });
                    }
                }
            }
        }
        if response.drag_stopped() {
            if let Some((id, _)) = self.dragging.take() {
                if let Some(shape) = self.shapes.get(&id).cloned() {
                    self.send(Command::Move { id, shape });
                }
            }
        }
        if response.double_clicked() {
            if let Some(p) = response.interact_pointer_pos().map(local) {
                if let Some(id) = self.top_shape_at(p) {
                    self.shapes.remove(&id);
                    self.order.retain(|o| o != &id);
                    self.send(Command::Remove(id));
                }
            }
        }

        // ── Render ─────────────────────────────────────────────────────
        for id in &self.order {
            let Some(shape) = self.shapes.get(id) else { continue };
            let at = Pos2::new(shape.x, shape.y) + origin;
            match shape.kind {
                Kind::Circle => {
                    painter.circle_filled(at, shape.extent, shape.color);
                }
                Kind::Square => {
                    painter.rect_filled(
                        Rect::from_center_size(at, Vec2::splat(shape.extent)),
                        4.0,
                        shape.color,
                    );
                }
                Kind::Triangle => {
                    // The page's equilateral triangle: height = size·√3/2.
                    let h = shape.extent * 3f32.sqrt() / 2.0;
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(at.x, at.y - h / 2.0),
                            Pos2::new(at.x - shape.extent / 2.0, at.y + h / 2.0),
                            Pos2::new(at.x + shape.extent / 2.0, at.y + h / 2.0),
                        ],
                        shape.color,
                        Stroke::NONE,
                    ));
                }
            }
        }

        for (peer, at) in &self.pointers {
            let color = hsl(peer_hue(peer), 0.9, 0.7);
            let p = *at + origin;
            painter.circle_filled(p, 5.0, color);
            painter.circle_stroke(p, 5.0, Stroke::new(1.5_f32, BOARD));
            painter.text(
                p + Vec2::new(9.0, -2.0),
                egui::Align2::LEFT_TOP,
                peer.chars().take(4).collect::<String>(),
                egui::FontId::monospace(10.0),
                color,
            );
        }
    }

    /// Reversed: the last drawn shape is the one on top, so it is hit first.
    fn top_shape_at(&self, p: Pos2) -> Option<String> {
        self.order
            .iter()
            .rev()
            .find(|id| self.shapes.get(*id).is_some_and(|s| s.hit(p)))
            .cloned()
    }
}

/// `--relay <url>` (repeatable). No relay = the reference's public
/// relays, so it pairs with the hosted page.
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
                eprintln!("ignoring unknown argument: {other}");
                i += 1;
            }
        }
    }
    relays
}

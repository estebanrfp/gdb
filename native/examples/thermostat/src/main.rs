//! GenosDB Thermostat — the native peer of `examples/thermostat.html`.
//!
//! One shared node (`shared-thermostat`) IS the thermostat: `{ type,
//! target_temperature, has_leaf, away, updatedAt }`. Every window renders
//! it, any window rewrites it, and the graph converges them — the page in
//! a browser and this dial move together.
//!
//! The read side is `gdb_get_watch`, the browser's reactive
//! `db.get(id, callback)`: the callback fires with the node now, again on
//! every strictly-newer change, and with null on removal. No polling and
//! no query machinery for a single known id.
//!
//! Ambient temperature is SIMULATED locally (the page's 500 ms interval:
//! drift half a degree toward the target, derive hvac state and the leaf)
//! and never synced — each window heats its own room, exactly like the
//! page. Only user actions write: drag or the ± buttons (target), the
//! LEAF and AWAY toggles.
//!
//!   UI thread (egui)  ──commands──▶  worker thread (owns the Db handle)
//!        ▲                                   │
//!        └──────────── events ───────────────┘  get_watch + room events
//!                                               feed the same queue.
//!
//! Built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run --release -- --relay ws://127.0.0.1:8080

mod ffi;

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use ffi::Db;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const ROOM: &str = "thermostat-sync";
const NODE_ID: &str = "shared-thermostat";

// The page's dial constants.
const DIAMETER: f32 = 400.0;
const RADIUS: f32 = DIAMETER / 2.0;
const MIN_T: f64 = 10.0;
const MAX_T: f64 = 30.0;
const NUM_TICKS: usize = 30;
const TICK_DEGREES: f32 = 300.0;
const OFFSET_DEGREES: f32 = 176.0 - (360.0 - TICK_DEGREES) / 2.0; // 146
const TICKS_OUTER: f32 = DIAMETER / 30.0;
const TICKS_INNER: f32 = DIAMETER / 10.0;

// The page's palette.
const PAGE_BG: Color32 = Color32::from_rgb(0x01, 0x21, 0x29);
const BORDER: Color32 = Color32::from_rgb(0xff, 0x90, 0x00);
const HEATING: Color32 = Color32::from_rgb(0xff, 0x8a, 0x65);
const COOLING: Color32 = Color32::from_rgb(0x1b, 0x7e, 0xc4);
const NORMAL: Color32 = Color32::from_rgb(0x1d, 0x86, 0x1d);
const LEAF_GREEN: Color32 = Color32::from_rgb(0x13, 0xeb, 0x13);

#[derive(Clone, Copy, PartialEq)]
enum Hvac {
    Off,
    Heating,
    Cooling,
    Normal,
}

/// The synced surface plus the local simulation.
struct Thermostat {
    target: f64,
    ambient: f64,
    hvac: Hvac,
    has_leaf: bool,
    away: bool,
}

enum Command {
    /// The page's `syncState`: rewrite the shared node with these values.
    Sync { target: f64, has_leaf: bool, away: bool },
}

enum Event {
    /// The reactive get fired with the node's current value (a `null` —
    /// not here yet, or removed — is dropped before it gets this far).
    Remote { target: f64, has_leaf: bool, away: bool },
    Peers(i32),
    Ready(String),
    Failed(String),
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([560.0, 620.0])
            .with_min_inner_size([460.0, 520.0])
            .with_title("GenosDB Thermostat"),
        ..Default::default()
    };
    eframe::run_native(
        "genosdb-thermostat",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The peer: owns the handle, writes on user actions, watches the node.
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

    let state_json = |target: f64, has_leaf: bool, away: bool| {
        serde_json::json!({
            "type": "thermostat",
            "target_temperature": target,
            "has_leaf": has_leaf,
            "away": away,
            "updatedAt": now_ms(),
        })
    };

    // Subscribe reactively — db.get(id, callback), once. The watch holds
    // for a node this peer does not have yet: its first call says whether
    // the node is here (`null` = not yet), and the same watch fires when it
    // arrives. A fresh room is seeded with the page's defaults, as the page
    // does when its own `get` comes back empty.
    let (first_tx, first_rx) = channel();
    let subscribed = {
        let (events, repaint) = (events.clone(), repaint.clone());
        db.get_watch(NODE_ID, move |node| {
            let _ = first_tx.send(node.is_null()); // only the first one is read
            if node.is_null() {
                return; // not here yet, or removed — the page ignores both
            }
            let value = &node["value"];
            let _ = events.send(Event::Remote {
                target: value["target_temperature"].as_f64().unwrap_or(20.0),
                has_leaf: value["has_leaf"].as_bool().unwrap_or(false),
                away: value["away"].as_bool().unwrap_or(false),
            });
            repaint.request_repaint();
        })
    };
    match subscribed {
        Ok(_) => {
            if first_rx.recv_timeout(Duration::from_secs(2)) == Ok(true) {
                if let Err(e) = db.put(&state_json(20.0, false, false), NODE_ID) {
                    eprintln!("seed failed: {e}");
                }
            }
        }
        Err(e) => eprintln!("get_watch failed: {e}"),
    }

    // Presence: any room event is a reason to re-read the peer count.
    {
        let events = events.clone();
        let repaint = repaint.clone();
        if let Err(e) = db.on_event(move |_json| {
            let _ = events.send(Event::Peers(-2)); // sentinel: re-read below
            repaint.request_repaint();
        }) {
            eprintln!("event callback: {e}");
        }
    }

    let mut last_peers = -1;
    loop {
        let command = match commands.recv_timeout(Duration::from_millis(500)) {
            Ok(command) => Some(command),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Some(Command::Sync { target, has_leaf, away }) = command {
            if let Err(e) = db.put(&state_json(target, has_leaf, away), NODE_ID) {
                eprintln!("sync failed: {e}");
            }
        }
        let peers = db.connected_peers().max(0);
        if peers != last_peers {
            last_peers = peers;
            emit(Event::Peers(peers));
        }
    }
}

struct App {
    commands: Sender<Command>,
    events: Receiver<Event>,
    nest: Thermostat,
    peers: i32,
    status: String,
    /// The page's isRemoteUpdate guard: while applying a remote value,
    /// nothing is written back.
    applying_remote: bool,
    last_sim: Instant,
    dragging: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals.dark_mode = true;
        style.visuals.panel_fill = PAGE_BG;
        style.visuals.override_text_color = Some(Color32::WHITE);
        cc.egui_ctx.set_style(style);
        // Arrows and dots: of egui's default faces only Hack, the monospace one,
        // has them. Let proportional text fall back to it instead of a box.
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.entry(egui::FontFamily::Proportional).or_default().push("Hack".into());
        cc.egui_ctx.set_fonts(fonts);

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
            nest: Thermostat {
                target: 20.0,
                ambient: 20.0,
                hvac: Hvac::Off,
                has_leaf: false,
                away: false,
            },
            peers: 0,
            status: "connecting…".into(),
            applying_remote: false,
            last_sim: Instant::now(),
            dragging: false,
        }
    }

    /// The page's `syncState` — a user action rewrites the shared node.
    fn sync(&self) {
        if self.applying_remote {
            return;
        }
        let _ = self.commands.send(Command::Sync {
            target: self.nest.target,
            has_leaf: self.nest.has_leaf,
            away: self.nest.away,
        });
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Remote { target, has_leaf, away } => {
                    // The remote value lands without echoing back — the
                    // page's isRemoteUpdate flag.
                    self.applying_remote = true;
                    self.nest.target = target.clamp(MIN_T, MAX_T);
                    self.nest.has_leaf = has_leaf;
                    self.nest.away = away;
                    self.applying_remote = false;
                }
                Event::Peers(n) if n >= 0 => self.peers = n,
                Event::Peers(_) => {} // sentinel tick; the worker re-reads
                Event::Ready(version) => self.status = format!("libgenosdb {version}"),
                Event::Failed(e) => self.status = e,
            }
        }
    }

    /// The page's 500 ms interval, verbatim: ambient drifts half a degree
    /// toward the target, hvac state follows, the leaf lives in 19..23.
    /// Local only — each window heats its own room.
    fn simulate(&mut self) {
        if self.last_sim.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_sim = Instant::now();
        let n = &mut self.nest;
        n.has_leaf = n.ambient < 23.0 && n.ambient > 19.0;
        if n.ambient < n.target {
            n.ambient += 0.5;
            n.hvac = Hvac::Heating;
        } else if n.ambient > n.target {
            n.ambient -= 0.5;
            n.hvac = Hvac::Cooling;
        } else {
            n.hvac = Hvac::Normal;
        }
    }

    fn set_target(&mut self, value: f64) {
        // The page's restrictTargetTemperature: nearest 0.5, clamped.
        let rounded = ((value * 2.0).round() / 2.0).clamp(MIN_T, MAX_T);
        if (rounded - self.nest.target).abs() > f64::EPSILON {
            self.nest.target = rounded;
            self.sync();
        }
    }
}

/// Rotate `point` about `origin` by `degrees` — the page's rotatePoint.
fn rotate(point: Pos2, degrees: f32, origin: Pos2) -> Pos2 {
    let radians = degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let (x, y) = (point.x - origin.x, point.y - origin.y);
    Pos2::new(x * cos - y * sin + origin.x, x * sin + y * cos + origin.y)
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        self.simulate();

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(PAGE_BG))
            .show(ctx, |ui| {
                let available = ui.available_rect_before_wrap();
                let scale = (available.width().min(available.height()) / (DIAMETER + 60.0))
                    .min(1.0);
                let side = DIAMETER * scale;
                let origin = Pos2::new(
                    available.center().x - side / 2.0,
                    available.center().y - side / 2.0,
                );
                let to_screen =
                    |p: Pos2| Pos2::new(origin.x + p.x * scale, origin.y + p.y * scale);
                self.dial(ui, to_screen, scale);
            });

        // Status + peers, the page's fixed corner pills.
        egui::Area::new(egui::Id::new("status"))
            .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-10.0, 10.0))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    let synced = self.status.starts_with("libgenosdb");
                    ui.label(
                        egui::RichText::new(if synced { "● Synced" } else { "● Connecting" })
                            .size(12.0)
                            .color(if synced {
                                Color32::from_rgb(0x4c, 0xaf, 0x50)
                            } else {
                                Color32::from_rgb(0xf4, 0x43, 0x36)
                            }),
                    );
                    ui.label(
                        egui::RichText::new(format!("Peers: {}", self.peers))
                            .size(12.0)
                            .color(if self.peers > 0 {
                                Color32::from_rgb(0x4c, 0xaf, 0x50)
                            } else {
                                Color32::from_gray(0x66)
                            }),
                    );
                });
            });

        // The simulation needs its half-second heartbeat.
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    /// The Nest-style dial — the page's SVG, painted: same radii, same
    /// 300° tick arc at the same offset, same state colours.
    fn dial(&mut self, ui: &mut egui::Ui, to_screen: impl Fn(Pos2) -> Pos2, scale: f32) {
        let center = to_screen(Pos2::new(RADIUS, RADIUS));
        let painter = ui.painter();

        // Border ring + state-coloured face.
        let face = match (self.nest.away, self.nest.hvac) {
            (_, Hvac::Off) => Color32::from_rgba_unmultiplied(34, 34, 34, 23),
            (_, Hvac::Heating) => HEATING,
            (_, Hvac::Cooling) => COOLING,
            (_, Hvac::Normal) => NORMAL,
        };
        painter.circle_stroke(
            center,
            (RADIUS + 4.0 + 4.0) * scale,
            Stroke::new(8.0 * scale, BORDER),
        );
        painter.circle_filled(center, (RADIUS + 4.0) * scale, face);

        // Ticks: 30 thin quads over 300°, rotated about the centre. Active
        // between ambient and target (collapsed to one when away), the two
        // ends larger.
        let (v_min, v_max) = if self.nest.away {
            (self.nest.ambient, self.nest.ambient)
        } else {
            (
                self.nest.ambient.min(self.nest.target),
                self.nest.ambient.max(self.nest.target),
            )
        };
        let range = MAX_T - MIN_T;
        let tick_of = |v: f64| {
            (((v - MIN_T) / range * NUM_TICKS as f64).round() as i64)
                .clamp(0, NUM_TICKS as i64 - 1) as usize
        };
        let (min_tick, max_tick) = (tick_of(v_min), tick_of(v_max));
        let theta = TICK_DEGREES / NUM_TICKS as f32;
        for i in 0..NUM_TICKS {
            let large = i == min_tick || i == max_tick;
            let active = i >= min_tick && i <= max_tick;
            let (half_w, inner) = if large {
                (1.5, TICKS_INNER + 10.0)
            } else {
                (1.0, TICKS_INNER)
            };
            let quad = [
                Pos2::new(RADIUS - half_w, TICKS_OUTER),
                Pos2::new(RADIUS + half_w, TICKS_OUTER),
                Pos2::new(RADIUS + half_w, inner),
                Pos2::new(RADIUS - half_w, inner),
            ];
            let degrees = i as f32 * theta - OFFSET_DEGREES;
            let points: Vec<Pos2> = quad
                .into_iter()
                .map(|p| to_screen(rotate(p, degrees, Pos2::new(RADIUS, RADIUS))))
                .collect();
            painter.add(egui::Shape::convex_polygon(
                points,
                if active {
                    Color32::from_white_alpha(204)
                } else {
                    Color32::from_white_alpha(77)
                },
                Stroke::NONE,
            ));
        }

        // Centre: the AMBIENT temperature, big (the page's 5em label) — or
        // AWAY. The half-degree rides as a superscript, page-style.
        if self.nest.away {
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                "AWAY",
                FontId::proportional(72.0 * scale),
                Color32::WHITE,
            );
        } else {
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                format!("{}", self.nest.ambient.floor() as i64),
                FontId::proportional(80.0 * scale),
                Color32::WHITE,
            );
            if self.nest.ambient.fract() != 0.0 {
                painter.text(
                    to_screen(Pos2::new(RADIUS + RADIUS / 3.0, RADIUS - RADIUS / 8.0)),
                    egui::Align2::CENTER_CENTER,
                    "5",
                    FontId::proportional(40.0 * scale),
                    Color32::WHITE,
                );
            }
        }

        // The target readout and its ± buttons, the page's y=280 row.
        let row_y = 280.0;
        painter.text(
            to_screen(Pos2::new(RADIUS, row_y)),
            egui::Align2::CENTER_CENTER,
            format!(
                "{}{}",
                self.nest.target.floor() as i64,
                if self.nest.target.fract() != 0.0 { " ⁵" } else { "" }
            ),
            FontId::proportional(22.0 * scale),
            Color32::WHITE,
        );

        // The leaf, when earned: a simple painted leaf (font glyphs are
        // tofu in egui's default fonts), the page's green.
        if self.nest.has_leaf && !self.nest.away {
            let leaf_center = to_screen(Pos2::new(RADIUS, RADIUS * 1.55));
            let size = 22.0 * scale;
            let mut points = Vec::new();
            for i in 0..=16 {
                let t = i as f32 / 16.0;
                points.push(Pos2::new(
                    leaf_center.x - size / 2.0 + t * size,
                    leaf_center.y - (t * std::f32::consts::PI).sin() * size * 0.42,
                ));
            }
            for i in (0..=16).rev() {
                let t = i as f32 / 16.0;
                points.push(Pos2::new(
                    leaf_center.x - size / 2.0 + t * size,
                    leaf_center.y + (t * std::f32::consts::PI).sin() * size * 0.18,
                ));
            }
            painter.add(egui::Shape::convex_polygon(
                points,
                LEAF_GREEN,
                Stroke::NONE,
            ));
        }

        // ── Interaction ────────────────────────────────────────────────
        let dial_rect = Rect::from_center_size(center, Vec2::splat(DIAMETER * scale));
        let response = ui.interact(dial_rect, egui::Id::new("dial"), egui::Sense::click_and_drag());

        // Drag anywhere on the dial: the angle IS the target — the page's
        // drag-to-set, without its axis-lock ceremony.
        if response.dragged() || response.drag_started() {
            if let Some(pos) = response.interact_pointer_pos() {
                let v = Vec2::new(pos.x - center.x, pos.y - center.y);
                if v.length() > 40.0 * scale {
                    self.dragging = true;
                    // Tick angles: value v sits at (v-min)/range*300 - 146
                    // degrees, measured like rotate() — from straight UP,
                    // clockwise. atan2 gives the same frame rotated 90°.
                    let mut degrees = v.y.atan2(v.x).to_degrees() + 90.0 + OFFSET_DEGREES;
                    while degrees < 0.0 {
                        degrees += 360.0;
                    }
                    while degrees > 360.0 {
                        degrees -= 360.0;
                    }
                    if degrees <= TICK_DEGREES + 8.0 {
                        let value =
                            MIN_T + (degrees.min(TICK_DEGREES) as f64 / TICK_DEGREES as f64) * range;
                        self.set_target(value);
                    }
                }
            }
        } else {
            self.dragging = false;
        }

        // ± buttons beside the target readout.
        let button = |ui: &mut egui::Ui, dx: f32, label: &str, delta: f64| {
            let pos = to_screen(Pos2::new(RADIUS + dx, row_y));
            let rect = Rect::from_center_size(pos, Vec2::splat(36.0 * scale));
            let response = ui.interact(
                rect,
                egui::Id::new(("dial-btn", label.to_string())),
                egui::Sense::click(),
            );
            let alpha = if response.hovered() { 153 } else { 77 };
            ui.painter()
                .circle_filled(pos, 18.0 * scale, Color32::from_white_alpha(alpha));
            ui.painter().text(
                pos,
                egui::Align2::CENTER_CENTER,
                label,
                FontId::proportional(20.0 * scale),
                PAGE_BG,
            );
            if response.clicked() {
                delta
            } else {
                0.0
            }
        };
        let delta = button(ui, -50.0, "−", -0.5) + button(ui, 50.0, "+", 0.5);
        if delta != 0.0 {
            let target = self.nest.target;
            self.set_target(target + delta);
        }

        // LEAF / AWAY toggles, the page's two small circles below.
        let toggle = |ui: &mut egui::Ui, dx: f32, label: &str, on: bool| {
            let pos = to_screen(Pos2::new(RADIUS + dx, 340.0));
            let rect = Rect::from_center_size(pos, Vec2::splat(30.0 * scale));
            let response = ui.interact(
                rect,
                egui::Id::new(("dial-chk", label.to_string())),
                egui::Sense::click(),
            );
            let fill = if on {
                Color32::from_white_alpha(204)
            } else {
                Color32::TRANSPARENT
            };
            ui.painter()
                .circle(pos, 8.0 * scale, fill, Stroke::new(1.5_f32, Color32::from_white_alpha(128)));
            ui.painter().text(
                pos + Vec2::new(0.0, 20.0 * scale),
                egui::Align2::CENTER_CENTER,
                label,
                FontId::proportional(10.0 * scale),
                Color32::from_white_alpha(153),
            );
            response.clicked()
        };
        if toggle(ui, -35.0, "LEAF", self.nest.has_leaf) {
            self.nest.has_leaf = !self.nest.has_leaf;
            self.sync();
        }
        if toggle(ui, 35.0, "AWAY", self.nest.away) {
            self.nest.away = !self.nest.away;
            self.sync();
        }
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

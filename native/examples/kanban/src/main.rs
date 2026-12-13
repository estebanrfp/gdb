//! Kanban — the native peer of `examples/kanban.html`.
//!
//! A board with no board: there is no "column" entity anywhere. A task is a
//! node `{ column, text, createdAt }`, and the column is just a field on it.
//! Moving a card between columns is one `db.put` rewriting that field —
//! which is why two peers can drag different cards at once and nothing
//! collides: they are writing different nodes.
//!
//!   · db.map({ field: 'createdAt', order: 'asc' }, cb)  — the board, live
//!   · db.put(task) / db.put(task, id)                   — create, or move
//!   · db.remove(id)                                     — delete
//!
//! `createdAt` survives a move — the page rebuilds it from the DOM, this
//! peer from its own mirror — so a card keeps its place in the order
//! instead of jumping to the end of the column it lands in.
//!
//! Built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run --release -- --relay ws://127.0.0.1:8080

mod ffi;

use eframe::egui::{self, Color32, RichText};
use ffi::Db;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

const ROOM: &str = "kanbanGraph";
const COLUMNS: [&str; 3] = ["To Do", "In Progress", "Done"];

// ── Design tokens ──────────────────────────────────────────────────────
// The minimal-ui dark system, carried over verbatim: an 8px spacing base,
// four background steps, three text weights and one accent. Nothing here is
// picked by eye — every value is a token, which is what keeps a board of
// repeated parts looking deliberate.
const BG: Color32 = Color32::from_rgb(0x0d, 0x0d, 0x0d); // bg-primary
const SURFACE: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1a); // bg-secondary
const SURFACE_HOVER: Color32 = Color32::from_rgb(0x26, 0x26, 0x26); // bg-tertiary
const TEXT: Color32 = Color32::from_rgb(0xff, 0xff, 0xff); // text-primary
const TEXT_2: Color32 = Color32::from_rgb(0x8a, 0x93, 0x9b); // text-secondary
const TEXT_3: Color32 = Color32::from_rgb(0x55, 0x55, 0x55); // text-tertiary
const ACCENT: Color32 = Color32::from_rgb(0x20, 0x81, 0xe2); // accent-primary
const SUCCESS: Color32 = Color32::from_rgb(0x34, 0xc7, 0x59);
const WARNING: Color32 = Color32::from_rgb(0xff, 0x95, 0x00);
const BORDER: Color32 = Color32::from_rgb(0x35, 0x38, 0x40); // border-subtle

// Spacing, on the 8px base.
const S2: f32 = 8.0;
const S3: f32 = 12.0;
const S4: f32 = 16.0;
const S5: f32 = 24.0;
const S6: f32 = 32.0;
// Radii.
const R_SM: f32 = 6.0;
const R_MD: f32 = 10.0;

/// A dot of colour per column — the only chroma on the board, and the one
/// thing that tells the three lanes apart at a glance.
fn column_tint(name: &str) -> Color32 {
    match name {
        "In Progress" => WARNING,
        "Done" => SUCCESS,
        _ => TEXT_3,
    }
}

#[derive(Clone)]
struct Task {
    id: String,
    text: String,
    column: String,
    created_at: i64,
}

enum Command {
    Add { column: String, text: String },
    Move { id: String, task: Task },
    Remove(String),
}

enum Event {
    Changed(serde_json::Value),
    Peers(i32),
    Ready(String),
    Failed(String),
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 680.0])
            .with_min_inner_size([620.0, 400.0])
            .with_title("GenosDB — Kanban"),
        ..Default::default()
    };
    eframe::run_native("genosdb-kanban", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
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

    {
        let events = events.clone();
        let repaint = repaint.clone();
        if let Err(e) = db.map_watch(Some(r#"{"field":"createdAt","order":"asc"}"#), move |change| {
            let _ = events.send(Event::Changed(change));
            repaint.request_repaint();
        }) {
            eprintln!("map watch: {e}");
        }
    }

    let mut last_peers = -1;
    loop {
        match commands.recv_timeout(Duration::from_millis(500)) {
            Ok(Command::Add { column, text }) => {
                let task = serde_json::json!({
                    "column": column, "text": text, "createdAt": now_ms()
                });
                if let Err(e) = db.put(&task, None) {
                    eprintln!("add failed: {e}");
                }
            }
            Ok(Command::Move { id, task }) => {
                // The whole move: one field rewritten on one node. createdAt
                // is carried over so the card keeps its place in the order.
                let value = serde_json::json!({
                    "column": task.column, "text": task.text, "createdAt": task.created_at
                });
                if let Err(e) = db.put(&value, Some(&id)) {
                    eprintln!("move failed: {e}");
                }
            }
            Ok(Command::Remove(id)) => {
                let _ = db.remove(&id);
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

struct App {
    commands: Sender<Command>,
    events: Receiver<Event>,
    tasks: Vec<Task>,
    drafts: [String; 3],
    peers: i32,
    status: String,
    /// Where each card was drawn last frame — egui's own hover flag is
    /// consumed by the drag source, so the pointer test is done here.
    card_rects: HashMap<String, egui::Rect>,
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
            tasks: Vec::new(),
            drafts: Default::default(),
            peers: 0,
            status: "joining…".into(),
            card_rects: HashMap::new(),
        }
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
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
                        self.tasks.retain(|t| t.id != id);
                        continue;
                    }
                    let v = &change["value"];
                    let (Some(text), Some(column)) = (v["text"].as_str(), v["column"].as_str())
                    else {
                        continue; // the page ignores nodes without both, too
                    };
                    let task = Task {
                        id: id.clone(),
                        text: text.to_string(),
                        column: column.to_string(),
                        created_at: v["createdAt"].as_i64().unwrap_or(0),
                    };
                    match self.tasks.iter_mut().find(|t| t.id == id) {
                        Some(slot) => *slot = task,
                        None => self.tasks.push(task),
                    }
                    self.tasks.sort_by(|a, b| {
                        a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id))
                    });
                }
                Event::Peers(n) => self.peers = n,
                Event::Ready(version) => self.status = format!("libgenosdb {version}"),
                Event::Failed(e) => self.status = e,
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain();

        egui::TopBottomPanel::top("head")
            .frame(
                egui::Frame::none()
                    .fill(BG)
                    .inner_margin(egui::Margin {
                        left: S6,
                        right: S6,
                        top: S5,
                        bottom: S4,
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Board").size(20.0).strong().color(TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (dot, _) =
                            ui.allocate_exact_size(egui::vec2(S2, S2), egui::Sense::hover());
                        ui.painter().circle_filled(
                            dot.center(),
                            3.0,
                            if self.peers > 0 { SUCCESS } else { TEXT_3 },
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{} peer{}",
                                self.peers,
                                if self.peers == 1 { "" } else { "s" }
                            ))
                            .size(12.0)
                            .color(TEXT_2),
                        );
                    });
                });
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "The column is a field on the task — moving a card is one write.",
                    )
                    .size(12.0)
                    .color(TEXT_3),
                );
            });

        egui::TopBottomPanel::bottom("bar")
            .frame(
                egui::Frame::none()
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(S6, S3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} tasks", self.tasks.len()))
                            .size(11.5)
                            .color(TEXT_3),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(&self.status).size(11.5).color(TEXT_3));
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG)
                    .inner_margin(egui::Margin::symmetric(S6, 0.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = S5;
                        let width =
                            (ui.available_width() - S5 * 2.0) / COLUMNS.len() as f32;
                        for (n, column) in COLUMNS.iter().enumerate() {
                            // A vertical parent: the drop zone lays its content out
                            // like the ui it sits in, and the row is horizontal.
                            ui.vertical(|ui| self.column(ui, n, column, width));
                        }
                    });
                });
            });

        // A card released outside any column simply stays where it was:
        // egui drops the payload and no zone claims it.
    }
}

impl App {
    fn column(&mut self, ui: &mut egui::Ui, index: usize, name: &str, width: f32) {
        // The column itself is not a box. A minimal board lets the cards be
        // the only surfaces; the lane is defined by its heading and the air
        // around it, and only draws a shape while something is over it.
        let frame = egui::Frame::none()
            .inner_margin(egui::Margin {
                left: 0.0,
                right: 0.0,
                top: 0.0,
                bottom: S4,
            })
            .rounding(R_MD);

        let (_, dropped) = ui.dnd_drop_zone::<String, _>(frame, |ui| {
            ui.set_width(width);
            ui.set_min_height(ui.available_height());

            // ── Heading: dot, name, count ──────────────────────────────
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(
                    egui::vec2(S2, S2),
                    egui::Sense::hover(),
                );
                ui.painter().circle_filled(dot.center(), 3.5, column_tint(name));
                ui.add_space(S2 - 4.0);
                ui.label(RichText::new(name).size(14.0).strong().color(TEXT));
                ui.add_space(6.0);
                let count = self.tasks.iter().filter(|t| t.column == name).count();
                ui.label(RichText::new(count.to_string()).size(12.0).color(TEXT_3));
            });
            ui.add_space(S4);

            let here: Vec<Task> =
                self.tasks.iter().filter(|t| t.column == name).cloned().collect();
            let mut remove: Option<String> = None;
            for task in &here {
                if self.card(ui, task) {
                    remove = Some(task.id.clone());
                }
            }
            if let Some(id) = remove {
                self.tasks.retain(|t| t.id != id);
                self.send(Command::Remove(id));
            }

            // ── New task: a ghost field until it is focused ─────────────
            ui.add_space(S2 / 2.0);
            let mut draft = std::mem::take(&mut self.drafts[index]);
            let focused = ui.memory(|m| m.has_focus(egui::Id::new(("draft", index))));
            let field_bg = if focused { SURFACE_HOVER } else { Color32::TRANSPARENT };
            let field = egui::Frame::none()
                .fill(field_bg)
                .rounding(R_SM)
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    if focused { ACCENT } else { Color32::TRANSPARENT },
                ))
                .inner_margin(egui::Margin::symmetric(S3 - 2.0, S2 + 1.0))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut draft)
                            .id(egui::Id::new(("draft", index)))
                            .frame(false)
                            .hint_text(RichText::new("+  New task").size(13.0).color(TEXT_3))
                            .text_color(TEXT)
                            .desired_width(f32::INFINITY),
                    )
                })
                .inner;
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let text = draft.trim().to_string();
                if !text.is_empty() {
                    self.send(Command::Add { column: name.to_string(), text });
                    draft.clear();
                }
                field.request_focus();
            }
            self.drafts[index] = draft;
        });

        if let Some(id) = dropped {
            let id = id.to_string();
            if let Some(task) = self.tasks.iter().find(|t| t.id == id) {
                if task.column != name {
                    let mut moved = task.clone();
                    moved.column = name.to_string();
                    // Paint the move at once; the echo confirms it. The whole
                    // move is one field on one node.
                    if let Some(slot) = self.tasks.iter_mut().find(|t| t.id == id) {
                        slot.column = name.to_string();
                    }
                    self.send(Command::Move { id, task: moved });
                }
            }
        }
    }

    /// Returns true when the card asked to be deleted.
    fn card(&mut self, ui: &mut egui::Ui, task: &Task) -> bool {
        let drag_id = egui::Id::new(("card", &task.id));
        let mut delete = false;

        if ui.ctx().is_being_dragged(drag_id) {
            // The card is under the cursor now; leave a hollow so the lane
            // keeps its shape while it travels.
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 44.0),
                egui::Sense::hover(),
            );
            ui.painter()
                .rect_stroke(rect, R_MD, egui::Stroke::new(1.0_f32, BORDER));
            ui.add_space(S3);
        }

        let hovered = ui.ctx().is_pointer_over_area()
            && ui
                .ctx()
                .pointer_latest_pos()
                .is_some_and(|p| self.card_rects.get(&task.id).is_some_and(|r| r.contains(p)));

        let inner = ui.dnd_drag_source(drag_id, task.id.clone(), |ui| {
            egui::Frame::none()
                .fill(if hovered { SURFACE_HOVER } else { SURFACE })
                .rounding(R_MD)
                .stroke(egui::Stroke::new(1.0_f32, BORDER))
                .inner_margin(S4 - 2.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        // The text takes the room; the delete only shows up
                        // when the pointer is on the card.
                        ui.add(
                            egui::Label::new(
                                RichText::new(&task.text).size(13.5).color(TEXT),
                            )
                            .wrap(),
                        );
                        if hovered {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::TOP),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("×").size(15.0).color(TEXT_3),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        delete = true;
                                    }
                                },
                            );
                        }
                    });
                });
        });
        self.card_rects.insert(task.id.clone(), inner.response.rect);
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        ui.add_space(S3);
        delete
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

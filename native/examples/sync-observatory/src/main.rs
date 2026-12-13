//! GenosDB native sync observatory — a peer of `examples/sync-observatory.html`.
//!
//! The sync protocol, made visible: a working todolist (same ordered query,
//! same writes) plus three live figures counting what the engine's sync
//! layer does on every peer encounter — digest gate (nothing sent: both
//! sides identical), delta sent, full state sent. The browser reads them
//! from its `debug: true` log stream; native asks the engine itself
//! (`gdb_sync_stats`). Reset replica runs the page's experiment: clear is
//! LOCAL (nothing broadcast) and reconnected peers send the graph back.
//! Same room (default `sync-observatory`, or pass one as an
//! argument — the page's `?db=`). Built ONLY on the public artifact
//! (libgenosdb + genosdb.h):
//!
//!   UI thread (egui)  ──commands──▶  worker thread (owns the Db handle)
//!        ▲                                   │  FFI calls, refresh on
//!        └────────── task snapshots ◀────────┘  events or own mutations
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run --release -- --relay ws://127.0.0.1:8080

mod ffi;

use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

use eframe::egui;
use ffi::Db;

/// `--relay <url>` (repeatable) and the page's `?db=<name>`: the first
/// other argument, or the default room. No relay = the reference's public
/// relays, so it pairs with the hosted page.
fn args() -> (Vec<String>, String) {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut relays = Vec::new();
    let mut room = None;
    let mut i = 0;
    while i < argv.len() {
        if argv[i] == "--relay" && i + 1 < argv.len() {
            relays.push(argv[i + 1].clone());
            i += 2;
        } else {
            if room.is_none() {
                room = Some(argv[i].clone());
            }
            i += 1;
        }
    }
    (relays, room.unwrap_or_else(|| "sync-observatory".into()))
}

#[derive(Clone)]
struct Task {
    id: String,
    text: String,
    done: bool,
    /// Creation time, carried in the value — the sort field every peer
    /// queries by, so the ORDER comes from the engine, not from any UI.
    created_at: i64,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Everything the worker can wake up for. Commands, query changes and room
/// events share ONE queue, so the worker blocks on a single receiver and
/// reacts the instant any of them arrives — no polling interval stands
/// between a local write and its row.
enum Wake {
    Ui(Command),
    /// A node the query watch emitted — local write or remote, same path.
    Changed(serde_json::Value),
    /// Presence moved; only the peer count needs re-reading.
    Room,
}

enum Command {
    Add(String),
    Toggle(String),
    Rename(String, String),
    Remove(String),
    /// The page's experiment: db.clear() — local only, nothing broadcast.
    Reset,
}

struct Snapshot {
    tasks: Vec<Task>,
    peers: i32,
    status: String,
    /// (digest gate, delta sent, full state sent) — the protocol, counted.
    stats: (u64, u64, u64),
}

/// The peer: owns the handle, executes commands, refreshes on room events.
fn worker(wakes: Receiver<Wake>, wake: Sender<Wake>, snapshots: Sender<Snapshot>, repaint: egui::Context) {
    let publish = |snapshot: Snapshot| {
        let _ = snapshots.send(snapshot);
        repaint.request_repaint();
    };

    let (relays, room) = args();
    let db = match Db::open(&room, &relays) {
        Ok(db) => db,
        Err(e) => {
            publish(Snapshot {
                tasks: Vec::new(),
                peers: 0,
                status: format!("could not join: {e}"),
                stats: (0, 0, 0),
            });
            return;
        }
    };

    // Room events land here; any of them is a reason to re-read the graph
    // (a `channelMessage` on syncGraph is a remote write already applied).
    {
        let wake = wake.clone();
        if let Err(e) = db.on_event(move |_kind| {
            let _ = wake.send(Wake::Room);
        }) {
            eprintln!("event callback: {e}");
        }
    }

    // The reactive half — `db.map(options, callback)` (genosdb 0.26): the same
    // query the browser page runs, subscribed once. The engine evaluates
    // it on every applied change, local and remote alike, and hands this
    // app per-node deltas; the list below is a MIRROR of those events —
    // no polling, no re-reading the graph anywhere.
    {
        let wake = wake.clone();
        if let Err(e) = db.map_watch(Some(r#"{"field":"createdAt","order":"asc"}"#), move |change| {
            let _ = wake.send(Wake::Changed(change));
        }) {
            eprintln!("map watch: {e}");
        }
    }

    let mut tasks: Vec<Task> = Vec::new();
    let apply = |tasks: &mut Vec<Task>, event: &serde_json::Value| {
        let id = event["id"].as_str().unwrap_or_default().to_string();
        match event["action"].as_str() {
            Some("removed") => tasks.retain(|t| t.id != id),
            _ => {
                let task = Task {
                    id: id.clone(),
                    text: event["value"]["text"].as_str().unwrap_or_default().to_string(),
                    done: event["value"]["completed"].as_bool().unwrap_or(false),
                    created_at: event["value"]["createdAt"].as_i64().unwrap_or(0),
                };
                match tasks.iter_mut().find(|t| t.id == id) {
                    Some(slot) => *slot = task,
                    None => tasks.push(task),
                }
                // The page's own order, kept locally: the engine sorted the
                // initial batch; later arrivals slot in by the same field.
                tasks.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
            }
        }
    };

    let snapshot = |tasks: &[Task], db: &Db| Snapshot {
        tasks: tasks.to_vec(),
        peers: db.connected_peers().max(0),
        status: format!("libgenosdb {}", Db::version()),
        stats: db.sync_stats(),
    };
    publish(snapshot(&tasks, &db));

    // Running a UI command, kept out of the wake-up path below so that
    // path stays one line per event kind.
    let run = |db: &Db, tasks: &[Task], command: Command| -> Result<(), String> {
        // `createdAt` is preserved across edits (minted on first touch for
        // tasks that predate the field), matching the page.
        let keep = |t: &Task| if t.created_at > 0 { t.created_at } else { now_ms() };
        match command {
            Command::Add(text) => db
                .put(
                    &serde_json::json!({
                        "text": text, "completed": false, "createdAt": now_ms()
                    }),
                    None,
                )
                .map(drop),
            Command::Toggle(id) => match tasks.iter().find(|t| t.id == id) {
                Some(t) => db
                    .put(
                        &serde_json::json!({
                            "text": &t.text, "completed": !t.done, "createdAt": keep(t)
                        }),
                        Some(&id),
                    )
                    .map(drop),
                None => Ok(()),
            },
            Command::Rename(id, text) => match tasks.iter().find(|t| t.id == id) {
                Some(t) => db
                    .put(
                        &serde_json::json!({
                            "text": text, "completed": t.done, "createdAt": keep(t)
                        }),
                        Some(&id),
                    )
                    .map(drop),
                None => Ok(()),
            },
            Command::Remove(id) => db.remove(&id),
            // Local by design: the engine empties this replica and resets
            // its watermark; the map watch emits the removals, so the mirror
            // empties itself. Peers send it all back.
            Command::Reset => db.clear(),
        }
    };

    // ONE blocking receive, no timeout. Every wake-up is something that
    // actually happened, so a task typed here is echoed by the engine and
    // drawn in the same breath — the old 250 ms poll made a local write
    // arrive with the latency of a remote one.
    while let Ok(first) = wakes.recv() {
        let mut next = Some(first);
        // Drain what is already queued: an initial batch or a catch-up
        // repaints once, not once per node.
        while let Some(wake) = next {
            match wake {
                Wake::Ui(command) => {
                    if let Err(e) = run(&db, &tasks, command) {
                        eprintln!("command failed: {e}");
                    }
                }
                Wake::Changed(change) => apply(&mut tasks, &change),
                Wake::Room => {} // presence moved; the snapshot re-reads the count
            }
            next = wakes.try_recv().ok();
        }
        publish(snapshot(&tasks, &db));
    }
}

/// Catppuccin Mocha plus a readable type scale — egui's defaults are tuned
/// for dense tooling, not for an app read at arm's length.
fn apply_style(ctx: &egui::Context) {
    catppuccin_egui::set_theme(ctx, catppuccin_egui::MOCHA);
    let mut style = (*ctx.style()).clone();
    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::new(26.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(16.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(16.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(15.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.icon_width = 22.0;
    style.spacing.icon_width_inner = 14.0;
    style.spacing.interact_size.y = 34.0;
    ctx.set_style(style);
}

/// A rounded surface card — the input row and every task live in one.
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

/// A hand-painted circular check — egui's stock checkbox is a dim square
/// that reads as broken next to the cards, and glyph checkmarks depend on
/// font coverage. A circle outline at rest; a filled green disc with a
/// painted ✓ when done; a brighter ring on hover.
fn check_circle(ui: &mut egui::Ui, checked: bool) -> egui::Response {
    let mocha = catppuccin_egui::MOCHA;
    let size = egui::vec2(22.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let center = rect.center();
    let radius = 9.0;
    let painter = ui.painter();
    if checked {
        painter.circle_filled(center, radius, mocha.green);
        // The checkmark, as geometry: short stroke down-right, long stroke up-right.
        let stroke = egui::Stroke::new(2.2_f32, mocha.base);
        painter.line_segment(
            [center + egui::vec2(-4.0, 0.5), center + egui::vec2(-1.2, 3.4)],
            stroke,
        );
        painter.line_segment(
            [center + egui::vec2(-1.2, 3.4), center + egui::vec2(4.2, -3.2)],
            stroke,
        );
    } else {
        let ring = if response.hovered() {
            mocha.lavender
        } else {
            mocha.overlay0
        };
        painter.circle_stroke(center, radius, egui::Stroke::new(1.6_f32, ring));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A painted presence dot — the `●` glyph is not in egui's fonts and falls
/// back to the replacement box.
fn presence_dot(ui: &mut egui::Ui, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

/// A frameless icon button that shows a colored ring on hover.
fn icon_button(ui: &mut egui::Ui, icon: &str, ring: egui::Color32, tip: &str) -> bool {
    let button = ui
        .add(egui::Button::new(egui::RichText::new(icon).size(16.0)).frame(false))
        .on_hover_text(tip);
    if button.hovered() {
        ui.painter()
            .rect_stroke(button.rect.expand(2.0), 6.0, egui::Stroke::new(1.0_f32, ring));
    }
    button.clicked()
}

struct App {
    commands: Sender<Wake>,
    snapshots: Receiver<Snapshot>,
    tasks: Vec<Task>,
    peers: i32,
    status: String,
    stats: (u64, u64, u64),
    draft: String,
    editing: Option<(String, String)>,
    focus_edit: bool,
    confirm_reset: bool,
}

/// One protocol figure — number above, label below, in its own card.
fn stat_figure(ui: &mut egui::Ui, value: String, label: &str, color: egui::Color32) {
    egui::Frame::none()
        .fill(catppuccin_egui::MOCHA.surface0)
        .rounding(egui::Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(14.0, 8.0))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.label(egui::RichText::new(value).size(24.0).strong().color(color));
                ui.label(
                    egui::RichText::new(label)
                        .small()
                        .color(catppuccin_egui::MOCHA.subtext0),
                );
            });
        });
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_style(&cc.egui_ctx);
        let (commands_tx, commands_rx) = channel::<Wake>();
        let worker_tx = commands_tx.clone(); // the engine's callbacks write here too
        let (snapshots_tx, snapshots_rx) = channel();
        let repaint = cc.egui_ctx.clone();
        std::thread::Builder::new()
            .name("genosdb-worker".into())
            .spawn(move || worker(commands_rx, worker_tx, snapshots_tx, repaint))
            .expect("worker thread");
        Self {
            commands: commands_tx,
            snapshots: snapshots_rx,
            tasks: Vec::new(),
            peers: 0,
            status: "joining…".into(),
            stats: (0, 0, 0),
            draft: String::new(),
            editing: None,
            focus_edit: false,
            confirm_reset: false,
        }
    }

    /// Hand a command to the worker. It travels the same queue the engine's
    /// own events use, so the write and its echo arrive in order.
    fn command(&self, command: Command) {
        let _ = self.commands.send(Wake::Ui(command));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        loop {
            match self.snapshots.try_recv() {
                Ok(s) => {
                    self.tasks = s.tasks;
                    self.peers = s.peers;
                    self.status = s.status;
                    self.stats = s.stats;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        let mocha = catppuccin_egui::MOCHA;

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(mocha.base)
                    .inner_margin(egui::Margin::symmetric(18.0, 14.0)),
            )
            .show(ctx, |ui| {
                // Header: title left, presence right.
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("Sync observatory").color(mocha.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (dot, label) = if self.peers > 0 {
                            (mocha.green, format!("{} peer(s)", self.peers))
                        } else {
                            (mocha.yellow, "looking for peers…".to_string())
                        };
                        ui.label(egui::RichText::new(label).small().color(mocha.subtext0));
                        presence_dot(ui, dot);
                    });
                });
                ui.label(
                    egui::RichText::new(format!(
                        "the sync protocol, made visible — room \"{}\"",
                        args().1
                    ))
                    .small()
                    .color(mocha.subtext0),
                );
                ui.add_space(10.0);

                // The three protocol figures plus the node count — the page's
                // stat strip. On a converged room only the gate should grow.
                let (gate, delta, full) = self.stats;
                ui.columns(4, |columns| {
                    stat_figure(&mut columns[0], gate.to_string(), "digest gate", mocha.green);
                    stat_figure(&mut columns[1], delta.to_string(), "delta sent", mocha.blue);
                    stat_figure(&mut columns[2], full.to_string(), "full state sent", mocha.peach);
                    stat_figure(
                        &mut columns[3],
                        self.tasks.len().to_string(),
                        "nodes",
                        mocha.text,
                    );
                });
                ui.add_space(12.0);

                // New-task card: Enter adds and keeps the focus.
                card(ui, |ui| {
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.draft)
                            .hint_text(
                                egui::RichText::new("What needs doing?").color(mocha.overlay0),
                            )
                            .font(egui::TextStyle::Body)
                            .frame(false)
                            .desired_width(f32::INFINITY),
                    );
                    let entered =
                        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if entered && !self.draft.trim().is_empty() {
                        self.command(Command::Add(self.draft.trim().to_string()));
                        self.draft.clear();
                        field.request_focus();
                    }
                });

                ui.add_space(4.0);
                let open = self.tasks.iter().filter(|t| !t.done).count();
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{open} open · {} total", self.tasks.len()))
                            .small()
                            .color(mocha.subtext0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.confirm_reset {
                            if ui
                                .button(egui::RichText::new("Confirm reset").color(mocha.red))
                                .on_hover_text(
                                    "db.clear() — LOCAL only, nothing broadcast; \
                                     reconnected peers send the graph straight back",
                                )
                                .clicked()
                            {
                                self.command(Command::Reset);
                                self.confirm_reset = false;
                            }
                            if ui.button("Cancel").clicked() {
                                self.confirm_reset = false;
                            }
                        } else if ui
                            .button("Reset replica")
                            .on_hover_text(
                                "The experiment this page exists for: clear this \
                                 replica locally and watch the peers sync it back",
                            )
                            .clicked()
                        {
                            self.confirm_reset = true;
                        }
                        ui.label(egui::RichText::new(&self.status).small().color(mocha.overlay0));
                    });
                });
                ui.add_space(4.0);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    if self.tasks.is_empty() {
                        ui.add_space(32.0);
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new("✨").size(28.0));
                            ui.label(
                                egui::RichText::new(
                                    "Nothing yet — add a task above, or in the browser page.",
                                )
                                .color(mocha.subtext0),
                            );
                        });
                    }
                    let tasks = self.tasks.clone();
                    for task in &tasks {
                        let is_editing =
                            self.editing.as_ref().is_some_and(|(id, _)| id == &task.id);
                        card(ui, |ui| {
                            ui.horizontal(|ui| {
                                if check_circle(ui, task.done).clicked() {
                                    self.command(Command::Toggle(task.id.clone()));
                                }

                                if is_editing {
                                    // Inline edit: Enter saves, Escape cancels.
                                    let mut save = false;
                                    let mut cancel = false;
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            save |= icon_button(ui, "✔", mocha.green, "Save (Enter)");
                                            let (_, draft) =
                                                self.editing.as_mut().expect("editing row");
                                            let field = ui.add(
                                                egui::TextEdit::singleline(draft)
                                                    .font(egui::TextStyle::Body)
                                                    .frame(false)
                                                    .desired_width(ui.available_width()),
                                            );
                                            if self.focus_edit {
                                                field.request_focus();
                                                self.focus_edit = false;
                                            }
                                            save |= field.lost_focus()
                                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            cancel |=
                                                ui.input(|i| i.key_pressed(egui::Key::Escape));
                                        },
                                    );
                                    if save {
                                        if let Some((id, draft)) = self.editing.take() {
                                            let trimmed = draft.trim();
                                            if !trimmed.is_empty() {
                                                self.command(Command::Rename(id, trimmed.to_string()));
                                            }
                                        }
                                    } else if cancel {
                                        self.editing = None;
                                    }
                                } else {
                                    let label = if task.done {
                                        egui::RichText::new(&task.text)
                                            .strikethrough()
                                            .color(mocha.overlay1)
                                    } else {
                                        egui::RichText::new(&task.text).color(mocha.text)
                                    };
                                    ui.label(label);

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(ui, "🗑", mocha.red, "Delete") {
                                                self.command(Command::Remove(task.id.clone()));
                                            }
                                            if icon_button(ui, "✏", mocha.mauve, "Edit") {
                                                self.editing =
                                                    Some((task.id.clone(), task.text.clone()));
                                                self.focus_edit = true;
                                            }
                                        },
                                    );
                                }
                            });
                        });
                    }
                });
            });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([560.0, 760.0])
            .with_min_inner_size([460.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "GenosDB — Sync observatory (native)",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

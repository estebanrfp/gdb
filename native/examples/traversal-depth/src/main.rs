//! How deep `$edge` goes — the native peer of
//! `examples/traversal-depth.html`.
//!
//! One query walks an entire descendant tree and returns only the nodes that
//! match. The setup links two chains of 50 nodes each; the query starts at
//! one of them, so depth is followed and the other chain is never visited.
//!
//! The whole point is that there is NO traversal code here. Three verbs:
//!
//!   · db.put(value)      — a node; its id comes back
//!   · db.link(from, to)  — a directed edge between two nodes
//!   · db.map({ query })  — the traversal, as a plain query object
//!
//! Built ONLY on the public artifact: libgenosdb + include/genosdb.h.

mod ffi;

use eframe::egui::{self, Color32, FontId, RichText};
use ffi::Db;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

const ROOM: &str = "genosdb-traversal-depth";
/// The page's own numbers: 50 links deep, asking for everything past 45.
const DEPTH: usize = 50;
const MIN_LEVEL: i64 = 45;

// The page's palette, dark profile.
const BG: Color32 = Color32::from_rgb(0x0d, 0x0f, 0x12);
const PANEL: Color32 = Color32::from_rgb(0x15, 0x18, 0x1d);
const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xed);
const TEXT_2: Color32 = Color32::from_rgb(0x9a, 0xa3, 0xad);
const TEXT_3: Color32 = Color32::from_rgb(0x5c, 0x65, 0x70);
const ACCENT: Color32 = Color32::from_rgb(0x4c, 0x8d, 0xff);
const OK: Color32 = Color32::from_rgb(0x3f, 0xb9, 0x50);

/// One matched node, as the result list shows it.
struct Hit {
    level: i64,
    chain: String,
}

struct Outcome {
    hits: Vec<Hit>,
    elapsed_ms: f64,
    at: String,
}

enum Command {
    Run,
}

enum Event {
    Log(String),
    Ready,
    Result(Outcome),
    Failed(String),
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 700.0])
            .with_min_inner_size([560.0, 420.0])
            .with_title("GenosDB — Traversal depth with $edge"),
        ..Default::default()
    };
    eframe::run_native(
        "genosdb-traversal-depth",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

/// The starting point is found by an ordinary match; `$edge` filters its
/// descendants. Both halves are ONE plain object — no traversal code.
fn deep_query() -> serde_json::Value {
    serde_json::json!({
        "type": "ChainStart",
        "chain": "SuccessChain",
        "$edge": { "level": { "$gt": MIN_LEVEL } }
    })
}

fn worker(commands: Receiver<Command>, events: Sender<Event>, repaint: egui::Context) {
    let emit = |event: Event| {
        let _ = events.send(event);
        repaint.request_repaint();
    };

    let db = match Db::open(ROOM) {
        Ok(db) => db,
        Err(e) => {
            emit(Event::Failed(format!("could not open: {e}")));
            return;
        }
    };

    if let Err(e) = db.clear() {
        emit(Event::Failed(format!("clear failed: {e}")));
        return;
    }
    emit(Event::Log("Database cleared.".into()));

    // Two chains: one to walk, one that must be left alone.
    let build = |chain: &str| -> Result<(), String> {
        let mut ids = Vec::with_capacity(DEPTH + 1);
        for level in 0..=DEPTH {
            let node = serde_json::json!({
                "type": if level == 0 { "ChainStart" } else { "ChainNode" },
                "level": level,
                "chain": chain,
            });
            ids.push(db.put(&node, None)?);
        }
        for i in 0..DEPTH {
            db.link(&ids[i], &ids[i + 1])?;
        }
        Ok(())
    };
    for chain in ["SuccessChain", "FailureChain"] {
        if let Err(e) = build(chain) {
            emit(Event::Failed(format!("build failed: {e}")));
            return;
        }
        emit(Event::Log(format!("Linked {DEPTH} nodes into '{chain}'.")));
    }
    emit(Event::Log(format!("Ready. {} nodes in the graph.", (DEPTH + 1) * 2)));
    emit(Event::Ready);

    while let Ok(Command::Run) = commands.recv() {
        let opts = serde_json::json!({ "query": deep_query() }).to_string();
        let started = Instant::now();
        match db.map(Some(&opts)) {
            Ok(nodes) => {
                let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                // Sorted by depth so the traversal itself is legible.
                let mut hits: Vec<Hit> = nodes
                    .iter()
                    .map(|n| Hit {
                        level: n["value"]["level"].as_i64().unwrap_or(-1),
                        chain: n["value"]["chain"].as_str().unwrap_or("").to_string(),
                    })
                    .collect();
                hits.sort_by_key(|h| h.level);
                emit(Event::Result(Outcome { hits, elapsed_ms, at: clock() }));
            }
            Err(e) => emit(Event::Failed(format!("query failed: {e}"))),
        }
    }
}

/// Local wall time, HH:MM:SS — the page's `toLocaleTimeString`.
fn clock() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let day = secs % 86_400;
    format!("{:02}:{:02}:{:02}", day / 3600, (day % 3600) / 60, day % 60)
}

struct App {
    commands: Sender<Command>,
    events: Receiver<Event>,
    log: Vec<String>,
    outcome: Option<Outcome>,
    ready: bool,
    status: String,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_style(&cc.egui_ctx);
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
            log: Vec::new(),
            outcome: None,
            ready: false,
            status: format!("libgenosdb {}", Db::version()),
        }
    }
}

fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals.dark_mode = true;
    style.visuals.panel_fill = BG;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.widgets.inactive.weak_bg_fill = ACCENT;
    style.visuals.widgets.hovered.weak_bg_fill = ACCENT.linear_multiply(1.2);
    ctx.set_style(style);
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Log(line) => self.log.push(line),
                Event::Ready => self.ready = true,
                Event::Result(outcome) => self.outcome = Some(outcome),
                Event::Failed(e) => {
                    self.status = e.clone();
                    self.log.push(e);
                }
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(24.0))
            .show(ctx, |ui| {
                ui.columns(2, |cols| {
                    self.input_panel(&mut cols[0]);
                    self.output_panel(&mut cols[1]);
                });
            });
    }
}

impl App {
    fn input_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, |ui| {
            ui.label(RichText::new("How deep $edge goes").size(20.0).strong());
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "One query walks an entire descendant tree and returns only the nodes \
                     that match. The setup links two chains of {DEPTH} nodes each; the query \
                     starts at one of them, so depth is followed and the other chain is never \
                     visited."
                ))
                .size(13.0)
                .color(TEXT_2),
            );
            ui.add_space(20.0);
            ui.label(RichText::new("The query").size(15.0).strong());
            ui.add_space(6.0);
            let pretty = serde_json::to_string_pretty(&deep_query()).unwrap_or_default();
            egui::Frame::none()
                .fill(BG)
                .inner_margin(12.0)
                .rounding(6.0)
                .show(ui, |ui| {
                    ui.label(RichText::new(pretty).monospace().size(12.0).color(ACCENT));
                });
            ui.add_space(20.0);
            let label = if self.ready {
                format!("Find descendants past level {MIN_LEVEL}")
            } else {
                "Building the chains…".into()
            };
            if ui
                .add_enabled(self.ready, egui::Button::new(RichText::new(label).size(14.0)))
                .clicked()
            {
                let _ = self.commands.send(Command::Run);
            }
            ui.add_space(12.0);
            ui.label(RichText::new(&self.status).monospace().size(11.0).color(TEXT_3));
        });
    }

    fn output_panel(&mut self, ui: &mut egui::Ui) {
        panel(ui, |ui| {
            match &self.outcome {
                None => {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Run the query to walk the chain")
                                .size(14.0)
                                .color(TEXT_3),
                        );
                    });
                }
                Some(outcome) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Result").size(17.0).strong());
                        ui.label(RichText::new(&outcome.at).size(12.0).color(TEXT_3));
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        stat(ui, &outcome.hits.len().to_string(), "nodes matched", OK);
                        stat(ui, &format!("{:.2}", outcome.elapsed_ms), "milliseconds", TEXT);
                        stat(ui, &((DEPTH + 1) * 2).to_string(), "nodes in the graph", TEXT);
                    });
                    ui.add_space(12.0);
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .id_salt("hits")
                        .show(ui, |ui| {
                            for hit in &outcome.hits {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("level {}", hit.level))
                                            .monospace()
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(&hit.chain).size(12.0).color(TEXT_2),
                                    );
                                });
                            }
                        });
                }
            }

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(RichText::new("Setup").size(13.0).color(TEXT_2));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt("log").max_height(120.0).show(ui, |ui| {
                for line in &self.log {
                    ui.label(RichText::new(line).monospace().size(11.0).color(TEXT_3));
                }
            });
        });
    }
}

fn panel(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(PANEL)
        .rounding(10.0)
        .inner_margin(20.0)
        .show(ui, |ui| {
            ui.set_min_height(ui.available_height());
            add(ui);
        });
}

fn stat(ui: &mut egui::Ui, value: &str, label: &str, color: Color32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(value).font(FontId::proportional(26.0)).color(color).strong());
        ui.label(RichText::new(label).size(11.0).color(TEXT_3));
    });
    ui.add_space(20.0);
}

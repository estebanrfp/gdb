//! GenosDB native graph — a peer of `examples/graph.html`.
//!
//! Same room (`genosdb-graph`), same seed, same gestures: click to select
//! (which writes the node's own sub-query into the editor), Shift+click a
//! second node to link them — or unlink, if already linked (`db.unlink`,
//! genosdb 0.26.0) — double-click to delete. Enter in the query field runs it and
//! the matches light up. Run this beside the browser page and every edge
//! drawn or undone syncs both ways.
//!
//!   UI thread (egui)  ──commands──▶  worker thread (owns the Db handle)
//!        ▲                                   │  FFI calls, refresh on
//!        └───────────── updates ◀────────────┘  events or own mutations
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run --release -- --relay ws://127.0.0.1:8080

mod design;
mod ffi;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::Duration;

use design::token::*;
use eframe::egui;
use ffi::Db;
use serde_json::{json, Value};

const ROOM: &str = "genosdb-graph";

/// The page's sample graph, ids and all — fixed ids are what make re-seeding
/// safe: the same eight nodes are rewritten rather than eight more created.
const SEED: [(&str, &str, &str); 8] = [
    ("ana", "User", "Ana"),
    ("bob", "User", "Bob"),
    ("post-intro", "Post", "Intro to GenosDB"),
    ("post-queries", "Post", "Advanced Queries"),
    ("post-p2p", "Post", "P2P Networking"),
    ("tag-database", "Tag", "database"),
    ("tag-p2p", "Tag", "p2p"),
    ("tag-javascript", "Tag", "javascript"),
];
const SEED_LINKS: [(&str, &str); 7] = [
    ("ana", "post-intro"),
    ("ana", "post-queries"),
    ("bob", "post-p2p"),
    ("post-intro", "tag-database"),
    ("post-intro", "tag-javascript"),
    ("post-queries", "tag-database"),
    ("post-p2p", "tag-p2p"),
];

#[derive(Clone)]
struct GNode {
    id: String,
    name: String,
    ntype: String,
    edges: Vec<String>,
}

/// Everything the worker can wake up for. Commands, query changes and room
/// events share ONE queue, so the worker blocks on a single receiver and
/// reacts the instant any of them arrives — no polling interval stands
/// between a local write and its node.
enum Wake {
    Ui(Command),
    /// A node the query watch emitted — local write or remote, same path.
    Changed(serde_json::Value),
    /// Presence moved; only the peer count needs re-reading.
    Room,
}

enum Command {
    Add { ntype: String, name: String },
    Link(String, String),
    Unlink(String, String),
    Remove(String),
    Reset,
    Query(Value),
}

enum Update {
    Snapshot {
        nodes: Vec<GNode>,
        peers: i32,
        engine: String,
    },
    QueryResult {
        matched: HashSet<String>,
        elapsed_ms: f64,
    },
    Status(String, Tone),
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Plain,
    Ok,
    Error,
}

/// The peer: owns the handle, executes commands, refreshes on room events.
fn worker(wakes: Receiver<Wake>, wake: Sender<Wake>, updates: Sender<Update>, repaint: egui::Context) {
    let publish = |update: Update| {
        let _ = updates.send(update);
        repaint.request_repaint();
    };

    let db = match Db::open(ROOM, &relays_from_args()) {
        Ok(db) => db,
        Err(e) => {
            publish(Update::Status(format!("could not join: {e}"), Tone::Error));
            return;
        }
    };

    {
        let wake = wake.clone();
        if let Err(e) = db.on_event(move |_kind| {
            let _ = wake.send(Wake::Room);
        }) {
            eprintln!("event callback: {e}");
        }
    }

    // The page's own subscription — `db.map({}, callback)` — through the
    // C ABI's reactive half: initial results first, then per-node deltas
    // for every change the engine applies, local and remote alike. The
    // BTreeMap below is a MIRROR of those events; nothing re-reads the
    // graph anywhere.
    {
        let wake = wake.clone();
        if let Err(e) = db.map_watch(None, move |change| {
            let _ = wake.send(Wake::Changed(change));
        }) {
            eprintln!("map watch: {e}");
        }
    }
    let mut mirror: std::collections::BTreeMap<String, GNode> = std::collections::BTreeMap::new();
    let apply = |mirror: &mut std::collections::BTreeMap<String, GNode>,
                 event: &serde_json::Value| {
        let id = event["id"].as_str().unwrap_or_default().to_string();
        match event["action"].as_str() {
            Some("removed") => {
                mirror.remove(&id);
            }
            _ => {
                mirror.insert(
                    id.clone(),
                    GNode {
                        id,
                        name: event["value"]["name"].as_str().unwrap_or("—").to_string(),
                        ntype: event["value"]["type"].as_str().unwrap_or("Node").to_string(),
                        edges: event["edges"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|e| e.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    },
                );
            }
        }
    };
    let seed = |db: &Db| {
        for (id, ntype, name) in SEED {
            let _ = db.put(&json!({ "type": ntype, "name": name }), Some(id));
        }
        for (from, to) in SEED_LINKS {
            let _ = db.link(from, to);
        }
    };
    let snapshot = |mirror: &std::collections::BTreeMap<String, GNode>, db: &Db| {
        Update::Snapshot {
            nodes: mirror.values().cloned().collect(),
            peers: db.connected_peers().max(0),
            engine: format!("libgenosdb {}", Db::version()),
        }
    };

    // The page seeds only an EMPTY graph — `db.map({ $limit: 1 })`.
    if db
        .map(Some(r#"{"limit":1}"#))
        .map(|r| r.is_empty())
        .unwrap_or(false)
    {
        seed(&db);
    }
    publish(snapshot(&mirror, &db));
    publish(Update::Status(
        "Ready. Press Enter in the query to see it walk the links.".into(),
        Tone::Plain,
    ));

    // ONE blocking receive, no timeout. Every wake-up is something that
    // actually happened, so a node created here is echoed by the engine and
    // drawn in the same breath — the old 250 ms poll made a local write
    // arrive with the latency of a remote one.
    while let Ok(first) = wakes.recv() {
        let mut next = Some(first);
        // Drain what is already queued: an initial batch or a catch-up
        // repaints once, not once per node.
        while let Some(wake) = next {
            match wake {
                Wake::Ui(command) => {
                let result = match command {
                    Command::Add { ntype, name } => {
                        db.put(&json!({ "type": ntype, "name": name }), None)
                    }
                    Command::Link(a, b) => db.link(&a, &b),
                    Command::Unlink(a, b) => db.unlink(&a, &b),
                    Command::Remove(id) => db.remove(&id),
                    Command::Reset => {
                        // One node at a time, never `db.clear()`: a remove is a
                        // write every peer replicates; clear is local and the
                        // other window would replay everything just deleted.
                        let ids: Vec<String> = mirror.keys().cloned().collect();
                        for id in ids {
                            let _ = db.remove(&id);
                        }
                        seed(&db);
                        publish(Update::Status("Sample graph restored.".into(), Tone::Ok));
                        Ok(())
                    }
                    Command::Query(query) => {
                        let started = std::time::Instant::now();
                        match db.map(Some(&json!({ "query": query }).to_string())) {
                            Ok(results) => {
                                let matched: HashSet<String> = results
                                    .iter()
                                    .filter_map(|r| r["id"].as_str().map(str::to_string))
                                    .collect();
                                publish(Update::QueryResult {
                                    matched,
                                    elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
                                });
                                Ok(())
                            }
                            Err(e) => Err(e),
                        }
                    }
                };
                    if let Err(e) = result {
                        publish(Update::Status(e, Tone::Error));
                    }
                }
                Wake::Changed(change) => apply(&mut mirror, &change), // the stream IS the drawing
                Wake::Room => {} // presence moved; the snapshot re-reads the count
            }
            next = wakes.try_recv().ok();
        }
        publish(snapshot(&mirror, &db));
    }
}

/// The page's `edgeFilterFor`: walk everything reachable from `id` and offer
/// the reached TYPES as the `$edge` sub-filter — `{}` for a leaf.
fn edge_filter_for(nodes: &[GNode], id: &str) -> Value {
    let by_id: HashMap<&str, &GNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut types: Vec<String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::from([id]);
    let mut queue: VecDeque<&str> = by_id
        .get(id)
        .map(|n| n.edges.iter().map(String::as_str).collect())
        .unwrap_or_default();
    while let Some(next) = queue.pop_front() {
        if !seen.insert(next) {
            continue;
        }
        let Some(node) = by_id.get(next) else { continue };
        if !types.contains(&node.ntype) {
            types.push(node.ntype.clone());
        }
        queue.extend(node.edges.iter().map(String::as_str));
    }
    match types.len() {
        0 => json!({}),
        1 => json!({ "type": types[0] }),
        _ => json!({ "type": { "$in": types } }),
    }
}

/// What a click means, resolved by the UI exactly as the page's `linkTo`:
/// plain selects (toggling), Shift links — or unlinks, if already linked.
enum Gesture {
    Select,
    LinkTo,
    Delete,
}

struct Confirm {
    title: String,
    body: String,
    confirm_label: String,
    action: Command,
}

struct App {
    commands: Sender<Wake>,
    updates: Receiver<Update>,
    nodes: Vec<GNode>,
    peers: i32,
    engine: String,
    status: (String, Tone),
    selected: Option<String>,
    matched: HashSet<String>,
    query_text: String,
    query_invalid: bool,
    draft_type: String,
    draft_name: String,
    confirm: Option<Confirm>,
    positions: HashMap<String, egui::Pos2>,
    dragging: Option<String>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        design::install(&cc.egui_ctx);
        let (commands_tx, commands_rx) = channel::<Wake>();
        let worker_tx = commands_tx.clone(); // the engine's callbacks write here too
        let (updates_tx, updates_rx) = channel();
        let repaint = cc.egui_ctx.clone();
        std::thread::Builder::new()
            .name("genosdb-worker".into())
            .spawn(move || worker(commands_rx, worker_tx, updates_tx, repaint))
            .expect("worker thread");
        Self {
            commands: commands_tx,
            updates: updates_rx,
            nodes: Vec::new(),
            peers: 0,
            engine: String::new(),
            status: ("Loading…".into(), Tone::Plain),
            selected: None,
            matched: HashSet::new(),
            query_text: String::new(),
            query_invalid: false,
            draft_type: "User".into(),
            draft_name: String::new(),
            confirm: None,
            positions: HashMap::new(),
            dragging: None,
        }
    }

    fn label_of(&self, id: &str) -> String {
        self.nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.name.clone())
            .unwrap_or_else(|| "—".into())
    }

    /// The page's `select`: toggle, and write the node's own sub-query into
    /// the editor. The old highlight goes — a highlight that outlives its
    /// question is a lie.
    fn select(&mut self, id: &str) {
        self.selected = if self.selected.as_deref() == Some(id) {
            None
        } else {
            Some(id.to_string())
        };
        if let Some(selected) = self.selected.clone() {
            let node = self.nodes.iter().find(|n| n.id == selected);
            let (ntype, name) = node
                .map(|n| (n.ntype.clone(), n.name.clone()))
                .unwrap_or_default();
            let query = json!({
                "type": ntype,
                "name": name,
                "$edge": edge_filter_for(&self.nodes, &selected),
            });
            self.query_text = serde_json::to_string_pretty(&query).unwrap_or_default();
            self.query_invalid = false;
            self.matched.clear();
            self.status = ("Press Enter to run this query.".into(), Tone::Plain);
        }
    }

    /// The page's `linkTo`: Shift+click on a second node links — or unlinks,
    /// if that edge already exists.
    fn link_to(&mut self, target: &str) {
        let Some(selected) = self.selected.clone() else {
            self.status = (
                "Select a node first, then Shift+click another.".into(),
                Tone::Error,
            );
            return;
        };
        if selected == target {
            self.status = ("A node cannot link to itself.".into(), Tone::Error);
            return;
        }
        let linked = self
            .nodes
            .iter()
            .find(|n| n.id == selected)
            .is_some_and(|n| n.edges.iter().any(|e| e == target));
        self.command(if linked {
            Command::Unlink(selected.clone(), target.to_string())
        } else {
            Command::Link(selected.clone(), target.to_string())
        });
        self.status = (
            format!(
                "{} {} → {}",
                if linked { "Unlinked" } else { "Linked" },
                self.label_of(&selected),
                self.label_of(target)
            ),
            Tone::Ok,
        );
        let reselect = selected;
        self.select(&reselect); // clears the selection: the next link starts clean
    }

    fn ask_delete(&mut self, id: &str) {
        self.confirm = Some(Confirm {
            title: format!("Delete \"{}\"?", self.label_of(id)),
            body: "The node goes, and so does every edge pointing at it. There is no undo."
                .into(),
            confirm_label: "Delete".into(),
            action: Command::Remove(id.to_string()),
        });
    }

    fn run_query(&mut self) {
        match serde_json::from_str::<Value>(&self.query_text) {
            Ok(query) => {
                self.query_invalid = false;
                self.command(Command::Query(query));
            }
            Err(_) => {
                self.query_invalid = true;
                self.status = (
                    "Invalid JSON — the field is not a query object.".into(),
                    Tone::Error,
                );
            }
        }
    }

    /// One relaxation step of the layout — the page's cose, in spirit: nodes
    /// repel, edges pull toward an ideal length, gravity holds the spread.
    fn layout_step(&mut self, rect: egui::Rect) {
        let ids: Vec<String> = self.nodes.iter().map(|n| n.id.clone()).collect();
        // Deterministic births: a stable angle per id, so both windows start
        // from similar shapes and reseeds do not teleport the drawing.
        for (i, id) in ids.iter().enumerate() {
            self.positions.entry(id.clone()).or_insert_with(|| {
                let angle = i as f32 / ids.len().max(1) as f32 * std::f32::consts::TAU;
                rect.center() + egui::vec2(angle.cos(), angle.sin()) * (rect.width() * 0.22)
            });
        }
        self.positions.retain(|id, _| ids.iter().any(|i| i == id));

        let ideal = 90.0_f32;
        let mut forces: HashMap<String, egui::Vec2> = HashMap::new();
        for a in &ids {
            let pa = self.positions[a];
            let mut force = (rect.center() - pa) * 0.02; // gravity
            for b in &ids {
                if a == b {
                    continue;
                }
                let d = pa - self.positions[b];
                let dist = d.length().max(12.0);
                force += d / dist * (2600.0 / (dist * dist)) * 60.0; // repulsion
            }
            forces.insert(a.clone(), force);
        }
        for node in &self.nodes {
            for target in &node.edges {
                if !self.positions.contains_key(target) {
                    continue;
                }
                let d = self.positions[target] - self.positions[&node.id];
                let stretch = (d.length() - ideal) * 0.04; // spring
                let pull = d.normalized() * stretch;
                *forces.get_mut(&node.id).unwrap() += pull;
                *forces.get_mut(target).unwrap() -= pull;
            }
        }
        for (id, force) in forces {
            if self.dragging.as_deref() == Some(&id) {
                continue; // the hand outranks the physics
            }
            let p = self.positions.get_mut(&id).unwrap();
            *p += force.clamp(egui::vec2(-6.0, -6.0), egui::vec2(6.0, 6.0));
            *p = rect.shrink(24.0).clamp(*p);
        }
    }

    fn draw_graph(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        ui.painter()
            .rect_filled(rect, egui::Rounding::ZERO, BG_PRIMARY);
        self.layout_step(rect);
        ui.ctx().request_repaint_after(Duration::from_millis(33));

        let fading = !self.matched.is_empty();
        let painter = ui.painter_at(rect);

        // Edges first — the drawing is the network. A reciprocal pair takes
        // two opposite arcs (the page's `curve-style: bezier`): straight
        // lines would overlap into one, hiding both arrows.
        let has_edge = |from: &str, to: &str| {
            self.nodes
                .iter()
                .find(|n| n.id == from)
                .is_some_and(|n| n.edges.iter().any(|e| e == to))
        };
        for node in &self.nodes.clone() {
            let Some(&from) = self.positions.get(&node.id) else { continue };
            for target in &node.edges {
                let Some(&to) = self.positions.get(target) else { continue };
                let faded =
                    fading && !(self.matched.contains(&node.id) && self.matched.contains(target));
                let color = if faded {
                    BORDER_STRONG.gamma_multiply(0.2)
                } else {
                    BORDER_STRONG
                };
                let stroke = egui::Stroke::new(1.0_f32, color);
                let dir = (to - from).normalized();
                // The arrowhead: its TIP rests on the target's rim (radius 15
                // + ring), never inside it, and the line stops at its base.
                let rim = 17.0;
                let head = 6.5;
                let arrow = |tip: egui::Pos2, dir: egui::Vec2| {
                    let base = tip - dir * head;
                    let n = egui::vec2(-dir.y, dir.x) * 3.5;
                    egui::Shape::convex_polygon(
                        vec![tip, base + n, base - n],
                        color,
                        egui::Stroke::NONE,
                    )
                };
                if has_edge(target, &node.id) {
                    // A reciprocal pair: bow to one side. The opposite edge
                    // bows to the other, because ITS `dir` (and so its
                    // normal) is reversed. Drawn as a sampled polyline so the
                    // trim at both rims follows the CURVE, not the chord.
                    let control = from.lerp(to, 0.5) + egui::vec2(-dir.y, dir.x) * 26.0;
                    let at = |t: f32| {
                        let u = 1.0 - t;
                        (from.to_vec2() * (u * u)
                            + control.to_vec2() * (2.0 * u * t)
                            + to.to_vec2() * (t * t))
                            .to_pos2()
                    };
                    let samples: Vec<egui::Pos2> = (0..=48).map(|i| at(i as f32 / 48.0)).collect();
                    // Where the curve crosses the target's rim — the tip —
                    // interpolated between the straddling samples.
                    let mut tip = to - dir * rim;
                    let mut tangent = dir;
                    for pair in samples.windows(2).rev() {
                        let (outside, inside) = (pair[0], pair[1]);
                        if outside.distance(to) >= rim {
                            let span = outside.distance(to) - inside.distance(to);
                            let f = if span.abs() > f32::EPSILON {
                                (outside.distance(to) - rim) / span
                            } else {
                                0.0
                            };
                            tip = outside.lerp(inside, f.clamp(0.0, 1.0));
                            tangent = (inside - outside).normalized();
                            break;
                        }
                    }
                    let mut line: Vec<egui::Pos2> = samples
                        .into_iter()
                        .filter(|p| p.distance(from) >= 16.0 && p.distance(to) >= rim + head)
                        .collect();
                    line.push(tip - tangent * head); // meet the arrow's base
                    painter.add(egui::Shape::line(line, stroke));
                    painter.add(arrow(tip, tangent));
                } else {
                    let tip = to - dir * rim;
                    painter.line_segment([from + dir * 15.0, tip - dir * head], stroke);
                    painter.add(arrow(tip, dir));
                }
            }
        }

        let pointer = response.interact_pointer_pos();
        let mut gesture: Option<(Gesture, String)> = None;
        for node in &self.nodes.clone() {
            let Some(&pos) = self.positions.get(&node.id) else { continue };
            let is_selected = self.selected.as_deref() == Some(node.id.as_str());
            let is_matched = self.matched.contains(&node.id);
            let faded = fading && !is_matched;
            let alpha = if faded { 0.35 } else { 1.0 };

            let fill = if is_matched { ACCENT } else { BG_SECONDARY };
            let (ring, ring_w) = if is_selected {
                (OK, 3.0_f32)
            } else {
                (ACCENT, 1.5_f32)
            };
            painter.circle(
                pos,
                15.0,
                fill.gamma_multiply(alpha),
                egui::Stroke::new(ring_w, ring.gamma_multiply(alpha)),
            );
            let label_color = if is_selected || is_matched {
                TEXT_PRIMARY
            } else {
                TEXT_SECONDARY
            };
            painter.text(
                pos + egui::vec2(0.0, 24.0),
                egui::Align2::CENTER_TOP,
                &node.name,
                egui::FontId::proportional(11.0),
                label_color.gamma_multiply(alpha),
            );

            // The same gestures as the canvas of the page.
            if let Some(p) = pointer {
                if p.distance(pos) <= 17.0 {
                    if response.double_clicked() {
                        gesture = Some((Gesture::Delete, node.id.clone()));
                    } else if response.clicked() {
                        let shift = ui.input(|i| i.modifiers.shift);
                        gesture = Some((
                            if shift { Gesture::LinkTo } else { Gesture::Select },
                            node.id.clone(),
                        ));
                    } else if response.drag_started() {
                        self.dragging = Some(node.id.clone());
                    }
                }
            }
        }
        if let Some(id) = self.dragging.clone() {
            if response.dragged() {
                if let (Some(p), Some(pos)) = (pointer, self.positions.get_mut(&id)) {
                    *pos = p;
                }
            } else {
                self.dragging = None;
            }
        }
        match gesture {
            Some((Gesture::Select, id)) => self.select(&id),
            Some((Gesture::LinkTo, id)) => self.link_to(&id),
            Some((Gesture::Delete, id)) => self.ask_delete(&id),
            None => {}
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
            match self.updates.try_recv() {
                Ok(Update::Snapshot {
                    nodes,
                    peers,
                    engine,
                }) => {
                    self.nodes = nodes;
                    self.peers = peers;
                    self.engine = engine;
                }
                Ok(Update::QueryResult {
                    matched,
                    elapsed_ms,
                }) => {
                    let n = matched.len();
                    self.status = if n > 0 {
                        (
                            format!(
                                "{n} {} · {elapsed_ms:.2} ms",
                                if n == 1 { "node matches" } else { "nodes match" }
                            ),
                            Tone::Ok,
                        )
                    } else {
                        (format!("Nothing matches · {elapsed_ms:.2} ms"), Tone::Plain)
                    };
                    self.matched = matched;
                }
                Ok(Update::Status(text, tone)) => self.status = (text, tone),
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }

        // ── Topbar: the brand, and the current selection at the end ──
        egui::TopBottomPanel::top("topbar")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("Graph").color(TEXT_PRIMARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if let Some(selected) = &self.selected {
                            ui.label(
                                egui::RichText::new(self.label_of(selected)).color(TEXT_SECONDARY),
                            );
                        }
                    });
                });
            });

        // ── The panel: new node, the node list, reset ──
        egui::SidePanel::left("panel")
            .exact_width(280.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::same(SPACE_4)),
            )
            .resizable(false)
            .show(ctx, |ui| {
                design::eyebrow(ui, "New node");
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("node-type")
                        .selected_text(&self.draft_type)
                        .width(76.0)
                        .show_ui(ui, |ui| {
                            for t in ["User", "Post", "Tag"] {
                                ui.selectable_value(&mut self.draft_type, t.into(), t);
                            }
                        });
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut self.draft_name)
                            .hint_text(
                                egui::RichText::new("Name, then Enter").color(TEXT_TERTIARY),
                            )
                            .desired_width(f32::INFINITY),
                    );
                    if field.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        && !self.draft_name.trim().is_empty()
                    {
                        self.command(Command::Add {
                            ntype: self.draft_type.clone(),
                            name: self.draft_name.trim().to_string(),
                        });
                        self.draft_name.clear();
                        field.request_focus();
                    }
                });

                ui.add_space(SPACE_3);
                design::eyebrow(ui, &format!("Nodes ({})", self.nodes.len()));
                ui.label(
                    egui::RichText::new(
                        "Click to select · Shift+click a second node to link them — or unlink, \
                         if already linked · double-click to delete. The same gestures work on \
                         the canvas.",
                    )
                    .small()
                    .color(TEXT_TERTIARY),
                );
                ui.add_space(SPACE_2);

                // The list is the catalogue: same gestures as the canvas.
                let foot = 52.0;
                let list_height = ui.available_height() - foot;
                egui::ScrollArea::vertical()
                    .id_salt("node-list")
                    .max_height(list_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut gesture: Option<(Gesture, String)> = None;
                        for node in &self.nodes.clone() {
                            let is_selected = self.selected.as_deref() == Some(node.id.as_str());
                            let is_matched = self.matched.contains(&node.id);
                            let fill = if is_selected { BG_TERTIARY } else { BG_SECONDARY };
                            let stroke = if is_selected {
                                egui::Stroke::new(1.0_f32, OK)
                            } else if is_matched {
                                egui::Stroke::new(1.0_f32, ACCENT)
                            } else {
                                egui::Stroke::new(1.0_f32, BORDER_SUBTLE)
                            };
                            let row = egui::Frame::none()
                                .fill(fill)
                                .stroke(stroke)
                                .rounding(egui::Rounding::same(RADIUS_SM))
                                .inner_margin(egui::Margin::symmetric(10.0, 7.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(&node.name).color(TEXT_PRIMARY),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(&node.ntype)
                                                        .small()
                                                        .color(TEXT_TERTIARY),
                                                );
                                            },
                                        );
                                    });
                                });
                            let response = row.response.interact(egui::Sense::click());
                            if response.double_clicked() {
                                gesture = Some((Gesture::Delete, node.id.clone()));
                            } else if response.clicked() {
                                let shift = ui.input(|i| i.modifiers.shift);
                                gesture = Some((
                                    if shift { Gesture::LinkTo } else { Gesture::Select },
                                    node.id.clone(),
                                ));
                            }
                        }
                        match gesture {
                            Some((Gesture::Select, id)) => self.select(&id),
                            Some((Gesture::LinkTo, id)) => self.link_to(&id),
                            Some((Gesture::Delete, id)) => self.ask_delete(&id),
                            None => {}
                        }
                    });

                ui.add_space(SPACE_2);
                design::rule(ui);
                ui.add_space(SPACE_2);
                if design::danger_button(ui, "Reset & re-seed graph").clicked() {
                    self.confirm = Some(Confirm {
                        title: "Rebuild the graph?".into(),
                        body: "Every node you added is deleted and the sample graph is written \
                               again."
                            .into(),
                        confirm_label: "Reset".into(),
                        action: Command::Reset,
                    });
                }
            });

        // ── The workbench: query on top, the drawing, the statusbar ──
        egui::TopBottomPanel::bottom("statusbar")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, 7.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let color = match self.status.1 {
                        Tone::Ok => OK,
                        Tone::Error => DANGER,
                        Tone::Plain => TEXT_SECONDARY,
                    };
                    ui.label(egui::RichText::new(&self.status.0).small().color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let edges: usize = self.nodes.iter().map(|n| n.edges.len()).sum();
                        let n = self.nodes.len();
                        ui.label(
                            egui::RichText::new(format!(
                                "{n} {} · {edges} {}",
                                if n == 1 { "node" } else { "nodes" },
                                if edges == 1 { "link" } else { "links" }
                            ))
                            .small()
                            .color(TEXT_TERTIARY),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {} peer(s)",
                                self.engine, self.peers
                            ))
                            .small()
                            .color(TEXT_TERTIARY),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_PRIMARY))
            .show(ctx, |ui| {
                // The query bar — Enter runs; Shift+Enter is a newline.
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::same(SPACE_2))
                    .show(ui, |ui| {
                        let editor = ui.add(
                            egui::TextEdit::multiline(&mut self.query_text)
                                .hint_text(egui::RichText::new(
                                    "A query object, then Enter — the matches light up on the \
                                     canvas",
                                ).color(TEXT_TERTIARY))
                                .font(egui::TextStyle::Monospace)
                                .text_color(if self.query_invalid {
                                    DANGER
                                } else {
                                    TEXT_PRIMARY
                                })
                                .desired_rows(4)
                                .desired_width(f32::INFINITY),
                        );
                        if editor.has_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift)
                        {
                            // The TextEdit already inserted the newline; strip
                            // it so Enter RUNS instead of growing the field.
                            if let Some(stripped) = self.query_text.strip_suffix('\n') {
                                self.query_text = stripped.to_string();
                            }
                            self.run_query();
                        }
                    });
                self.draw_graph(ui);
            });

        // ── Confirmation before anything irreversible ──
        if let Some(confirm) = &self.confirm {
            let title = confirm.title.clone();
            let body = confirm.body.clone();
            let label = confirm.confirm_label.clone();
            let mut decided: Option<bool> = None;
            egui::Window::new(egui::RichText::new(title).color(TEXT_PRIMARY))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new(body).color(TEXT_SECONDARY));
                    ui.add_space(SPACE_2);
                    ui.horizontal(|ui| {
                        if design::danger_button(ui, &label).clicked() {
                            decided = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            decided = Some(false);
                        }
                    });
                });
            match decided {
                Some(true) => {
                    if let Some(confirm) = self.confirm.take() {
                        if let Command::Remove(id) = &confirm.action {
                            if self.selected.as_deref() == Some(id.as_str()) {
                                self.selected = None;
                            }
                            self.status = ("Node deleted.".into(), Tone::Plain);
                        }
                        self.command(confirm.action);
                    }
                }
                Some(false) => self.confirm = None,
                None => {}
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([860.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "GenosDB — The graph, drawn and queried",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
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

//! GenosDB Block Editor — the native peer of `examples/block-editor.html`.
//!
//! The technique is the page's, unchanged: a document is a SET of paragraph
//! nodes `{ text, order }`, not one big node.
//!
//! 1. Block-level LWW: editing a paragraph rewrites only ITS node, so two
//!    people on different paragraphs never overwrite each other — there is
//!    no shared node to fight over. Only two carets inside the SAME
//!    paragraph still race (last write wins).
//! 2. Fractional order keys: a paragraph inserted between 1 and 2 gets
//!    ~1.5, at a random point in the gap, so concurrent inserts into the
//!    same gap mint different keys — both survive and every peer sorts them
//!    identically (order, then id).
//! 3. Structure is graph ops: splitting rewrites this node and inserts one;
//!    merging rewrites the previous and removes this one.
//! 4. Awareness is ephemeral: caret, selection and live keystrokes ride an
//!    ordinary room channel and are never persisted. The debounced put
//!    remains the truth that repairs and survives offline.
//!
//!   UI thread (egui)  ──commands──▶  worker thread (owns the Db handle)
//!        ▲                                   │
//!        └──────────── events ───────────────┘  engine callbacks feed the
//!                                               same queue, so a keystroke
//!                                               and a remote change arrive
//!                                               by the same door.
//!
//! Built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run --release -- --relay ws://127.0.0.1:8080

mod ffi;

use eframe::egui::{self, Color32, FontId, Key, Modifiers, Rect, Stroke, Vec2};
use ffi::Db;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

/// The page's room (`gdb('blockEditor', …)`) and its awareness channel.
const ROOM: &str = "blockEditor";
const PRESENCE: &str = "presence";
/// One debounced save per paragraph, so typing costs one put per pause.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(250);
/// The page's remote-edit flash.
const FLASH: Duration = Duration::from_millis(900);

// The page's CSS tokens, exactly — an editor is a product surface, so the
// palette is fixed and dark rather than following a system theme.
const BG: Color32 = Color32::from_rgb(0x0d, 0x0f, 0x12);
const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xed);
const TEXT_2: Color32 = Color32::from_rgb(0x9a, 0xa3, 0xad);
const TEXT_3: Color32 = Color32::from_rgb(0x5c, 0x65, 0x70);
const ACCENT: Color32 = Color32::from_rgb(0x4c, 0x8d, 0xff);
const WARN: Color32 = Color32::from_rgb(0xf5, 0xa6, 0x23);
const DOC_WIDTH: f32 = 680.0;
const BODY: f32 = 16.0;

/// A paragraph: one node, one editable field.
struct Block {
    id: String,
    text: String,
    order: f64,
    /// Pending debounced save, and when a remote edit last landed here.
    dirty_since: Option<Instant>,
    flashed_at: Option<Instant>,
}

/// Where a remote peer's caret sits, in THEIR view of a paragraph.
#[derive(Clone)]
struct Mark {
    block: Option<String>,
    start: usize,
    end: usize,
}

enum Command {
    /// Rewrite an existing paragraph.
    Put { id: String, text: String, order: f64 },
    /// Insert a new one; the minted id comes back so the caret can follow.
    Insert { text: String, order: f64, focus_pos: Option<usize> },
    Remove(String),
    /// Awareness — never persisted.
    Announce(serde_json::Value),
    /// The same, addressed to ONE peer: the newcomer.
    AnnounceTo(String, serde_json::Value),
    /// On blur: rejoin the graph's truth for this paragraph.
    Reconcile(String),
}

enum Event {
    /// A node the query watch emitted — local write or remote, same path.
    Changed(serde_json::Value),
    /// An awareness message from a peer.
    Message { from: String, msg: serde_json::Value },
    /// Presence moved.
    Peers(i32),
    /// A peer's app channel opened (the browser's `peer:join`): it needs
    /// to learn where this caret sits.
    Joined(String),
    Left(String),
    /// `Insert` completed — the id the engine minted.
    Minted { id: String, focus_pos: Option<usize> },
    /// `Reconcile` completed.
    Truth { id: String, text: String },
    Ready { peer_id: String, version: String },
    Failed(String),
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([880.0, 720.0])
            .with_min_inner_size([420.0, 320.0])
            .with_title("GenosDB Block Editor"),
        ..Default::default()
    };
    eframe::run_native(
        "genosdb-block-editor",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

/// The peer: owns the handle, executes commands, forwards engine events.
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
    emit(Event::Ready { peer_id: db.peer_id(), version: Db::version() });

    // The reactive half — `db.map({field:'order', order:'asc'}, cb)`, the
    // same query the page runs. The list is a MIRROR of these events; the
    // graph is never re-read for rendering.
    {
        let events = events.clone();
        let repaint = repaint.clone();
        if let Err(e) = db.map_watch(Some(r#"{"field":"order","order":"asc"}"#), move |change| {
            let _ = events.send(Event::Changed(change));
            repaint.request_repaint();
        }) {
            eprintln!("map watch: {e}");
        }
    }

    // Awareness rides an ordinary channel; nothing here touches the graph.
    if let Err(e) = db.channel_open(PRESENCE) {
        eprintln!("channel: {e}");
    }
    {
        let events = events.clone();
        let repaint = repaint.clone();
        if let Err(e) = db.on_event(move |json| {
            let Ok(event) = serde_json::from_str::<serde_json::Value>(&json) else {
                return;
            };
            match event["type"].as_str() {
                Some("channelMessage") if event["channel"] == PRESENCE => {
                    let from = event["peerId"].as_str().unwrap_or_default().to_string();
                    let _ = events.send(Event::Message { from, msg: event["data"].clone() });
                }
                Some("channelOpen") if event["room"] == "app" => {
                    let id = event["peerId"].as_str().unwrap_or_default().to_string();
                    let _ = events.send(Event::Joined(id));
                }
                Some("peerLeft") => {
                    let id = event["peerId"].as_str().unwrap_or_default().to_string();
                    let _ = events.send(Event::Left(id));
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
        // Blocking receive with a slow tick: the tick only refreshes the
        // peer count, which no callback reports as a number.
        let command = match commands.recv_timeout(Duration::from_millis(500)) {
            Ok(command) => Some(command),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        if let Some(command) = command {
            match command {
                Command::Put { id, text, order } => {
                    let value = serde_json::json!({ "text": text, "order": order });
                    if let Err(e) = db.put(&value, Some(&id)) {
                        eprintln!("put failed: {e}");
                    }
                }
                Command::Insert { text, order, focus_pos } => {
                    let value = serde_json::json!({ "text": text, "order": order });
                    match db.put(&value, None) {
                        Ok(id) => emit(Event::Minted { id, focus_pos }),
                        Err(e) => eprintln!("insert failed: {e}"),
                    }
                }
                Command::Remove(id) => {
                    if let Err(e) = db.remove(&id) {
                        eprintln!("remove failed: {e}");
                    }
                }
                Command::Announce(msg) => {
                    let _ = db.channel_send(PRESENCE, &msg);
                }
                Command::AnnounceTo(peer, msg) => {
                    let _ = db.channel_send_to(PRESENCE, &peer, &msg);
                }
                Command::Reconcile(id) => {
                    if let Some(value) = db.get(&id) {
                        let text = value["text"].as_str().unwrap_or_default().to_string();
                        emit(Event::Truth { id, text });
                    }
                }
            }
        }
        let peers = db.connected_peers().max(0);
        if peers != last_peers {
            last_peers = peers;
            emit(Event::Peers(peers));
        }
    }
}

// ── Ordering ───────────────────────────────────────────────────────────
/// A fresh key strictly between two paragraphs, at a random point in the
/// gap so concurrent inserts into the same gap almost never tie.
fn key_between(rng: &mut u64, prev: Option<f64>, next: Option<f64>) -> f64 {
    let lo = prev.unwrap_or(0.0);
    let hi = next.unwrap_or(lo + 1.0);
    lo + (hi - lo) * (0.25 + 0.5 * next_unit(rng))
}

/// xorshift64* — a gap key only needs to differ from the other peer's.
fn next_unit(state: &mut u64) -> f64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

/// Same peer, same colour in every window — the page's own hash.
fn hue_of(id: &str) -> f32 {
    id.chars().fold(7u32, |h, c| (h.wrapping_mul(31).wrapping_add(c as u32)) % 360) as f32
}

/// `hsl(h 75% 70%)`, the page's caret colour.
fn peer_color(id: &str, alpha: u8) -> Color32 {
    let (h, s, l) = (hue_of(id) / 360.0, 0.75f32, 0.70f32);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h * 6.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h * 6.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f32| (((v + m) * 255.0).round().clamp(0.0, 255.0)) as u8;
    Color32::from_rgba_unmultiplied(byte(r), byte(g), byte(b), alpha)
}

struct App {
    commands: Sender<Command>,
    events: Receiver<Event>,
    blocks: Vec<Block>,
    /// Remote carets, by peer id.
    marks: HashMap<String, Mark>,
    peers: i32,
    status: String,
    me: String,
    rng: u64,
    /// The paragraph that owns the caret, and the caret itself.
    focused: Option<String>,
    caret: (usize, usize),
    /// A block created locally that the caret should follow once it exists.
    pending_focus: Option<(String, usize)>,
    /// What was last announced, so an unchanged caret is not re-sent.
    last_sent: Option<serde_json::Value>,
    /// A keystroke this frame — the announce carries the text, not just the
    /// caret.
    live_dirty: bool,
    /// Whole-document selection (Ctrl/Cmd+A twice).
    all_selected: bool,
    /// Repeats of the "left" announce, so a lost message cannot strand a
    /// ghost caret.
    left_bursts: u8,
    last_burst: Instant,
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
            blocks: Vec::new(),
            marks: HashMap::new(),
            peers: 0,
            status: "joining…".into(),
            me: String::new(),
            rng: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64 | 1)
                .unwrap_or(0x2545F4914F6CDD1D),
            focused: None,
            caret: (0, 0),
            pending_focus: None,
            last_sent: None,
            live_dirty: false,
            all_selected: false,
            left_bursts: 0,
            last_burst: Instant::now(),
        }
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        self.blocks.iter().position(|b| b.id == id)
    }

    /// Deterministic placement: order ascending, node id breaks exact ties.
    fn sort_blocks(&mut self) {
        self.blocks.sort_by(|a, b| {
            a.order
                .partial_cmp(&b.order)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// One debounced save per paragraph, so typing costs one put per pause.
    fn schedule_save(&mut self, index: usize) {
        self.blocks[index].dirty_since = Some(Instant::now());
    }

    fn flush_save(&mut self, index: usize) {
        if self.blocks[index].dirty_since.take().is_some() {
            let b = &self.blocks[index];
            self.send(Command::Put { id: b.id.clone(), text: b.text.clone(), order: b.order });
        }
    }
}

impl App {
    fn drain_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Changed(change) => self.apply_change(&change),
                Event::Message { from, msg } => self.apply_message(&from, &msg),
                Event::Peers(n) => self.peers = n,
                Event::Joined(peer) => {
                    // Late joiners still learn where this caret sits —
                    // addressed to the joiner alone, exactly as the page does.
                    if let Some(last) = self.last_sent.clone() {
                        if !last["block"].is_null() {
                            self.send(Command::AnnounceTo(peer, last));
                        }
                    }
                }
                Event::Left(peer) => {
                    self.marks.remove(&peer);
                }
                Event::Minted { id, focus_pos } => {
                    if let Some(pos) = focus_pos {
                        self.pending_focus = Some((id, pos));
                    }
                }
                Event::Truth { id, text } => {
                    // On blur we rejoin the graph's truth — which already
                    // holds the LWW outcome of any concurrent edit.
                    if let Some(i) = self.index_of(&id) {
                        if self.focused.as_deref() != Some(id.as_str())
                            && self.blocks[i].dirty_since.is_none()
                            && self.blocks[i].text != text
                        {
                            self.blocks[i].text = text;
                        }
                    }
                }
                Event::Ready { peer_id, version } => {
                    self.me = peer_id;
                    self.status = format!("libgenosdb {version}");
                }
                Event::Failed(e) => self.status = e,
            }
        }
    }

    fn apply_change(&mut self, change: &serde_json::Value) {
        let id = change["id"].as_str().unwrap_or_default().to_string();
        if id.is_empty() {
            return;
        }
        if change["action"].as_str() == Some("removed") {
            self.blocks.retain(|b| b.id != id);
            return;
        }
        let text = change["value"]["text"].as_str().unwrap_or_default().to_string();
        let order = change["value"]["order"].as_f64().unwrap_or(0.0);
        match self.index_of(&id) {
            Some(i) => {
                let editing = self.focused.as_deref() == Some(id.as_str());
                self.blocks[i].order = order;
                // Never fight the local cursor: a focused paragraph keeps
                // what you see and syncs to the graph's truth on blur. A
                // pending save is mine and outranks the echo of an older one.
                if !editing && self.blocks[i].dirty_since.is_none() && self.blocks[i].text != text {
                    self.blocks[i].text = text;
                    self.blocks[i].flashed_at = Some(Instant::now());
                }
            }
            None => self.blocks.push(Block {
                id,
                text,
                order,
                dirty_since: None,
                flashed_at: None,
            }),
        }
        self.sort_blocks();
    }

    fn apply_message(&mut self, from: &str, msg: &serde_json::Value) {
        // 'text' carries the paragraph being typed, keystroke by keystroke:
        // the room sees each character the moment it lands, while the
        // debounced put remains the truth that persists and repairs.
        if msg["kind"].as_str() == Some("text") {
            if let Some(block) = msg["block"].as_str() {
                let editing = self.focused.as_deref() == Some(block);
                if let (false, Some(i), Some(text)) =
                    (editing, self.index_of(block), msg["text"].as_str())
                {
                    if self.blocks[i].text != text {
                        self.blocks[i].text = text.to_string();
                    }
                }
            }
        }
        let mark = Mark {
            block: msg["block"].as_str().map(str::to_string),
            start: msg["start"].as_u64().unwrap_or(0) as usize,
            end: msg["end"].as_u64().unwrap_or(0) as usize,
        };
        match mark.block {
            Some(_) => {
                self.marks.insert(from.to_string(), mark);
            }
            None => {
                self.marks.remove(from);
            }
        }
    }

    /// Coalesced to one send per frame and deduplicated — egui's frame loop
    /// is the page's requestAnimationFrame. A frame with a keystroke sends
    /// 'text' (which carries the caret too); a frame that only moved the
    /// caret sends 'caret'.
    fn announce(&mut self) {
        let msg = match self.focused.clone().and_then(|id| self.index_of(&id).map(|i| (id, i))) {
            Some((id, i)) => {
                let (start, end) = self.caret;
                if self.live_dirty {
                    serde_json::json!({ "kind": "text", "block": id, "start": start,
                                        "end": end, "text": self.blocks[i].text })
                } else {
                    serde_json::json!({ "kind": "caret", "block": id, "start": start, "end": end })
                }
            }
            None => serde_json::json!({ "kind": "caret", "block": serde_json::Value::Null }),
        };
        self.live_dirty = false;
        if msg["kind"] == "caret" {
            if let Some(last) = &self.last_sent {
                if last["block"] == msg["block"]
                    && last["start"] == msg["start"]
                    && last["end"] == msg["end"]
                {
                    return;
                }
            }
        }
        self.last_sent = Some(msg.clone());
        self.send(Command::Announce(msg));
    }

    // ── Structure: every edit is one or two graph ops ──────────────────
    fn insert_after(&mut self, index: Option<usize>) {
        let prev = index.map(|i| self.blocks[i].order);
        let next = index.map_or(self.blocks.first().map(|b| b.order), |i| {
            self.blocks.get(i + 1).map(|b| b.order)
        });
        let order = key_between(&mut self.rng, prev, next);
        self.send(Command::Insert { text: String::new(), order, focus_pos: Some(0) });
    }

    /// Enter: the text left of the caret keeps this node; the text right of
    /// it becomes a NEW node in the gap below. Two ops on two nodes — a
    /// concurrent edit elsewhere in the document is never touched.
    fn split_block(&mut self, index: usize) {
        let (start, end) = self.caret;
        let text = self.blocks[index].text.clone();
        let before: String = text.chars().take(start).collect();
        let after: String = text.chars().skip(end.max(start)).collect();
        let order = self.blocks[index].order;
        let next = self.blocks.get(index + 1).map(|b| b.order);
        let new_order = key_between(&mut self.rng, Some(order), next);

        self.blocks[index].dirty_since = None;
        // Splitting at the very end changes nothing here — write only what
        // actually changed.
        if before != text {
            self.blocks[index].text = before.clone();
            let id = self.blocks[index].id.clone();
            self.send(Command::Put { id, text: before, order });
        }
        self.send(Command::Insert { text: after, order: new_order, focus_pos: Some(0) });
    }

    /// Backspace at the start: this paragraph's text joins the previous
    /// node, and this node is removed.
    fn merge_block(&mut self, index: usize) {
        if index == 0 {
            return;
        }
        let text = self.blocks[index].text.clone();
        let id = self.blocks[index].id.clone();
        let prev = index - 1;
        let join_at = self.blocks[prev].text.chars().count();
        self.blocks[prev].text.push_str(&text);
        self.blocks[prev].dirty_since = None;
        let (prev_id, prev_text, prev_order) = (
            self.blocks[prev].id.clone(),
            self.blocks[prev].text.clone(),
            self.blocks[prev].order,
        );
        self.blocks.remove(index);
        self.pending_focus = Some((prev_id.clone(), join_at));
        self.send(Command::Put { id: prev_id, text: prev_text, order: prev_order });
        self.send(Command::Remove(id));
    }

    /// Pasting multi-line text does what the model preaches: every line
    /// becomes its own node. The first line joins the text left of the
    /// caret, the last joins the text right of it.
    fn paste_lines(&mut self, index: usize, pasted: &str) {
        // Runs of blank lines collapse, like the page's /\n+/ split.
        let lines: Vec<String> = pasted
            .replace('\r', "")
            .split('\n')
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();
        if lines.is_empty() {
            return;
        }
        let (start, end) = self.caret;
        let text = self.blocks[index].text.clone();
        let head: String = text.chars().take(start).collect();
        let tail: String = text.chars().skip(end.max(start)).collect();

        self.blocks[index].dirty_since = None;
        let first = format!("{head}{}", lines[0]);
        self.blocks[index].text = first.clone();
        let order = self.blocks[index].order;
        let id = self.blocks[index].id.clone();
        self.send(Command::Put { id, text: first, order });

        let next_order = self.blocks.get(index + 1).map(|b| b.order);
        let mut prev = order;
        for (n, line) in lines.iter().enumerate().skip(1) {
            let is_last = n == lines.len() - 1;
            let order = key_between(&mut self.rng, Some(prev), next_order);
            let text = if is_last { format!("{line}{tail}") } else { line.to_string() };
            let focus_pos = is_last.then(|| line.chars().count());
            self.send(Command::Insert { text, order, focus_pos });
            prev = order;
        }
    }

    fn remove_all(&mut self) {
        self.all_selected = false;
        for b in std::mem::take(&mut self.blocks) {
            self.send(Command::Remove(b.id));
        }
    }
}

/// The page's palette and type scale — egui's defaults are tuned for dense
/// tooling, not for a document read at arm's length.
fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals.dark_mode = true;
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = BG;
    style.visuals.extreme_bg_color = BG;
    style.visuals.override_text_color = Some(TEXT);
    style.visuals.selection.bg_fill = ACCENT.linear_multiply(0.35);
    style.visuals.text_cursor.stroke = Stroke::new(2.0_f32, ACCENT);
    use egui::FontFamily::Proportional;
    use egui::TextStyle::*;
    style.text_styles = [
        (Heading, FontId::new(17.0, Proportional)),
        (Body, FontId::new(BODY, Proportional)),
        (Monospace, FontId::new(12.0, egui::FontFamily::Monospace)),
        (Button, FontId::new(14.0, Proportional)),
        (Small, FontId::new(13.0, Proportional)),
    ]
    .into();
    ctx.set_style(style);
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();

        // Which paragraph owns the caret, decided before anything is drawn:
        // the key handlers below need it, and so does the map's "never fight
        // the local cursor" rule.
        let focused_id = ctx.memory(|m| m.focused()).and_then(|id| {
            self.blocks
                .iter()
                .find(|b| egui::Id::new(("block", &b.id)) == id)
                .map(|b| b.id.clone())
        });
        let focus_changed = focused_id != self.focused;
        if focus_changed {
            // Leaving a paragraph flushes its pending save first — your own
            // keystrokes never revert — and then rejoins the graph's truth.
            if let Some(old) = self.focused.clone() {
                if let Some(i) = self.index_of(&old) {
                    if self.blocks[i].dirty_since.is_some() {
                        self.flush_save(i);
                    } else {
                        self.send(Command::Reconcile(old));
                    }
                }
            }
            self.focused = focused_id.clone();
        }

        self.handle_keys(ctx);
        self.paint(ctx);

        // The sender-side "left" burst: after the caret leaves the document
        // the announce is repeated twice at 2 s — a lost message cannot
        // strand a ghost caret — and then the line goes silent.
        if self.focused.is_some() {
            self.left_bursts = 0;
        } else if self.left_bursts < 2 && self.last_burst.elapsed() >= Duration::from_secs(2) {
            self.left_bursts += 1;
            self.last_burst = Instant::now();
            if self.last_sent.is_some() {
                self.send(Command::Announce(
                    serde_json::json!({ "kind": "caret", "block": serde_json::Value::Null }),
                ));
            }
        }

        // Debounced saves and the flash both need a wake-up without input.
        let due: Vec<usize> = self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.dirty_since.is_some_and(|t| t.elapsed() >= SAVE_DEBOUNCE))
            .map(|(i, _)| i)
            .collect();
        for i in due {
            self.flush_save(i);
        }
        if self.blocks.iter().any(|b| b.dirty_since.is_some()) {
            ctx.request_repaint_after(SAVE_DEBOUNCE);
        }
        if self.blocks.iter().any(|b| b.flashed_at.is_some()) {
            ctx.request_repaint();
        }
        if self.focused.is_none() && self.left_bursts < 2 {
            ctx.request_repaint_after(Duration::from_secs(2));
        }
    }
}

impl App {
    /// Keys the editor owns, taken from the input BEFORE any TextEdit sees
    /// them — egui's multiline field would otherwise insert a newline of its
    /// own, and Backspace would delete a character instead of merging.
    fn handle_keys(&mut self, ctx: &egui::Context) {
        if self.all_selected {
            let (del, esc, typed) = ctx.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::Backspace)
                        || i.consume_key(Modifiers::NONE, Key::Delete),
                    i.consume_key(Modifiers::NONE, Key::Escape),
                    i.events.iter().any(|e| matches!(e, egui::Event::Text(_))),
                )
            });
            if del {
                self.remove_all();
            } else if esc || typed {
                self.all_selected = false;
            }
            return;
        }

        let Some(id) = self.focused.clone() else { return };
        let Some(index) = self.index_of(&id) else { return };
        let (start, end) = self.caret;
        let len = self.blocks[index].text.chars().count();

        // Second Ctrl/Cmd+A on an already fully selected paragraph promotes
        // to block selection — the Notion convention. Blocks are independent
        // nodes, so "select all" is a UI state over the set.
        let select_all = ctx.input_mut(|i| {
            i.consume_key(Modifiers::COMMAND, Key::A) && start == 0 && end == len && len > 0
        });
        if select_all {
            self.all_selected = true;
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(("block", &id))));
            return;
        }

        let paste = ctx.input_mut(|i| {
            let found = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(text) if text.contains('\n') => Some(text.clone()),
                _ => None,
            });
            if found.is_some() {
                i.events.retain(|e| !matches!(e, egui::Event::Paste(t) if t.contains('\n')));
            }
            found
        });
        if let Some(pasted) = paste {
            self.paste_lines(index, &pasted);
            return;
        }

        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            self.split_block(index);
            return;
        }
        if start == 0 && end == 0 && index > 0 {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
                self.merge_block(index);
                return;
            }
        }
        // Arrows cross paragraphs only from the edge — inside a wrapped one
        // the native caret walks the visual lines first.
        let up = start == 0 && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
        let down = end == len && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
        if up && index > 0 {
            let target = self.blocks[index - 1].id.clone();
            let pos = self.blocks[index - 1].text.chars().count();
            self.pending_focus = Some((target, pos));
        } else if down && index + 1 < self.blocks.len() {
            self.pending_focus = Some((self.blocks[index + 1].id.clone(), 0));
        }
    }
}

impl App {
    fn paint(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    // The document IS the page: one centred column, nothing
                    // framing the paragraphs.
                    let pad = ((ui.available_width() - DOC_WIDTH) / 2.0).max(24.0);
                    egui::Frame::none()
                        .inner_margin(egui::Margin {
                            left: pad,
                            right: pad,
                            top: 48.0,
                            bottom: 240.0,
                        })
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            self.header(ui);
                            self.document(ui);
                        });
                });
            });

        // Ambient connection state: bottom right, far from the content,
        // like every other GenosDB app.
        egui::Area::new(egui::Id::new("presence"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-24.0, -24.0))
            .show(ctx, |ui| {
                let peers = self.peers;
                ui.label(
                    egui::RichText::new(format!(
                        "{peers} peer{}",
                        if peers == 1 { "" } else { "s" }
                    ))
                    .monospace()
                    .size(12.0)
                    .color(TEXT_3),
                );
            });
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("Block Editor").size(17.0).strong().color(TEXT));
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(
                "A continuous document over plain GenosDB — one node per paragraph, no CRDT \
                 library. Enter splits a paragraph, Backspace at its start merges it back, and \
                 edits on different paragraphs never collide. Open the web page beside it: the \
                 named caret is the other peer, and their typing arrives character by character \
                 over an ephemeral channel while the graph keeps the truth. Press Ctrl/Cmd+A \
                 twice to select the whole document.",
            )
            .size(13.0)
            .color(TEXT_2),
        );
        ui.add_space(32.0);
    }

    fn document(&mut self, ui: &mut egui::Ui) {
        if self.blocks.is_empty() {
            // The empty document is a ghost paragraph, not a button.
            let ghost = ui.add(
                egui::Label::new(
                    egui::RichText::new("Click here to start writing…").size(BODY).color(TEXT_3),
                )
                .sense(egui::Sense::click()),
            );
            if ghost.clicked() {
                self.insert_after(None);
            }
            return;
        }

        let mut typed_in: Option<usize> = None;
        let mut caret_now: Option<(usize, usize)> = None;

        for index in 0..self.blocks.len() {
            let id = self.blocks[index].id.clone();
            let widget_id = egui::Id::new(("block", &id));
            let before = self.blocks[index].text.clone();

            // A remote edit landed here — the visible proof that only THIS
            // node travelled while the one you type in was never touched.
            if let Some(at) = self.blocks[index].flashed_at {
                let age = at.elapsed();
                if age >= FLASH {
                    self.blocks[index].flashed_at = None;
                } else {
                    let fade = 1.0 - age.as_secs_f32() / FLASH.as_secs_f32();
                    let rect = ui.available_rect_before_wrap();
                    let row = Rect::from_min_size(
                        rect.min,
                        Vec2::new(rect.width(), BODY * 1.6 + 6.0),
                    );
                    ui.painter().rect_filled(
                        row.expand2(Vec2::new(4.0, 0.0)),
                        3.0,
                        WARN.linear_multiply(0.20 * fade),
                    );
                }
            }
            if self.all_selected {
                let rect = ui.available_rect_before_wrap();
                let row =
                    Rect::from_min_size(rect.min, Vec2::new(rect.width(), BODY * 1.6 + 6.0));
                ui.painter().rect_filled(
                    row.expand2(Vec2::new(4.0, 0.0)),
                    3.0,
                    ACCENT.linear_multiply(0.22),
                );
            }

            let out = egui::TextEdit::multiline(&mut self.blocks[index].text)
                .id(widget_id)
                .frame(false)
                .desired_width(f32::INFINITY)
                .desired_rows(1)
                .font(FontId::new(BODY, egui::FontFamily::Proportional))
                .text_color(TEXT)
                .hint_text(egui::RichText::new("…").color(TEXT_3))
                .show(ui);

            if self.blocks[index].text != before {
                typed_in = Some(index);
            }
            if out.response.has_focus() {
                if let Some(range) = out.cursor_range {
                    let (a, b) = (range.primary.ccursor.index, range.secondary.ccursor.index);
                    caret_now = Some((a.min(b), a.max(b)));
                }
            }

            // The caret follows a paragraph this peer just created or merged
            // into — the node may appear before OR after the put resolves,
            // so the hand-over waits here until the block exists.
            if self.pending_focus.as_ref().is_some_and(|(want, _)| *want == id) {
                let (_, pos) = self.pending_focus.take().unwrap();
                out.response.request_focus();
                let mut state = egui::text_edit::TextEditState::load(ui.ctx(), widget_id)
                    .unwrap_or_default();
                let cursor = egui::text::CCursor::new(pos);
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(cursor)));
                state.store(ui.ctx(), widget_id);
            }

            self.draw_remote_marks(ui, &id, &out);
            ui.add_space(2.0);
        }

        if let Some(index) = typed_in {
            self.schedule_save(index);
            // This keystroke travels the room NOW, not in 250 ms.
            self.live_dirty = true;
        }
        if let Some(caret) = caret_now {
            if caret != self.caret || typed_in.is_some() {
                self.caret = caret;
                self.announce();
            } else if self.live_dirty {
                self.announce();
            }
        } else if self.live_dirty {
            self.announce();
        }
    }

    /// Remote carets and selections, drawn straight onto the paragraph's
    /// own galley — the page needs a transparent text mirror to find these
    /// coordinates; here the layout already knows them.
    fn draw_remote_marks(&self, ui: &egui::Ui, block: &str, out: &egui::text_edit::TextEditOutput) {
        let text_len = out.galley.text().chars().count();
        let origin = out.galley_pos.to_vec2();
        let painter = ui.painter();
        for (peer, mark) in &self.marks {
            if mark.block.as_deref() != Some(block) {
                continue;
            }
            // Positions are clamped to the local copy: awareness may outrun
            // the debounced save by a few frames, and that is fine — it is
            // ephemeral, and the next announce corrects it.
            let start = mark.start.min(text_len);
            let end = mark.end.clamp(start, text_len);
            let rect_at = |i: usize| {
                let cursor = out.galley.from_ccursor(egui::text::CCursor::new(i));
                out.galley.pos_from_cursor(&cursor).translate(origin)
            };
            let (from, to) = (rect_at(start), rect_at(end));

            if end > start {
                let fill = peer_color(peer, 64);
                if (from.top() - to.top()).abs() < 0.5 {
                    painter.rect_filled(Rect::from_min_max(from.min, to.max), 2.0, fill);
                } else {
                    // Wrapped selection: the first line to its end, the
                    // whole lines between, the last from its start.
                    let right = out.galley.rect.right() + origin.x;
                    let left = origin.x;
                    painter.rect_filled(
                        Rect::from_min_max(from.min, egui::pos2(right, from.bottom())),
                        2.0,
                        fill,
                    );
                    if to.top() - from.bottom() > 0.5 {
                        painter.rect_filled(
                            Rect::from_min_max(
                                egui::pos2(left, from.bottom()),
                                egui::pos2(right, to.top()),
                            ),
                            2.0,
                            fill,
                        );
                    }
                    painter.rect_filled(
                        Rect::from_min_max(egui::pos2(left, to.top()), to.max),
                        2.0,
                        fill,
                    );
                }
            }

            let color = peer_color(peer, 255);
            painter.rect_filled(
                Rect::from_min_size(to.min, Vec2::new(2.0, to.height())),
                0.0,
                color,
            );
            // The name tag, the page's four-character peer id.
            let label = peer.chars().take(4).collect::<String>();
            let font = FontId::new(9.0, egui::FontFamily::Monospace);
            let galley = ui.fonts(|f| {
                f.layout_no_wrap(label, font, BG)
            });
            let tag = Rect::from_min_size(
                egui::pos2(to.min.x - 2.0, to.min.y - galley.rect.height() - 4.0),
                galley.rect.size() + Vec2::new(8.0, 2.0),
            );
            painter.rect_filled(tag, 3.0, color);
            painter.galley(tag.min + Vec2::new(4.0, 1.0), galley, BG);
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

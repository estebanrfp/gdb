//! **mesh-cells-monitor, native** — the desktop member of GenosDB's monitor
//! family (`mesh-cells-monitor-d3/-lite/-modern/-particles/-retro.html`),
//! built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//! Deliberately the SAME name and the SAME default room as the browser ones:
//! run this beside `mesh-cells-monitor-d3.html` and both observe the very same
//! mesh, so their figures can be compared directly.
//!
//! Like the D3 monitor it draws a **force-directed graph** (same layout
//! constants), animates **message travel** across the topology and carries a
//! **mesh chat** — interoperable with the browser monitors' chat box, because
//! both ride `mesh.send` on the app room.
//!
//! And like the WEB monitors, the topology here is built from the EVENT
//! STREAM alone (`meshState`, `meshPeerState`, `channelOpen`, `peerLeft`) —
//! see ffi.rs for the surface, and `worker` below for the reconstruction.
//!
//!   # The reference's PUBLIC relays — meets the official browser examples:
//!   GENOSDB_LIB_DIR=/path/to/lib cargo run
//!   # A local demo relay instead:
//!   GENOSDB_LIB_DIR=/path/to/lib cargo run -- --relay ws://127.0.0.1:8080

mod ffi;

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use ffi::Db;

// ════════════════════════════════════════════════════════════════════
// The D3 monitor's constants, verbatim (LAYOUT / COLORS in the HTML).
// ════════════════════════════════════════════════════════════════════

const CELL_TO_CELL_DISTANCE: f32 = 120.0;
const BRIDGE_TO_CELL_DISTANCE: f32 = 70.0;
const PEER_TO_CELL_DISTANCE: f32 = 70.0;
const CELL_RADIUS: f32 = 10.0;
const PEER_RADIUS: f32 = 5.0;
const SELF_RADIUS: f32 = 5.0;
const CHARGE_STRENGTH: f32 = -120.0;
const COLLISION_PADDING: f32 = 8.0;
const BRIDGE_LINK_STRENGTH: f32 = 0.8;
const DEFAULT_LINK_STRENGTH: f32 = 0.5;

const COLOR_CELL: egui::Color32 = egui::Color32::from_rgb(0x3f, 0xb9, 0x50);
const COLOR_BRIDGE: egui::Color32 = egui::Color32::from_rgb(0xf0, 0xc0, 0x00);
const COLOR_PEER: egui::Color32 = egui::Color32::from_rgb(0xff, 0x6b, 0x35);
const COLOR_SELF: egui::Color32 = egui::Color32::from_rgb(0x58, 0xa6, 0xff);
const COLOR_SERVER: egui::Color32 = egui::Color32::from_rgb(0xa7, 0x8b, 0xfa);
const COLOR_MESSAGE: egui::Color32 = egui::Color32::from_rgb(0x39, 0xc5, 0xcf);
/// Declared-native peers — the web's `--node-native` (light cyan).
const COLOR_NATIVE: egui::Color32 = egui::Color32::from_rgb(0x67, 0xe8, 0xf9);

// d3-force defaults (velocity Verlet with alpha decay).
const ALPHA_MIN: f32 = 0.001;
const ALPHA_DECAY: f32 = 0.022_762_78; // 1 - 0.001^(1/300)
const VELOCITY_DECAY: f32 = 0.4;

// Animation timings, from the D3 monitor.
const SEGMENT_MS: f32 = 250.0;
const SEGMENT_TO_BRIDGE_MS: f32 = 180.0;
const SEGMENT_TO_DEST_MS: f32 = 280.0;
const PULSE_MS: f32 = 800.0;
const FLASH_IN_MS: f32 = 150.0;
const FLASH_OUT_MS: f32 = 300.0;
const SAME_CELL_STAGGER_MS: f32 = 150.0;
const CROSS_CELL_STAGGER_MS: f32 = 200.0;
const DEST_PEER_STAGGER_MS: f32 = 120.0;

// ════════════════════════════════════════════════════════════════════
// Shared state between the peer thread and the UI.
// ════════════════════════════════════════════════════════════════════

/// The topology snapshot the UI renders — the app room's mesh view, plus the
/// data room's replica size.
#[derive(Default, Clone)]
struct View {
    connected: bool,
    my_peer_id: String,
    /// The sealed topology epoch — bumps on every reseal.
    epoch: u64,
    my_cell: u64,
    cell_count: u64,
    is_bridge: bool,
    ttl: u64,
    /// peer id → cell (ours included).
    peers: BTreeMap<String, u64>,
    /// peer id → the cells it bridges.
    bridges: BTreeMap<String, Vec<u64>>,
    /// peer id → declared kind ("superpeer" for GenosSRV) — the badge.
    types: BTreeMap<String, String>,
    nodes_held: usize,
}

/// Something that happened on the network the UI should show and animate.
enum NetEvent {
    Chat { from: String, text: String },
}

#[derive(Default)]
struct Shared {
    view: View,
    events: Vec<NetEvent>,
    /// Chat lines the UI queued for sending (drained by the peer thread).
    outgoing: Vec<String>,
}

fn main() -> eframe::Result<()> {
    let (relays, room_name) = args();
    let shared = Arc::new(Mutex::new(Shared::default()));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([980.0, 700.0]),
        ..Default::default()
    };

    let ui_state = shared.clone();
    eframe::run_native(
        "GenosDB · Cellular Mesh Monitor (native)",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            // Arrows and dots: of egui's default faces only Hack, the monospace one,
            // has them. Let proportional text fall back to it instead of a box.
            let mut fonts = egui::FontDefinitions::default();
            fonts.families.entry(egui::FontFamily::Proportional).or_default().push("Hack".into());
            ctx.set_fonts(fonts);
            let bg = shared.clone();
            std::thread::Builder::new()
                .name("genosdb-worker".into())
                .spawn(move || worker(relays, room_name, bg, ctx))
                .expect("worker thread");
            Ok(Box::new(Monitor::new(ui_state)))
        }),
    )
}

/// The mesh's placement math, exactly as the sibling browser page computes
/// it locally (`computeCellForPeer` in mesh-cells-monitor.html; the same
/// functions are pinned by the conformance vectors): FNV-flavored hash over
/// UTF-16 code units, HRW cell election with strict `>`.
fn mesh_hash(s: &str) -> u32 {
    let mut h: u32 = 0;
    for u in s.encode_utf16() {
        h = (h ^ u32::from(u)).wrapping_mul(2_654_435_761);
    }
    h
}

fn cell_for(pid: &str, total_cells: u64) -> u64 {
    let (mut best, mut best_score) = (0u64, -1i64);
    for c in 0..total_cells.max(1) {
        let score = i64::from(mesh_hash(&format!("{pid}:{c}")));
        if score > best_score {
            best_score = score;
            best = c;
        }
    }
    best
}

/// Gossiped per-peer truth (`mesh:peer-state`) — bridge duties come from
/// here and are never recomputed locally, the web monitor's own rule.
struct PeerSeen {
    cell: u64,
    bridges: Vec<u64>,
    at: Instant,
}

/// The peer: joins in cells mode and rebuilds the topology from events —
/// exactly the browser monitors' diet (`mesh:state` / `mesh:peer-state`).
fn worker(relays: Vec<String>, room_name: String, shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    let db = match Db::open(&room_name, &relays) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("could not join: {e}");
            return;
        }
    };
    let my_peer_id = db.peer_id().unwrap_or_default();
    let (events_tx, events) = channel::<String>();
    if let Err(e) = db.events_into(events_tx) {
        eprintln!("event callback: {e}");
    }
    eprintln!(
        "[monitor] libgenosdb {} in \"{room_name}\" as {my_peer_id}",
        Db::version()
    );

    let cell_index = |cid: &str| -> Option<u64> { cid.strip_prefix("cell-")?.parse().ok() };
    // Presence is event-driven and instant (join/announce), exactly like the
    // web monitor: a node appears the moment the room hears it, placed by
    // the LOCAL placement math; the gossip refines bridges (and cells)
    // whenever it lands.
    let mut present: BTreeMap<String, Instant> = BTreeMap::new();
    let mut seen: BTreeMap<String, PeerSeen> = BTreeMap::new();
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    let (mut epoch, mut my_cell, mut cell_count, mut is_bridge, mut ttl) =
        (0u64, 0u64, 1u64, false, 5u64);
    let (mut connected, mut nodes_held) = (false, 0usize);
    let mut tick = Instant::now() - Duration::from_secs(10);

    loop {
        // One blocking wait paces the loop; then drain whatever queued.
        let first = match events.recv_timeout(Duration::from_millis(150)) {
            Ok(json) => Some(json),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        // The web monitor paints per event; publishing only on the 2 s tick
        // made the native one visibly lag. Anything that changes the
        // topology view marks it dirty and it publishes THIS pass (≤150 ms);
        // the tick keeps only the expensive upkeep.
        let mut dirty = false;
        for json in first.into_iter().chain(events.try_iter()) {
            let Ok(event) = serde_json::from_str::<serde_json::Value>(&json) else {
                continue;
            };
            if event["room"] != "app" {
                continue; // the graph plane syncs by itself; the mesh lives here
            }
            match event["type"].as_str() {
                // The local seal — epoch, own cell, geometry.
                Some("meshState") => {
                    epoch = event["epoch"].as_u64().unwrap_or(epoch);
                    my_cell = event["cellId"]
                        .as_str()
                        .and_then(cell_index)
                        .unwrap_or(my_cell);
                    cell_count = event["totalCells"].as_u64().unwrap_or(cell_count).max(1);
                    is_bridge = event["isBridge"].as_bool().unwrap_or(false);
                    ttl = event["dynamicTTL"].as_u64().unwrap_or(ttl);
                    dirty = true;
                }
                // Per-peer derived truth, re-emitted periodically — the
                // whole roster, ourselves included.
                Some("meshPeerState") => {
                    let (Some(id), Some(cell)) = (
                        event["id"].as_str(),
                        event["cell"].as_str().and_then(cell_index),
                    ) else {
                        continue;
                    };
                    let bridges: Vec<u64> = event["bridges"]
                        .as_array()
                        .map(|list| {
                            list.iter()
                                .filter_map(|b| b.as_str().and_then(cell_index))
                                .collect()
                        })
                        .unwrap_or_default();
                    seen.insert(
                        id.to_string(),
                        PeerSeen {
                            cell,
                            bridges,
                            at: Instant::now(),
                        },
                    );
                    if !present.contains_key(id) {
                        eprintln!(
                            "[monitor] first sight of {} via meshPeerState",
                            &id[..8.min(id.len())]
                        );
                    }
                    present.insert(id.to_string(), Instant::now());
                    dirty = true;
                }
                // The declared kind rides the offer — the badge.
                Some("channelOpen") | Some("peerAnnounced") => {
                    if let Some(peer) = event["peerId"].as_str() {
                        if !present.contains_key(peer) {
                            eprintln!(
                                "[monitor] first sight of {} via {}",
                                &peer[..8.min(peer.len())],
                                event["type"].as_str().unwrap_or("?")
                            );
                        }
                        present.insert(peer.to_string(), Instant::now());
                        if let Some(kind) = event["peerType"].as_str() {
                            types.insert(peer.to_string(), kind.to_string());
                        }
                        dirty = true;
                    }
                }
                Some("peerLeft") => {
                    if let Some(peer) = event["peerId"].as_str() {
                        present.remove(peer);
                        seen.remove(peer);
                        types.remove(peer);
                        dirty = true;
                    }
                }
                // Mesh chat — show it and let the UI animate its travel.
                Some("meshMessage") => {
                    let from = event["from"].as_str().unwrap_or_default().to_string();
                    let data = &event["data"];
                    let text = data
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| data.to_string());
                    if let Ok(mut s) = shared.lock() {
                        s.events.push(NetEvent::Chat { from, text });
                    }
                    ctx.request_repaint();
                }
                _ => {}
            }
        }

        // Chat the UI queued, whatever the tick phase.
        let outgoing: Vec<String> = {
            let mut s = shared.lock().unwrap();
            std::mem::take(&mut s.outgoing)
        };
        for text in outgoing {
            let _ = db.mesh_send(&serde_json::Value::String(text));
        }

        let ticked = tick.elapsed() >= Duration::from_secs(2);
        if ticked {
            tick = Instant::now();
            db.resync();
            // A roster entry lives on its re-emission; peerLeft prunes the
            // certain departures, this prunes the silent ones.
            seen.retain(|_, p| p.at.elapsed() < Duration::from_secs(40));
            present.retain(|_, at| at.elapsed() < Duration::from_secs(40));
            connected = db.connected_peers() > 0;
            nodes_held = db.nodes_held();
        }
        if !dirty && !ticked {
            continue;
        }

        let mut peers: BTreeMap<String, u64> = present
            .keys()
            .map(|id| {
                let cell = seen
                    .get(id)
                    .map(|p| p.cell)
                    .unwrap_or_else(|| cell_for(id, cell_count));
                (id.clone(), cell)
            })
            .collect();
        peers.insert(my_peer_id.clone(), my_cell);
        let bridges: BTreeMap<String, Vec<u64>> = seen
            .iter()
            .filter(|(_, p)| !p.bridges.is_empty())
            .map(|(id, p)| (id.clone(), p.bridges.clone()))
            .collect();

        if let Ok(mut s) = shared.lock() {
            s.view = View {
                connected,
                my_peer_id: my_peer_id.clone(),
                epoch,
                my_cell,
                cell_count,
                is_bridge,
                ttl,
                peers,
                bridges,
                types: types.clone(),
                nodes_held,
            };
        }
        ctx.request_repaint();
    }
}

// ════════════════════════════════════════════════════════════════════
// Force-directed layout — a small, faithful d3-force.
// ════════════════════════════════════════════════════════════════════

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum NodeKey {
    Cell(u64),
    Peer(String),
}

struct SimNode {
    key: NodeKey,
    pos: egui::Vec2,
    vel: egui::Vec2,
    /// While dragged, the node is pinned here (d3's fx/fy).
    fixed: Option<egui::Vec2>,
    radius: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum LinkKind {
    Membership,
    CellCell,
    BridgeCell,
}

struct SimLink {
    a: usize,
    b: usize,
    kind: LinkKind,
}

#[derive(Default)]
struct ForceSim {
    nodes: Vec<SimNode>,
    index: HashMap<NodeKey, usize>,
    links: Vec<SimLink>,
    alpha: f32,
    alpha_target: f32,
}

impl ForceSim {
    /// Rebuild nodes/links from the view, keeping the positions of nodes that
    /// survive — the graph must not jump on every refresh.
    fn sync(&mut self, view: &View, center: egui::Vec2) {
        let mut rng_seed = 0u32;
        let mut jitter = |scale: f32| {
            // Tiny deterministic-ish jitter; new nodes must not stack exactly.
            rng_seed = rng_seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((rng_seed >> 16) as f32 / 65535.0 - 0.5) * scale
        };

        let mut keep: HashMap<NodeKey, (egui::Vec2, egui::Vec2)> = HashMap::new();
        for n in &self.nodes {
            keep.insert(n.key.clone(), (n.pos, n.vel));
        }
        self.nodes.clear();
        self.index.clear();
        self.links.clear();

        let cells: std::collections::BTreeSet<u64> = view.peers.values().copied().collect();

        for &cell in &cells {
            let key = NodeKey::Cell(cell);
            let (pos, vel) = keep.get(&key).copied().unwrap_or((
                center + egui::vec2(jitter(160.0), jitter(160.0)),
                egui::Vec2::ZERO,
            ));
            self.index.insert(key.clone(), self.nodes.len());
            self.nodes.push(SimNode {
                key,
                pos,
                vel,
                fixed: None,
                radius: CELL_RADIUS,
            });
        }

        for (peer, &cell) in &view.peers {
            let key = NodeKey::Peer(peer.clone());
            let anchor = self
                .index
                .get(&NodeKey::Cell(cell))
                .map(|&i| self.nodes[i].pos)
                .unwrap_or(center);
            let (pos, vel) = keep.get(&key).copied().unwrap_or((
                anchor + egui::vec2(jitter(60.0), jitter(60.0)),
                egui::Vec2::ZERO,
            ));
            let radius = if peer == &view.my_peer_id {
                SELF_RADIUS
            } else {
                PEER_RADIUS
            };
            self.index.insert(key.clone(), self.nodes.len());
            self.nodes.push(SimNode {
                key,
                pos,
                vel,
                fixed: None,
                radius,
            });
        }

        // Links, exactly the D3 monitor's three kinds.
        for (peer, &cell) in &view.peers {
            if let (Some(&a), Some(&b)) = (
                self.index.get(&NodeKey::Peer(peer.clone())),
                self.index.get(&NodeKey::Cell(cell)),
            ) {
                self.links.push(SimLink {
                    a,
                    b,
                    kind: LinkKind::Membership,
                });
            }
        }
        let sorted: Vec<u64> = cells.iter().copied().collect();
        for w in sorted.windows(2) {
            if w[1] - w[0] == 1 {
                if let (Some(&a), Some(&b)) = (
                    self.index.get(&NodeKey::Cell(w[0])),
                    self.index.get(&NodeKey::Cell(w[1])),
                ) {
                    self.links.push(SimLink {
                        a,
                        b,
                        kind: LinkKind::CellCell,
                    });
                }
            }
        }
        for (peer, bridged) in &view.bridges {
            let Some(&a) = self.index.get(&NodeKey::Peer(peer.clone())) else {
                continue;
            };
            let own = view.peers.get(peer);
            for &cell in bridged {
                if Some(&cell) == own {
                    continue;
                }
                if let Some(&b) = self.index.get(&NodeKey::Cell(cell)) {
                    self.links.push(SimLink {
                        a,
                        b,
                        kind: LinkKind::BridgeCell,
                    });
                }
            }
        }
    }

    fn restart(&mut self, alpha: f32) {
        self.alpha = self.alpha.max(alpha);
    }

    /// One d3 tick: alpha decay, link springs, many-body charge, centering,
    /// collision, velocity-decayed integration.
    fn step(&mut self, center: egui::Vec2) {
        if self.alpha < ALPHA_MIN && self.alpha_target == 0.0 {
            return;
        }
        self.alpha += (self.alpha_target - self.alpha) * ALPHA_DECAY;

        // forceLink, with d3's degree bias.
        let mut degree = vec![0u32; self.nodes.len()];
        for l in &self.links {
            degree[l.a] += 1;
            degree[l.b] += 1;
        }
        for l in &self.links {
            let (dist, strength) = match l.kind {
                LinkKind::CellCell => (CELL_TO_CELL_DISTANCE, DEFAULT_LINK_STRENGTH),
                LinkKind::BridgeCell => (BRIDGE_TO_CELL_DISTANCE, BRIDGE_LINK_STRENGTH),
                LinkKind::Membership => (PEER_TO_CELL_DISTANCE, DEFAULT_LINK_STRENGTH),
            };
            let (a, b) = (l.a, l.b);
            let delta =
                (self.nodes[b].pos + self.nodes[b].vel) - (self.nodes[a].pos + self.nodes[a].vel);
            let len = delta.length().max(1e-3);
            let k = (len - dist) / len * self.alpha * strength;
            let bias = degree[a] as f32 / (degree[a] + degree[b]) as f32;
            self.nodes[b].vel -= delta * k * bias;
            self.nodes[a].vel += delta * k * (1.0 - bias);
        }

        // forceManyBody, exact O(n²) — the graph is tens of nodes.
        //
        // Sign care: CHARGE_STRENGTH is negative (repulsion), so `push` points
        // from j toward i scaled by |w| — ADD it to i and SUBTRACT from j and
        // the pair separates. Backwards, the "charge" quietly attracts and the
        // peers of a cell end up huddled at ~half the link distance instead of
        // ringed around it like the D3 monitor's.
        for i in 0..self.nodes.len() {
            for j in (i + 1)..self.nodes.len() {
                let delta = self.nodes[j].pos - self.nodes[i].pos;
                let l2 = delta.length_sq().max(1.0);
                let w = CHARGE_STRENGTH * self.alpha / l2;
                let push = delta * w;
                self.nodes[i].vel += push;
                self.nodes[j].vel -= push;
            }
        }

        // forceCenter: translate so the mean sits on the canvas centre.
        if !self.nodes.is_empty() {
            let mean = self
                .nodes
                .iter()
                .fold(egui::Vec2::ZERO, |acc, n| acc + n.pos)
                / self.nodes.len() as f32;
            let shift = mean - center;
            for n in &mut self.nodes {
                n.pos -= shift;
            }
        }

        // forceCollide (positional, one pass).
        for i in 0..self.nodes.len() {
            for j in (i + 1)..self.nodes.len() {
                let min = self.nodes[i].radius + self.nodes[j].radius + COLLISION_PADDING;
                let delta = self.nodes[j].pos - self.nodes[i].pos;
                let len = delta.length();
                if len > 0.0 && len < min {
                    let push = delta * ((min - len) / len * 0.5);
                    self.nodes[i].pos -= push;
                    self.nodes[j].pos += push;
                }
            }
        }

        for n in &mut self.nodes {
            if let Some(f) = n.fixed {
                n.pos = f;
                n.vel = egui::Vec2::ZERO;
                continue;
            }
            n.vel *= 1.0 - VELOCITY_DECAY;
            n.pos += n.vel;
        }
    }

    fn pos(&self, key: &NodeKey) -> Option<egui::Pos2> {
        self.index.get(key).map(|&i| self.nodes[i].pos.to_pos2())
    }
}

// ════════════════════════════════════════════════════════════════════
// Message-travel animations — the D3 monitor's choreography.
// ════════════════════════════════════════════════════════════════════

struct Particle {
    /// Waypoints, snapshotted at spawn like the D3 monitor does.
    points: Vec<egui::Pos2>,
    /// Per-segment duration (ms).
    durations: Vec<f32>,
    /// Node keys per waypoint, for intermediate flashes.
    keys: Vec<Option<(NodeKey, egui::Color32)>>,
    start: f64,
    label: Option<String>,
    flash_intermediates: bool,
    /// Which segment boundaries have already pulsed.
    fired: usize,
}

struct Pulse {
    pos: egui::Pos2,
    color: egui::Color32,
    start: f64,
    opacity: f32,
}

struct Flash {
    key: NodeKey,
    color: egui::Color32,
    start: f64,
}

#[derive(Default)]
struct Anims {
    particles: Vec<Particle>,
    pulses: Vec<Pulse>,
    flashes: Vec<Flash>,
    /// Particles waiting for their staggered start.
    pending: Vec<(f64, Particle)>,
}

impl Anims {
    fn active(&self) -> bool {
        !self.particles.is_empty()
            || !self.pulses.is_empty()
            || !self.flashes.is_empty()
            || !self.pending.is_empty()
    }

    fn pulse(&mut self, pos: egui::Pos2, color: egui::Color32, opacity: f32, now: f64) {
        self.pulses.push(Pulse {
            pos,
            color,
            start: now,
            opacity,
        });
    }

    fn flash(&mut self, key: NodeKey, color: egui::Color32, now: f64) {
        self.flashes.push(Flash {
            key,
            color,
            start: now,
        });
    }

    /// The full broadcast choreography (`animateFullMessage` /
    /// `animateFullBroadcast`): pulse at the sender, staggered runs to every
    /// same-cell peer, then a staggered run per other cell — through the
    /// bridge when one is known — fanning out to that cell's peers.
    #[allow(clippy::too_many_arguments)]
    fn spawn_broadcast(&mut self, sim: &ForceSim, view: &View, from: &str, label: &str, now: f64) {
        let Some(&from_cell) = view.peers.get(from) else {
            return;
        };
        let from_key = NodeKey::Peer(from.to_string());
        let Some(from_pos) = sim.pos(&from_key) else {
            return;
        };

        self.pulse(from_pos, COLOR_MESSAGE, 1.0, now);
        self.flash(from_key.clone(), COLOR_MESSAGE, now);

        let short = |s: &str| -> String {
            if s.chars().count() > 12 {
                let head: String = s.chars().take(12).collect();
                format!("{head}…")
            } else {
                s.to_string()
            }
        };
        let label = short(label);

        // 1. Same-cell peers, 150 ms apart; the first run carries the label.
        let same_cell: Vec<&String> = view
            .peers
            .iter()
            .filter(|(p, &c)| c == from_cell && p.as_str() != from)
            .map(|(p, _)| p)
            .collect();
        for (idx, peer) in same_cell.iter().enumerate() {
            let path = [
                Some((from_key.clone(), COLOR_PEER)),
                Some((NodeKey::Cell(from_cell), COLOR_CELL)),
                Some((NodeKey::Peer((*peer).clone()), COLOR_PEER)),
            ];
            let points: Vec<egui::Pos2> = path
                .iter()
                .filter_map(|k| sim.pos(&k.as_ref().unwrap().0))
                .collect();
            if points.len() < 3 {
                continue;
            }
            self.pending.push((
                now + (idx as f32 * SAME_CELL_STAGGER_MS) as f64 / 1000.0,
                Particle {
                    points,
                    durations: vec![SEGMENT_MS, SEGMENT_TO_DEST_MS],
                    keys: path.to_vec(),
                    start: 0.0,
                    label: (idx == 0 && !label.is_empty()).then(|| label.clone()),
                    flash_intermediates: true,
                    fired: 0,
                },
            ));
        }

        // 2. Other cells (bridgesPerEdge > 0 is the default config here).
        let mut other_cells: Vec<u64> = view
            .peers
            .values()
            .copied()
            .filter(|&c| c != from_cell)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        other_cells.sort_unstable();

        let base = now + (same_cell.len() as f32 * SAME_CELL_STAGGER_MS) as f64 / 1000.0;
        for (index, to_cell) in other_cells.iter().enumerate() {
            let start = base + (index as f32 * CROSS_CELL_STAGGER_MS) as f64 / 1000.0;

            // The cell path: origin peer → own cell → [bridge → cell]* .
            let mut keys: Vec<Option<(NodeKey, egui::Color32)>> = vec![
                Some((from_key.clone(), COLOR_PEER)),
                Some((NodeKey::Cell(from_cell), COLOR_CELL)),
            ];
            let mut durations: Vec<f32> = vec![SEGMENT_MS];
            let step: i64 = if from_cell < *to_cell { 1 } else { -1 };
            let mut current = from_cell as i64;
            while current != *to_cell as i64 {
                let next = current + step;
                if let Some(bridge) = bridge_between(view, current as u64, next as u64) {
                    keys.push(Some((NodeKey::Peer(bridge), COLOR_BRIDGE)));
                    durations.push(SEGMENT_TO_BRIDGE_MS);
                }
                keys.push(Some((NodeKey::Cell(next as u64), COLOR_CELL)));
                durations.push(SEGMENT_MS);
                current = next;
            }

            let points: Vec<egui::Pos2> = keys
                .iter()
                .filter_map(|k| sim.pos(&k.as_ref().unwrap().0))
                .collect();
            if points.len() < 2 {
                continue;
            }
            let total_ms: f32 = durations.iter().sum();
            self.pending.push((
                start,
                Particle {
                    points,
                    durations: durations.clone(),
                    keys: keys.clone(),
                    start: 0.0,
                    label: (index == 0 && !label.is_empty()).then(|| label.clone()),
                    flash_intermediates: true,
                    fired: 0,
                },
            ));

            // On arrival, fan out to each peer of the destination cell.
            let dest_peers: Vec<&String> = view
                .peers
                .iter()
                .filter(|(p, &c)| c == *to_cell && p.as_str() != from)
                .map(|(p, _)| p)
                .collect();
            for (di, peer) in dest_peers.iter().enumerate() {
                let path = [
                    Some((NodeKey::Cell(*to_cell), COLOR_CELL)),
                    Some((NodeKey::Peer((*peer).clone()), COLOR_PEER)),
                ];
                let points: Vec<egui::Pos2> = path
                    .iter()
                    .filter_map(|k| sim.pos(&k.as_ref().unwrap().0))
                    .collect();
                if points.len() < 2 {
                    continue;
                }
                self.pending.push((
                    start
                        + (total_ms + 100.0) as f64 / 1000.0
                        + (di as f32 * DEST_PEER_STAGGER_MS) as f64 / 1000.0,
                    Particle {
                        points,
                        durations: vec![SEGMENT_TO_DEST_MS],
                        keys: path.to_vec(),
                        start: 0.0,
                        label: None,
                        flash_intermediates: false,
                        fired: 0,
                    },
                ));
            }
        }
    }

    /// Advance and draw everything. Returns whether anything is still moving.
    fn paint(&mut self, painter: &egui::Painter, sim: &ForceSim, now: f64) {
        // Promote pending particles whose time has come.
        let mut i = 0;
        while i < self.pending.len() {
            if now >= self.pending[i].0 {
                let (_, mut p) = self.pending.remove(i);
                p.start = now;
                self.particles.push(p);
            } else {
                i += 1;
            }
        }

        // Pulse rings: r 8→45, opacity →0, stroke 3→1 over 0.8 s, ease-out.
        self.pulses.retain(|p| {
            let t = ((now - p.start) * 1000.0) as f32 / PULSE_MS;
            if t >= 1.0 {
                return false;
            }
            let e = 1.0 - (1.0 - t).powi(3);
            let radius = 8.0 + 37.0 * e;
            let alpha = (1.0 - e) * p.opacity;
            painter.circle_stroke(
                p.pos,
                radius,
                egui::Stroke::new(3.0 - 2.0 * e, color_with_alpha(p.color, alpha)),
            );
            true
        });

        // Particles along their waypoints.
        let mut done: Vec<usize> = Vec::new();
        for (pi, p) in self.particles.iter_mut().enumerate() {
            let mut elapsed = ((now - p.start) * 1000.0) as f32;
            let mut seg = 0;
            while seg < p.durations.len() && elapsed > p.durations[seg] {
                elapsed -= p.durations[seg];
                seg += 1;
            }

            // Flash nodes as the particle passes them.
            if p.flash_intermediates {
                while p.fired < seg && p.fired + 1 < p.points.len() {
                    p.fired += 1;
                    if let Some(Some((key, color))) = p.keys.get(p.fired).cloned() {
                        self.pulses.push(Pulse {
                            pos: p.points[p.fired],
                            color,
                            start: now,
                            opacity: 0.6,
                        });
                        self.flashes.push(Flash {
                            key,
                            color,
                            start: now,
                        });
                    }
                }
            }

            if seg >= p.durations.len() {
                // Arrived: green pulse + flash at the last waypoint.
                let last = *p.points.last().unwrap();
                self.pulses.push(Pulse {
                    pos: last,
                    color: COLOR_CELL,
                    start: now,
                    opacity: 1.0,
                });
                if let Some(Some((key, _))) = p.keys.last().cloned() {
                    self.flashes.push(Flash {
                        key,
                        color: COLOR_CELL,
                        start: now,
                    });
                }
                done.push(pi);
                continue;
            }

            let t = ease_cubic_in_out((elapsed / p.durations[seg]).clamp(0.0, 1.0));
            let a = p.points[seg];
            let b = p.points[seg + 1];
            let pos = a + (b - a) * t;

            // Trail: the path covered so far.
            for w in p.points[..=seg].windows(2) {
                painter.line_segment(
                    [w[0], w[1]],
                    egui::Stroke::new(1.5_f32, color_with_alpha(COLOR_MESSAGE, 0.35)),
                );
            }
            painter.line_segment(
                [a, pos],
                egui::Stroke::new(1.5_f32, color_with_alpha(COLOR_MESSAGE, 0.35)),
            );

            painter.circle_filled(pos, 6.0, COLOR_MESSAGE);

            if let Some(label) = &p.label {
                let rect = egui::Rect::from_center_size(
                    pos + egui::vec2(0.0, -21.0),
                    egui::vec2(74.0, 18.0),
                );
                painter.rect_filled(rect, 8.0, COLOR_MESSAGE);
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::proportional(10.0),
                    egui::Color32::from_rgb(0x10, 0x14, 0x18),
                );
            }
        }
        for &i in done.iter().rev() {
            self.particles.remove(i);
        }

        // Node flashes are drawn by the node painter via `flash_color`.
        self.flashes
            .retain(|f| ((now - f.start) * 1000.0) as f32 <= FLASH_IN_MS + FLASH_OUT_MS);
        let _ = sim;
    }

    /// Colour override for a node mid-flash (150 ms to the colour, 300 back).
    fn flash_color(&self, key: &NodeKey, base: egui::Color32, now: f64) -> egui::Color32 {
        for f in self.flashes.iter().rev() {
            if &f.key == key {
                let ms = ((now - f.start) * 1000.0) as f32;
                let t = if ms <= FLASH_IN_MS {
                    ms / FLASH_IN_MS
                } else {
                    1.0 - ((ms - FLASH_IN_MS) / FLASH_OUT_MS).clamp(0.0, 1.0)
                };
                return blend(base, f.color, t);
            }
        }
        base
    }
}

/// The elected bridge between two adjacent cells, if this view knows one —
/// the D3 monitor walks the same list.
fn bridge_between(view: &View, a: u64, b: u64) -> Option<String> {
    view.bridges
        .iter()
        .find(|(peer, bridged)| {
            let own = view.peers.get(*peer);
            (own == Some(&a) && bridged.contains(&b)) || (own == Some(&b) && bridged.contains(&a))
        })
        .map(|(peer, _)| peer.clone())
}

fn ease_cubic_in_out(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn color_with_alpha(c: egui::Color32, alpha: f32) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(
        c.r(),
        c.g(),
        c.b(),
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    )
}

fn blend(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    egui::Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

// ════════════════════════════════════════════════════════════════════
// The UI.
// ════════════════════════════════════════════════════════════════════

struct ChatLine {
    who: String,
    text: String,
    own: bool,
}

struct Monitor {
    shared: Arc<Mutex<Shared>>,
    sim: ForceSim,
    anims: Anims,
    chat_log: Vec<ChatLine>,
    chat_input: String,
    fingerprint: String,
    dragging: Option<usize>,
}

impl Monitor {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        Self {
            shared,
            sim: ForceSim::default(),
            anims: Anims::default(),
            chat_log: Vec::new(),
            chat_input: String::new(),
            fingerprint: String::new(),
            dragging: None,
        }
    }

    fn send_chat(&mut self, view: &View, now: f64) {
        let text = self.chat_input.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.chat_input.clear();
        if let Ok(mut s) = self.shared.lock() {
            s.outgoing.push(text.clone());
        }
        self.chat_log.push(ChatLine {
            who: "You".into(),
            text: text.clone(),
            own: true,
        });
        self.anims
            .spawn_broadcast(&self.sim, view, &view.my_peer_id, &text, now);
    }
}

fn short_id(id: &str) -> String {
    if id.len() > 10 {
        format!("{}…{}", &id[..4], &id[id.len() - 4..])
    } else {
        id.to_string()
    }
}

impl eframe::App for Monitor {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);

        // Pull the fresh view + whatever happened since the last frame.
        let (view, events) = {
            let mut s = self.shared.lock().unwrap();
            (s.view.clone(), std::mem::take(&mut s.events))
        };

        // Top stats — the D3 monitor's metric definitions, so the two can be
        // read side by side.
        egui::TopBottomPanel::top("stats").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("Cellular Mesh");
                ui.add_space(10.0);
                let (dot, text) = if view.connected {
                    (COLOR_CELL, "connected")
                } else {
                    (COLOR_BRIDGE, "waiting for peers")
                };
                ui.colored_label(dot, "●");
                ui.label(egui::RichText::new(text).weak().small());
                if view.is_bridge {
                    ui.label(egui::RichText::new("BRIDGE").small().color(COLOR_BRIDGE));
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                // The web monitor counts visible MEMBERS, self included
                // (allPeers.size) — same word, same meaning, same number.
                let member_count = view.peers.len();
                let cell_size = view.peers.values().filter(|&&c| c == view.my_cell).count();
                let cells_seen = view
                    .peers
                    .values()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len();
                // The web monitor's row, in its exact order and words —
                // the two are read side by side. Epoch and Nodes are this
                // app's extras, so they close the row.
                stat(ui, "Peers", &member_count.to_string(), Some(COLOR_PEER));
                stat(ui, "Cells", &cells_seen.to_string(), Some(COLOR_CELL));
                stat(ui, "Bridges", &view.bridges.len().to_string(), Some(COLOR_BRIDGE));
                stat(ui, "Cell size", &cell_size.to_string(), Some(COLOR_CELL));
                stat(ui, "Dynamic TTL", &view.ttl.to_string(), Some(COLOR_MESSAGE));
                stat(ui, "Epoch", &view.epoch.to_string(), None);
                stat(ui, "Nodes", &view.nodes_held.to_string(), None);
            });
            ui.add_space(8.0);
        });

        egui::SidePanel::right("side")
            .min_width(250.0)
            .show(ctx, |ui| {
                // The composer lives in the panel's own footer — anchored to
                // the window edge, never floating up with a short log.
                egui::TopBottomPanel::bottom("composer")
                    .frame(egui::Frame::none())
                    .show_inside(ui, |ui| {
                        ui.add_space(4.0);
                        let input = ui.add(
                            egui::TextEdit::singleline(&mut self.chat_input)
                                .hint_text("Type message…")
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                        if input.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            self.send_chat(&view, now);
                            input.request_focus();
                        }
                        ui.add_space(6.0);
                    });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for (color, name) in [
                        (COLOR_SELF, "You"),
                        (COLOR_PEER, "Peer"),
                        (COLOR_BRIDGE, "Bridge"),
                        (COLOR_SERVER, "Server"),
                        (COLOR_NATIVE, "Native"),
                        (COLOR_CELL, "Cell"),
                        (COLOR_MESSAGE, "Msg"),
                    ] {
                        ui.colored_label(color, "●");
                        ui.label(egui::RichText::new(name).small());
                    }
                });
                ui.separator();

                ui.label(egui::RichText::new("PEERS").small().weak());
                egui::ScrollArea::vertical()
                    .id_salt("peers")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for (peer, cell) in &view.peers {
                            ui.horizontal(|ui| {
                                let me = peer == &view.my_peer_id;
                                ui.colored_label(peer_color(&view, peer), "●");
                                ui.monospace(short_id(peer));
                                ui.label(
                                    egui::RichText::new(format!("cell-{cell}")).small().weak(),
                                );
                                if me {
                                    ui.label(egui::RichText::new("YOU").small().strong());
                                }
                                // The declared kind, as the web list badges it.
                                match view.types.get(peer).map(String::as_str) {
                                    Some("superpeer") => {
                                        ui.label(
                                            egui::RichText::new("SRV")
                                                .small()
                                                .color(COLOR_SERVER),
                                        );
                                    }
                                    Some("native") => {
                                        ui.label(
                                            egui::RichText::new("NATIVE")
                                                .small()
                                                .color(COLOR_NATIVE),
                                        );
                                    }
                                    _ => {}
                                }
                            });
                        }
                        if view.peers.len() <= 1 {
                            ui.label(egui::RichText::new("No other peers yet.").weak().small());
                        }
                    });

                ui.separator();
                ui.label(egui::RichText::new("MESH CHAT").small().weak());

                let log_height = ui.available_height() - 6.0;
                egui::ScrollArea::vertical()
                    .id_salt("chat")
                    .stick_to_bottom(true)
                    .max_height(log_height.max(60.0))
                    .show(ui, |ui| {
                        for line in &self.chat_log {
                            ui.horizontal_wrapped(|ui| {
                                let color = if line.own { COLOR_SELF } else { COLOR_MESSAGE };
                                ui.colored_label(color, format!("{}:", line.who));
                                ui.label(&line.text);
                            });
                        }
                        if self.chat_log.is_empty() {
                            ui.label(
                                egui::RichText::new("Messages travel the mesh visibly — try it.")
                                    .weak()
                                    .small(),
                            );
                        }
                    });

            });

        egui::CentralPanel::default().show(ctx, |ui| {
            let rect = ui.available_rect_before_wrap();
            let center = rect.center().to_vec2();

            // Rebuild the graph only when the topology actually changed.
            let fp = fingerprint(&view);
            if fp != self.fingerprint {
                self.fingerprint = fp;
                self.sim.sync(&view, center);
                self.sim.restart(0.6);
            }

            // Events arrive here so their animations use CURRENT positions.
            for event in events {
                match event {
                    NetEvent::Chat { from, text } => {
                        self.chat_log.push(ChatLine {
                            who: short_id(&from),
                            text: text.clone(),
                            own: false,
                        });
                        self.anims
                            .spawn_broadcast(&self.sim, &view, &from, &text, now);
                    }
                }
            }

            self.sim.step(center);

            let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
            if let Some(pointer) = response.interact_pointer_pos() {
                if response.drag_started() {
                    self.dragging = self
                        .sim
                        .nodes
                        .iter()
                        .position(|n| (n.pos.to_pos2() - pointer).length() < 14.0);
                    if self.dragging.is_some() {
                        self.sim.alpha_target = 0.3;
                        self.sim.restart(0.3);
                    }
                }
                if let Some(i) = self.dragging {
                    self.sim.nodes[i].fixed = Some(pointer.to_vec2());
                }
            }
            if response.drag_stopped() {
                if let Some(i) = self.dragging.take() {
                    self.sim.nodes[i].fixed = None;
                }
                self.sim.alpha_target = 0.0;
            }

            let painter = ui.painter_at(rect);

            // Links under nodes: membership faint, cell-cell, bridge dashed-ish.
            for l in &self.sim.links {
                let a = self.sim.nodes[l.a].pos.to_pos2();
                let b = self.sim.nodes[l.b].pos.to_pos2();
                let stroke = match l.kind {
                    LinkKind::Membership => {
                        egui::Stroke::new(1.0_f32, color_with_alpha(egui::Color32::GRAY, 0.35))
                    }
                    LinkKind::CellCell => {
                        egui::Stroke::new(1.5_f32, color_with_alpha(COLOR_CELL, 0.5))
                    }
                    LinkKind::BridgeCell => {
                        egui::Stroke::new(1.5_f32, color_with_alpha(COLOR_BRIDGE, 0.6))
                    }
                };
                painter.line_segment([a, b], stroke);
            }

            // Nodes.
            for n in &self.sim.nodes {
                let pos = n.pos.to_pos2();
                match &n.key {
                    NodeKey::Cell(cell) => {
                        let color = self.anims.flash_color(&n.key, COLOR_CELL, now);
                        painter.circle_stroke(pos, CELL_RADIUS, egui::Stroke::new(2.0_f32, color));
                        painter.circle_filled(
                            pos,
                            CELL_RADIUS - 4.0,
                            color_with_alpha(color, 0.25),
                        );
                        painter.text(
                            pos + egui::vec2(0.0, -CELL_RADIUS - 10.0),
                            egui::Align2::CENTER_CENTER,
                            format!("C{cell}"),
                            egui::FontId::proportional(11.0),
                            color,
                        );
                    }
                    NodeKey::Peer(peer) => {
                        let me = peer == &view.my_peer_id;
                        let is_bridge = view.bridges.contains_key(peer);
                        let base = peer_color(&view, peer);
                        let color = self.anims.flash_color(&n.key, base, now);
                        if !me && view.types.get(peer).is_some_and(|kind| kind == "native") {
                            // A thick ring with a wee hole — same footprint,
                            // never mistakable for the solid self disc.
                            painter.circle_stroke(
                                pos,
                                n.radius - 1.5,
                                egui::Stroke::new(3.0_f32, color),
                            );
                        } else {
                            painter.circle_filled(pos, n.radius, color);
                        }
                        if is_bridge {
                            painter.circle_stroke(
                                pos,
                                n.radius + 3.0,
                                egui::Stroke::new(1.5_f32, COLOR_BRIDGE),
                            );
                        }
                        if me {
                            painter.text(
                                pos + egui::vec2(0.0, 14.0),
                                egui::Align2::CENTER_CENTER,
                                "YOU",
                                egui::FontId::proportional(10.0),
                                ui.visuals().strong_text_color(),
                            );
                        } else {
                            let label = match view.types.get(peer) {
                                // The declared kind is the badge: GenosSRV
                                // shows as its role, not as a random id.
                                Some(kind) => format!("{} · {kind}", short_id(peer)),
                                None => short_id(peer),
                            };
                            painter.text(
                                pos + egui::vec2(0.0, 13.0),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(9.0),
                                ui.visuals().weak_text_color(),
                            );
                        }
                    }
                }
            }

            self.anims.paint(&painter, &self.sim, now);

            if view.cell_count == 1 {
                painter.text(
                    rect.center_bottom() + egui::vec2(0.0, -16.0),
                    egui::Align2::CENTER_CENTER,
                    "One cell — the mesh splits past ~10 peers",
                    egui::FontId::proportional(12.0),
                    ui.visuals().weak_text_color(),
                );
            }
        });

        // Animate at full rate only while something moves.
        if self.anims.active() || self.sim.alpha > ALPHA_MIN || self.dragging.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}

/// Node colour by role — self > server > native > bridge > peer, the web's
/// order (a declared kind names the fill; bridging shows as the ring).
fn peer_color(view: &View, peer: &str) -> egui::Color32 {
    if peer == view.my_peer_id {
        return COLOR_SELF;
    }
    match view.types.get(peer).map(String::as_str) {
        Some("superpeer") => COLOR_SERVER,
        Some("native") => COLOR_NATIVE,
        _ if view.bridges.contains_key(peer) => COLOR_BRIDGE,
        _ => COLOR_PEER,
    }
}

fn stat(ui: &mut egui::Ui, label: &str, value: &str, tint: Option<egui::Color32>) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).small().weak());
        let value = egui::RichText::new(value).heading();
        ui.label(match tint {
            Some(color) => value.color(color),
            None => value,
        });
    });
    ui.add_space(16.0);
}

/// A compact print of everything whose change should re-layout the graph.
fn fingerprint(view: &View) -> String {
    let mut out = format!("{}|{}", view.cell_count, view.my_cell);
    for (peer, cell) in &view.peers {
        out.push_str(peer);
        out.push('=');
        out.push_str(&cell.to_string());
        if let Some(b) = view.bridges.get(peer) {
            out.push('~');
            for c in b {
                out.push_str(&c.to_string());
            }
        }
        out.push(';');
    }
    out
}

fn args() -> (Vec<String>, String) {
    let argv: Vec<String> = std::env::args().collect();
    let get = |name: &str| {
        argv.iter()
            .position(|a| a == name)
            .and_then(|i| argv.get(i + 1))
            .cloned()
    };
    // No `--relay` = the published PUBLIC relays (the library's rtc default) —
    // the network the official browser examples sit on. Pass `--relay ws://…`
    // to join a local demo relay instead.
    let relays = match get("--relay") {
        Some(relay) => vec![relay],
        None => Vec::new(),
    };
    (
        relays,
        // The room the browser monitors join — matching it is the point.
        get("--room").unwrap_or_else(|| "mesh-cells-monitor".to_string()),
    )
}

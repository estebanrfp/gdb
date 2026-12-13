//! Permissions, native — the peer of `examples/sm-testbed.html`, built
//! ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//! Same room, same constitution, same guided scenario: a role assignment
//! is SIGNED DATA, not a live permission check — once the superadmin
//! signs it, any peer can carry it, so it reaches someone the signer
//! never meets. Run this beside the browser page in three windows and
//! watch a grant travel through Alice while the superadmin is offline.
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run
//!   cargo run -- --relay ws://127.0.0.1:8080 --login alice

mod design;
mod ffi;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use design::token::*;
use eframe::egui;
use ffi::Db;
use serde_json::json;

const DB_NAME: &str = "genosdb-sm-testbed";

/// ⚠️ TESTING ONLY — the same throwaway identities the browser page ships
/// with (shared with acls.html and governance.html), so either side can
/// log in with one click. Public phrases protect nothing.
const DEMO: [(&str, &str, &str); 3] = [
    (
        "Superadmin",
        "panic now afford carbon donate lecture drift excite collect essay stuff prosper",
        "0xbfDe0eCEC5332Fd86D2570085571D6051Df098dA",
    ),
    (
        "Alice",
        "prosper fossil kitten crisp view spread jeans shield prosper myself awake usage",
        "0x3546D4BA0ac3bfDea3F1511F82a078DDdb3F4931",
    ),
    (
        "Bob",
        "salmon grant recall neutral banner glow pluck divert cactus theory rally ship captain shaft cactus",
        "0x8089C0480139d85D82c1E20eeF08a77EF8cD7DEC",
    ),
];
const SUPERADMIN: &str = "0xbfDe0eCEC5332Fd86D2570085571D6051Df098dA";

/// The page's guided scenario, verbatim — steps 5 and 7 are the key ones.
const STEPS: [(&str, bool); 7] = [
    ("As Superadmin, promote Alice to manager. Her role updates live.", false),
    ("Close the superadmin's window. The peer count drops — the signer is offline.", false),
    ("Open Bob. Only Alice is online, and Bob is a guest.", false),
    ("Close Bob's window.", false),
    (
        "Reopen Superadmin and promote Bob by address, with Bob offline. Alice receives and \
         stores the signed grant.",
        true,
    ),
    ("Close the superadmin again. Only Alice holds Bob's promotion now.", false),
    (
        "Reopen Bob. Alice — not the superadmin — relays the grant, and Bob's role rises, \
         verified against the superadmin's signature.",
        true,
    ),
];

fn abbr_addr(address: &str) -> String {
    if address.len() > 12 {
        format!("{}…{}", &address[..6], &address[address.len() - 4..])
    } else {
        address.to_string()
    }
}

fn name_of(address: &str) -> String {
    DEMO.iter()
        .find(|(_, _, a)| a.eq_ignore_ascii_case(address))
        .map(|(name, _, _)| (*name).to_string())
        .unwrap_or_else(|| abbr_addr(address))
}

#[derive(Clone, Copy, PartialEq)]
enum LogKind {
    Info,
    Good,
    Warn,
    Bad,
}

#[derive(Default, Clone)]
struct View {
    address: String,
    role: String,
    connected: usize,
    /// address → role, from the `user:` nodes — the proof board.
    roster: BTreeMap<String, String>,
    log: Vec<(String, String, LogKind)>,
    /// The payoff caption under the big word.
    hero_note: String,
    /// When the role last changed — the hero flashes for a moment.
    role_changed_at: Option<Instant>,
}

impl Default for LogKind {
    fn default() -> Self {
        LogKind::Info
    }
}

enum Command {
    LogIn { phrase: String },
    Assign { address: String, role: String },
    Reset,
    LogOut,
}

#[derive(Default)]
struct Shared {
    view: View,
    commands: Vec<Command>,
}

fn note(shared: &Arc<Mutex<Shared>>, message: String, kind: LogKind) {
    let stamp = chrono::Local::now().format("%H:%M:%S").to_string();
    let mut state = shared.lock().unwrap();
    state.view.log.push((stamp, message, kind));
    let excess = state.view.log.len().saturating_sub(400);
    if excess > 0 {
        state.view.log.drain(..excess);
    }
}

fn args() -> (Vec<String>, Option<String>) {
    let mut relays = Vec::new();
    let mut login = None;
    let mut argv = std::env::args().skip(1);
    while let Some(arg) = argv.next() {
        match arg.as_str() {
            "--relay" => relays.extend(argv.next()),
            "--login" => login = argv.next(),
            _ => {}
        }
    }
    (relays, login)
}

fn main() -> eframe::Result<()> {
    let (relays, auto_login) = args();
    let shared = Arc::new(Mutex::new(Shared::default()));

    if let Some(name) = auto_login {
        match DEMO
            .iter()
            .find(|(label, _, _)| label.to_lowercase().contains(&name.to_lowercase()))
        {
            Some((_, phrase, _)) => shared.lock().unwrap().commands.push(Command::LogIn {
                phrase: (*phrase).to_string(),
            }),
            None => eprintln!("--login: no demo identity matches '{name}'"),
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1020.0, 780.0]),
        ..Default::default()
    };

    let ui_state = shared.clone();
    eframe::run_native(
        "GenosDB — How permissions travel",
        options,
        Box::new(move |cc| {
            design::install(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            let bg = shared.clone();
            std::thread::spawn(move || run_peer(relays, bg, ctx));
            Ok(Box::new(App::new(ui_state)))
        }),
    )
}

/// One session: join as the chosen identity, keep the roster fresh, sign
/// grants until log-out. Between sessions, the door can reset the testbed
/// through a session-less handle — the page's own pre-login `db`.
fn run_peer(relays: Vec<String>, shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    loop {
        let phrase = loop {
            let command = shared.lock().unwrap().commands.pop();
            match command {
                Some(Command::LogIn { phrase }) => break phrase,
                Some(Command::Reset) => {
                    let cleared = Db::open_anonymous(DB_NAME, &relays).and_then(|db| db.clear());
                    match cleared {
                        Ok(()) => note(&shared, "Testbed cleared.".into(), LogKind::Good),
                        Err(e) => note(&shared, format!("reset failed: {e}"), LogKind::Bad),
                    }
                    ctx.request_repaint();
                }
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(150)),
            }
        };

        let address = match ffi::sm_address(&phrase) {
            Ok(address) => address,
            Err(e) => {
                note(&shared, format!("that phrase is not valid: {e}"), LogKind::Bad);
                ctx.request_repaint();
                continue;
            }
        };

        // The page's boot: the superadmin list IS the root of trust.
        let db = match Db::open(DB_NAME, &relays, &phrase, &[SUPERADMIN]) {
            Ok(db) => db,
            Err(e) => {
                note(&shared, format!("could not join: {e}"), LogKind::Bad);
                ctx.request_repaint();
                continue;
            }
        };
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<String>();
        let _ = db.events_into(ev_tx);

        // The page's own subscription, reactive through the C ABI:
        // `db.map({ query: { role: { $exists: true } } }, callback)` — the
        // roster below is a MIRROR of its events, and a grant arriving
        // from a peer shows up here the moment the engine applies it.
        let (watch_tx, watch_rx) = std::sync::mpsc::channel::<serde_json::Value>();
        if let Err(e) = db.map_watch(
            Some(r#"{"query":{"role":{"$exists":true}}}"#),
            watch_tx,
        ) {
            note(&shared, format!("map watch: {e}"), LogKind::Bad);
        }
        let mut roster: BTreeMap<String, String> = BTreeMap::new();

        let is_superadmin = address.eq_ignore_ascii_case(SUPERADMIN);
        {
            let mut state = shared.lock().unwrap();
            state.view.address = address.clone();
            state.view.role = if is_superadmin { "superadmin".into() } else { "guest".into() };
            state.view.hero_note = "Signed by the superadmin, delivered by the mesh.".into();
            state.view.role_changed_at = None;
        }
        note(&shared, "Security manager active.".into(), LogKind::Good);
        note(
            &shared,
            format!("signed in as {} · {}", name_of(&address), abbr_addr(&address)),
            LogKind::Info,
        );
        ctx.request_repaint();

        let mut tick = Instant::now() - Duration::from_secs(10);
        'session: loop {
            std::thread::sleep(Duration::from_millis(200));

            // Peer arrivals and departures belong in the console, live.
            while let Ok(event) = ev_rx.try_recv() {
                match serde_json::from_str::<serde_json::Value>(&event)
                    .ok()
                    .and_then(|e| e["type"].as_str().map(str::to_string))
                    .as_deref()
                {
                    Some("peerAnnounced") => {}
                    Some("channelOpen") => {
                        note(&shared, "A peer joined the mesh.".into(), LogKind::Info);
                        ctx.request_repaint();
                    }
                    Some("peerLeft") => {
                        note(&shared, "A peer left the mesh.".into(), LogKind::Warn);
                        ctx.request_repaint();
                    }
                    _ => {}
                }
            }

            // The roster stream: per-node deltas, engine-filtered. A role
            // change logs the transition the page logs.
            let mut roster_dirty = false;
            while let Ok(event) = watch_rx.try_recv() {
                let Some(addr) = event["id"].as_str().and_then(|i| i.strip_prefix("user:")) else {
                    continue;
                };
                match event["action"].as_str() {
                    Some("removed") => {
                        roster.remove(addr);
                    }
                    Some(action) => {
                        let Some(role) = event["value"]["role"].as_str() else { continue };
                        if action == "updated" {
                            if let Some(previous) = roster.get(addr) {
                                if previous != role {
                                    note(
                                        &shared,
                                        format!("Roster: {} {previous} → {role}", name_of(addr)),
                                        LogKind::Info,
                                    );
                                }
                            }
                        }
                        roster.insert(addr.to_string(), role.to_string());
                    }
                    None => {}
                }
                roster_dirty = true;
            }
            if roster_dirty {
                let mut state = shared.lock().unwrap();
                let next_role = if is_superadmin {
                    "superadmin".to_string()
                } else {
                    roster.get(&address).cloned().unwrap_or_else(|| "guest".into())
                };
                let mut own_change = None;
                if !state.view.role.is_empty() && state.view.role != next_role {
                    own_change = Some((state.view.role.clone(), next_role.clone()));
                    state.view.hero_note = format!(
                        "{} → {next_role} — a signed grant just reached you through the mesh.",
                        state.view.role
                    );
                    state.view.role_changed_at = Some(Instant::now());
                }
                state.view.role = next_role;
                state.view.roster = roster.clone();
                drop(state);
                if let Some((from, to)) = own_change {
                    note(&shared, format!("Your role changed: {from} → {to}"), LogKind::Good);
                }
                ctx.request_repaint();
            }

            let pending: Vec<Command> = {
                let mut state = shared.lock().unwrap();
                std::mem::take(&mut state.commands)
            };
            for command in pending {
                match command {
                    Command::LogOut => {
                        let mut state = shared.lock().unwrap();
                        state.view = View {
                            log: std::mem::take(&mut state.view.log),
                            ..Default::default()
                        };
                        drop(state);
                        note(&shared, "signed out".into(), LogKind::Info);
                        ctx.request_repaint();
                        break 'session;
                    }
                    Command::Assign { address: target, role } => {
                        // The act IS the gate: assignRole verifies and
                        // refuses, which is the page's executeWithPermission
                        // answered by the same engine.
                        match db.assign_role(&target, &role) {
                            Ok(_) => note(
                                &shared,
                                format!(
                                    "Signed assignRole('{role}') → {} (target may be offline).",
                                    name_of(&target)
                                ),
                                LogKind::Good,
                            ),
                            Err(e) => {
                                note(&shared, format!("assignRole denied: {e}"), LogKind::Bad)
                            }
                        }
                    }
                    Command::Reset => {
                        match db.clear() {
                            Ok(()) => note(&shared, "Testbed cleared.".into(), LogKind::Good),
                            Err(e) => note(&shared, format!("reset failed: {e}"), LogKind::Bad),
                        }
                    }
                    Command::LogIn { .. } => {}
                }
                ctx.request_repaint();
            }

            if tick.elapsed() < Duration::from_secs(2) {
                continue;
            }
            tick = Instant::now();
            db.announce();
            db.resync();

            let connected = db.connected_peers().max(0) as usize;

            // Assert our own user node only while linked AND missing — the
            // roster mirror is the witness.
            if connected > 0 && !is_superadmin && !roster.contains_key(&address) {
                db.put(
                    &json!({ "ethAddress": address, "role": "guest" }),
                    &format!("user:{address}"),
                );
            }

            let mut state = shared.lock().unwrap();
            if state.view.connected != connected {
                state.view.connected = connected;
                drop(state);
                ctx.request_repaint();
            }
        }
    }
}

/// The page's logout icon, painted — a door open on the right and the
/// arrow leaving through it. No font glyph involved, so no tofu.
fn logout_icon(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    let color = if response.hovered() { TEXT_PRIMARY } else { TEXT_SECONDARY };
    let stroke = egui::Stroke::new(1.6_f32, color);
    let painter = ui.painter();
    let r = rect.shrink(3.0);
    let door = r.left() + r.width() * 0.55;
    painter.line_segment([egui::pos2(door, r.top()), egui::pos2(r.left(), r.top())], stroke);
    painter.line_segment([egui::pos2(r.left(), r.top()), egui::pos2(r.left(), r.bottom())], stroke);
    painter.line_segment([egui::pos2(r.left(), r.bottom()), egui::pos2(door, r.bottom())], stroke);
    let mid = r.center().y;
    let tip = r.right();
    painter.line_segment([egui::pos2(r.left() + r.width() * 0.35, mid), egui::pos2(tip, mid)], stroke);
    painter.line_segment([egui::pos2(tip - 4.5, mid - 3.5), egui::pos2(tip, mid)], stroke);
    painter.line_segment([egui::pos2(tip - 4.5, mid + 3.5), egui::pos2(tip, mid)], stroke);
    response.on_hover_text("Log out")
}

/// The page's role chip — a filled pill, colour by trust.
fn role_pill(ui: &mut egui::Ui, role: &str) {
    let (fill, text) = match role {
        "superadmin" => (TEXT_PRIMARY, BG_PRIMARY),
        "admin" => (VIOLET, BG_PRIMARY),
        "manager" => (ACCENT, BG_PRIMARY),
        "user" => (OK, BG_PRIMARY),
        _ => (BG_ELEVATED, TEXT_SECONDARY),
    };
    egui::Frame::none()
        .fill(fill)
        .rounding(egui::Rounding::same(999.0))
        .inner_margin(egui::Margin::symmetric(10.0, 3.0))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(role.to_uppercase())
                    .small()
                    .strong()
                    .color(text),
            );
        });
}

fn role_color(role: &str) -> egui::Color32 {
    match role {
        "superadmin" => VIOLET,
        "admin" => WARN,
        "manager" => ACCENT,
        "user" => OK,
        _ => TEXT_SECONDARY,
    }
}

struct App {
    shared: Arc<Mutex<Shared>>,
    view: View,
    target: String,
    role_choice: String,
}

impl App {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        Self {
            shared,
            view: View::default(),
            target: String::new(),
            role_choice: "user".into(),
        }
    }

    fn send(&self, command: Command) {
        self.shared.lock().unwrap().commands.push(command);
    }

    /// The door — the page's "Pick an identity" dialog, with the reset.
    fn login_screen(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(SPACE_6 * 2.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(480.0, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        design::card(ui, |ui| {
                            design::eyebrow(ui, "identity");
                            ui.add_space(SPACE_2);
                            ui.heading("Pick an identity");
                            ui.add_space(SPACE_2);
                            design::hint(
                                ui,
                                "Run this in three separate windows — each native window is \
                                 its own peer on the mesh. Superadmin grants roles; Alice and \
                                 Bob start as zero-trust guests.",
                            );
                            ui.add_space(SPACE_4);
                            design::rule(ui);
                            ui.add_space(SPACE_4);

                            for (label, phrase, addr) in DEMO {
                                ui.horizontal(|ui| {
                                    let clicked = ui
                                        .add_sized(
                                            [170.0, 30.0],
                                            egui::Button::new(format!("Sign in as {label}")),
                                        )
                                        .clicked();
                                    ui.label(design::mono(abbr_addr(addr)));
                                    if addr.eq_ignore_ascii_case(SUPERADMIN) {
                                        ui.label(design::role_tag("superadmin"));
                                    }
                                    if clicked {
                                        self.send(Command::LogIn {
                                            phrase: phrase.to_string(),
                                        });
                                    }
                                });
                            }

                            ui.add_space(SPACE_4);
                            design::rule(ui);
                            ui.add_space(SPACE_2);
                            // Preparation, not an action of the session: reset
                            // before starting the scenario, in each window.
                            if ui.button("Reset the testbed").clicked() {
                                self.send(Command::Reset);
                            }
                            ui.add_space(SPACE_2);
                            ui.label(
                                egui::RichText::new(
                                    "Throwaway identities with their phrases in the source, \
                                     shared with the other security examples. Never do this \
                                     in a real application.",
                                )
                                .small()
                                .color(WARN),
                            );
                        });
                        ui.add_space(SPACE_3);
                        ui.label(design::mono(format!("room {DB_NAME}")));
                        if let Some((stamp, line, kind)) = self.view.log.last() {
                            let color = match kind {
                                LogKind::Good => OK,
                                LogKind::Bad => DANGER,
                                LogKind::Warn => WARN,
                                LogKind::Info => TEXT_TERTIARY,
                            };
                            ui.label(
                                egui::RichText::new(format!("[{stamp}] {line}"))
                                    .small()
                                    .color(color),
                            );
                        }
                    },
                );
            });
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.view = self.shared.lock().unwrap().view.clone();

        if self.view.address.is_empty() {
            self.login_screen(ctx);
            return;
        }

        // ── Topbar: the brand, me, the door ──
        egui::TopBottomPanel::top("topbar")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("Permissions").color(TEXT_PRIMARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if logout_icon(ui).clicked() {
                            self.send(Command::LogOut);
                        }
                        ui.label(
                            egui::RichText::new(format!(
                                "{} · {}",
                                name_of(&self.view.address),
                                abbr_addr(&self.view.address)
                            ))
                            .color(TEXT_SECONDARY),
                        );
                    });
                });
            });

        // ── Sidebar: the network roster, live ──
        egui::SidePanel::left("roster")
            .exact_width(300.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::same(SPACE_4)),
            )
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    design::eyebrow(ui, "Network roster");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.view.roster.is_empty() {
                            ui.label(
                                egui::RichText::new(self.view.roster.len().to_string())
                                    .small()
                                    .color(TEXT_TERTIARY),
                            );
                        }
                    });
                });
                ui.add_space(SPACE_2);
                if self.view.roster.is_empty() {
                    design::empty_state(ui, "No identities yet.");
                }
                egui::ScrollArea::vertical()
                    .id_salt("roster-list")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (addr, role) in &self.view.roster {
                            let mine = addr.eq_ignore_ascii_case(&self.view.address);
                            egui::Frame::none()
                                .fill(if mine { BG_TERTIARY } else { BG_SECONDARY })
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    if mine { ACCENT } else { BORDER_SUBTLE },
                                ))
                                .rounding(egui::Rounding::same(RADIUS_SM))
                                .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(name_of(addr))
                                                .color(TEXT_PRIMARY),
                                        );
                                        ui.label(design::mono(abbr_addr(addr)));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| role_pill(ui, role),
                                        );
                                    });
                                });
                        }
                    });
            });

        // ── The console + statusbar, below ──
        egui::TopBottomPanel::bottom("statusbar")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, 7.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("libgenosdb {}", ffi::version()))
                            .small()
                            .color(TEXT_TERTIARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let n = self.view.connected;
                        ui.label(
                            egui::RichText::new(format!(
                                "{n} {}",
                                if n == 1 { "peer" } else { "peers" }
                            ))
                            .small()
                            .color(if n > 0 { OK } else { TEXT_TERTIARY }),
                        );
                    });
                });
            });

        egui::TopBottomPanel::bottom("console")
            .resizable(true)
            .default_height(150.0)
            .min_height(60.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_PRIMARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, SPACE_2)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("console")
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (stamp, line, kind) in &self.view.log {
                            let color = match kind {
                                LogKind::Good => OK,
                                LogKind::Bad => DANGER,
                                LogKind::Warn => WARN,
                                LogKind::Info => TEXT_SECONDARY,
                            };
                            ui.label(
                                egui::RichText::new(format!("[{stamp}] {line}"))
                                    .monospace()
                                    .size(12.0)
                                    .color(color),
                            );
                        }
                    });
            });

        // ── The content: hero, scenario, govern ──
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_PRIMARY)
                    .inner_margin(egui::Margin::same(SPACE_5)),
            )
            .show(ctx, |ui| {
                // The hero: this word changes on its own when a grant
                // reaches you — flash the frame for a moment when it does.
                let flashing = self
                    .view
                    .role_changed_at
                    .is_some_and(|at| at.elapsed() < Duration::from_millis(2500));
                if flashing {
                    ui.ctx().request_repaint_after(Duration::from_millis(120));
                }
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .stroke(egui::Stroke::new(
                        if flashing { 2.0_f32 } else { 1.0_f32 },
                        if flashing { ACCENT } else { BORDER_SUBTLE },
                    ))
                    .rounding(egui::Rounding::same(RADIUS_MD))
                    .inner_margin(egui::Margin::same(SPACE_5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        design::eyebrow(ui, "Your role");
                        ui.label(
                            egui::RichText::new(&self.view.role)
                                .size(44.0)
                                .strong()
                                .color(role_color(&self.view.role)),
                        );
                        ui.label(
                            egui::RichText::new(&self.view.hero_note)
                                .small()
                                .color(TEXT_SECONDARY),
                        );
                    });
                ui.add_space(SPACE_4);

                egui::ScrollArea::vertical()
                    .id_salt("content")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // ── Guided scenario ──
                        ui.label(
                            egui::RichText::new(
                                "Guided scenario — authority outlives the signer's connection",
                            )
                            .strong()
                            .color(TEXT_PRIMARY),
                        );
                        design::hint(
                            ui,
                            "A role assignment is signed data, not a live permission check. \
                             Once the superadmin signs it, any peer can carry it — so it can \
                             reach someone the signer never meets. Alice's window stays open \
                             throughout: she is the relay.",
                        );
                        ui.add_space(SPACE_2);
                        for (i, (text, key)) in STEPS.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("{}.", i + 1))
                                        .strong()
                                        .color(if *key { WARN } else { ACCENT }),
                                );
                                let body = egui::RichText::new(*text).color(if *key {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_SECONDARY
                                });
                                ui.label(if *key { body.strong() } else { body });
                            });
                        }

                        ui.add_space(SPACE_4);
                        design::rule(ui);
                        ui.add_space(SPACE_4);

                        // ── Govern — assign a role ──
                        ui.label(
                            egui::RichText::new("Govern — assign a role")
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        if self.view.role != "superadmin" {
                            design::hint(
                                ui,
                                "Only the superadmin can assign roles. Keep this window open — \
                                 as Alice you are the relay that carries grants to peers the \
                                 superadmin never meets.",
                            );
                        } else {
                            design::hint(
                                ui,
                                "Assigning a role writes a signed grant to user:<address>. The \
                                 target need not be online: the grant travels the mesh and \
                                 reaches them through any peer when they reconnect.",
                            );
                            ui.add_space(SPACE_2);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Target address")
                                        .small()
                                        .color(TEXT_TERTIARY),
                                );
                                ui.add_sized(
                                    [340.0, 28.0],
                                    egui::TextEdit::singleline(&mut self.target)
                                        .hint_text(
                                            egui::RichText::new("0x…").color(TEXT_TERTIARY),
                                        )
                                        .font(egui::TextStyle::Monospace),
                                );
                                egui::ComboBox::from_id_salt("role-select")
                                    .selected_text(&self.role_choice)
                                    .width(110.0)
                                    .show_ui(ui, |ui| {
                                        for role in ["guest", "user", "manager", "admin"] {
                                            ui.selectable_value(
                                                &mut self.role_choice,
                                                role.into(),
                                                role,
                                            );
                                        }
                                    });
                                if design::primary_button(ui, "Assign role").clicked() {
                                    let address = self.target.trim().to_string();
                                    if address.is_empty() {
                                        // The page toasts; the console is our
                                        // toast rail.
                                    } else {
                                        self.send(Command::Assign {
                                            address,
                                            role: self.role_choice.clone(),
                                        });
                                    }
                                }
                            });
                            // The shortcut that makes step 5 possible: target
                            // Bob by address, with Bob's window closed.
                            ui.horizontal(|ui| {
                                for (name, _, addr) in DEMO.iter().skip(1) {
                                    if ui.button(format!("Target {name}")).clicked() {
                                        self.target = (*addr).to_string();
                                    }
                                }
                            });
                        }
                    });
            });
    }
}

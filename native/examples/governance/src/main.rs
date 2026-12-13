//! Governance ladder, native — the peer of `examples/governance.html`,
//! built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//! Same room, same constitution, same ladder: log in as any demo
//! identity, vote points onto your own node, and watch the governance
//! engine — running INSIDE the library on the reference's 4-second
//! cycle, only while a superadmin is online — promote and demote by
//! last-match-wins. Writes are signed, incoming ops verified
//! ([src/ffi.rs](ffi.rs) is the whole surface).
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
use serde_json::{json, Value};

const DB_NAME: &str = "genosdb-governance-ladder";


/// ⚠️ TESTING ONLY — the same throwaway identities the browser page ships
/// with, so either side can log in with one click. Public phrases protect
/// nothing; never put a real one in source.
// Emoji note: egui's font renders single-codepoint emoji only — ZWJ sequences
// and variation selectors (the page's 🛡️/👩‍🦰/👨‍🦱) draw tofu boxes.
const DEMO: [(&str, &str, &str); 3] = [
    (
        "🛡 Superadmin",
        "panic now afford carbon donate lecture drift excite collect essay stuff prosper",
        "0xbfDe0eCEC5332Fd86D2570085571D6051Df098dA",
    ),
    (
        "👩 Alice",
        "prosper fossil kitten crisp view spread jeans shield prosper myself awake usage",
        "0x3546D4BA0ac3bfDea3F1511F82a078DDdb3F4931",
    ),
    (
        "👨 Bob",
        "salmon grant recall neutral banner glow pluck divert cactus theory rally ship captain shaft cactus",
        "0x8089C0480139d85D82c1E20eeF08a77EF8cD7DEC",
    ),
];
const SUPERADMIN: &str = "0xbfDe0eCEC5332Fd86D2570085571D6051Df098dA";

const MANAGER_AT: i64 = 2;
const ADMIN_AT: i64 = 4;

/// The page's `GOVERNANCE_RULES`, verbatim — the same JSON the browser
/// passes to `gdb(name, { sm: { governanceRules } })`, handed to the
/// library through the open cfg.
fn ladder_rules() -> Value {
    let member = json!({ "$in": ["user", "manager", "admin"] });
    json!([
        { "if": { "role": "guest" }, "offsetTimestamp": 5000, "then": { "assignRole": "user" } },
        { "if": { "role": member }, "then": { "assignRole": "user" } },
        { "if": { "role": member, "points": { "$gte": MANAGER_AT } }, "then": { "assignRole": "manager" } },
        { "if": { "role": member, "points": { "$gte": ADMIN_AT } }, "then": { "assignRole": "admin" } },
    ])
}

#[derive(Default, Clone)]
struct View {
    address: String,
    role: String,
    points: i64,
    connected: usize,
    /// address → whole `user:` node value (role, points, …).
    users: BTreeMap<String, Value>,
    log: Vec<(String, LogKind)>,
}

#[derive(Clone, Copy, PartialEq)]
enum LogKind {
    Info,
    Good,
    /// A climb reversed — the page paints demotions amber, not red.
    Demote,
    Bad,
}

/// What the UI asks the peer thread to do — the page's controls, one for one.
/// Logout/Reset are NOT commands: they respawn from the UI thread directly
/// (see `relaunch_at_login`), so they work even if the peer loop is wedged.
enum Command {
    LogIn { phrase: String },
    Vote { delta: i64 },
}

#[derive(Default)]
struct Shared {
    view: View,
    commands: Vec<Command>,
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
        viewport: egui::ViewportBuilder::default().with_inner_size([960.0, 700.0]),
        ..Default::default()
    };

    let ui_state = shared.clone();
    eframe::run_native(
        "GenosDB — Roles decided by rule",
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

/// One session: join as the chosen identity (governance rules ride the
/// open cfg — the library runs the ladder while this identity is the
/// superadmin), keep the roster fresh, vote on our own node.
fn run_peer(relays: Vec<String>, shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    eprintln!("[governance] peer thread up; relays: {relays:?}");
    loop {
        let phrase = loop {
            let command = shared.lock().unwrap().commands.pop();
            match command {
                Some(Command::LogIn { phrase }) => break phrase,
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(150)),
            }
        };

        // The page's `new Wallet(phrase).address` — validate before joining.
        let address = match ffi::sm_address(&phrase) {
            Ok(address) => address,
            Err(e) => {
                note(&shared, format!("that phrase is not valid: {e}"), LogKind::Bad);
                ctx.request_repaint();
                continue;
            }
        };
        let is_super = address.eq_ignore_ascii_case(SUPERADMIN);

        note(&shared, format!("joining {DB_NAME} as {}…", short(&address)), LogKind::Info);
        let db = match Db::open(DB_NAME, &relays, &phrase, &[SUPERADMIN], ladder_rules()) {
            Ok(db) => db,
            Err(e) => {
                note(&shared, format!("could not join: {e}"), LogKind::Bad);
                ctx.request_repaint();
                continue;
            }
        };
        // Keep the event pipeline drained — an unread emitter must never
        // back up. The roster itself refreshes by polling below.
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<String>();
        let _ = db.events_into(ev_tx);

        // The page's own subscription, reactive through the C ABI:
        // `db.map({ query: { role: { $exists: true } } }, callback)`. The
        // roster below is a MIRROR of its events — a promotion the engine
        // applies shows up here the moment it lands, not on the next tick.
        let (watch_tx, watch_rx) = std::sync::mpsc::channel::<serde_json::Value>();
        if let Err(e) = db.map_watch(
            Some(r#"{"query":{"role":{"$exists":true}}}"#),
            watch_tx,
        ) {
            note(&shared, format!("map watch: {e}"), LogKind::Bad);
        }
        let mut users: BTreeMap<String, Value> = BTreeMap::new();

        {
            let mut state = shared.lock().unwrap();
            state.view.address = address.clone();
            state.view.role = if is_super { "superadmin".into() } else { "guest".into() };
        }
        note(&shared, format!("signed in as {}", short(&address)), LogKind::Good);
        ctx.request_repaint();

        let mut tick = Instant::now() - Duration::from_secs(10);
        loop {
            std::thread::sleep(Duration::from_millis(200));
            while ev_rx.try_recv().is_ok() {}

            // The roster stream: per-node deltas. Role transitions feed the
            // page's activity log with the same up/down colouring.
            let mut roster_dirty = false;
            while let Ok(event) = watch_rx.try_recv() {
                let Some(addr) = event["id"].as_str().and_then(|i| i.strip_prefix("user:")) else {
                    continue;
                };
                match event["action"].as_str() {
                    Some("removed") => {
                        users.remove(addr);
                    }
                    Some(_) => {
                        let value = event["value"].clone();
                        let role = value.get("role").and_then(Value::as_str).unwrap_or("guest");
                        if let Some(prev) =
                            users.get(addr).and_then(|v| v.get("role")).and_then(Value::as_str)
                        {
                            if prev != role {
                                let rank = |r: &str| match r {
                                    "guest" => 0,
                                    "user" => 1,
                                    "manager" => 2,
                                    "admin" => 3,
                                    _ => 4,
                                };
                                let kind = if rank(role) >= rank(prev) {
                                    LogKind::Good
                                } else {
                                    LogKind::Demote
                                };
                                note(
                                    &shared,
                                    format!("{}: {prev} → {role}", first_name(addr)),
                                    kind,
                                );
                            }
                        }
                        users.insert(addr.to_string(), value);
                    }
                    None => {}
                }
                roster_dirty = true;
            }
            if roster_dirty {
                let mut state = shared.lock().unwrap();
                state.view.role = if is_super {
                    "superadmin".into()
                } else {
                    users
                        .get(&address)
                        .and_then(|v| v.get("role"))
                        .and_then(Value::as_str)
                        .unwrap_or("guest")
                        .to_string()
                };
                state.view.points = users
                    .get(&address)
                    .and_then(|v| v.get("points"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                state.view.users = users.clone();
                drop(state);
                ctx.request_repaint();
            }

            let pending: Vec<Command> = {
                let mut state = shared.lock().unwrap();
                std::mem::take(&mut state.commands)
            };
            for command in pending {
                match command {
                    Command::Vote { delta } => {
                        // The page's atomic points write: spread the existing
                        // value, change points only — role stays whatever the
                        // engine last assigned.
                        let current = shared
                            .lock()
                            .unwrap()
                            .view
                            .users
                            .get(&address)
                            .cloned()
                            .unwrap_or_else(|| json!({}));
                        let mut next = if current.is_object() { current } else { json!({}) };
                        let points = next.get("points").and_then(Value::as_i64).unwrap_or(0);
                        let target = (points + delta).max(0);
                        if target != points {
                            next["points"] = json!(target);
                            db.put(&next, &format!("user:{address}"));
                            note(&shared, format!("voted {delta:+} → {target} points"), LogKind::Info);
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

            // Assert our user node only while linked AND missing — writing earlier is erased by the first
            // fullStateSync, rewriting later overwrites promotions.
            if connected > 0 && !users.contains_key(&address) {
                let role = if is_super { "superadmin" } else { "guest" };
                db.put(
                    &json!({ "ethAddress": address, "role": role, "points": 0 }),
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

/// The page's `abbr_addr` — 0x1234…abcd.
fn abbr_addr(address: &str) -> String {
    if address.len() > 12 {
        format!("{}…{}", &address[..6], &address[address.len() - 4..])
    } else {
        address.to_string()
    }
}

/// Spawn a fresh copy of this app at the login screen (same `--relay` flags,
/// no `--login`) and exit. The copy starts from an orphaned subshell, so it
/// outlives this process and opens its own window.
fn relaunch_at_login() -> ! {
    let exe = std::env::current_exe().expect("own path");
    let mut args: Vec<String> = Vec::new();
    let mut argv = std::env::args().skip(1);
    while let Some(arg) = argv.next() {
        match arg.as_str() {
            "--login" => {
                let _ = argv.next();
            }
            other => args.push(other.to_string()),
        }
    }
    // Keep the respawn's console: sessions after a Logout/Reset stay as
    // observable as the first one, in a log next to the system's temp files.
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let log = std::env::temp_dir().join("genosdb-governance.log");
    let line = format!(
        "( {} {} >>{} 2>&1 & )",
        quote(&exe.to_string_lossy()),
        args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "),
        quote(&log.to_string_lossy())
    );
    let _ = std::process::Command::new("/bin/sh")
        .args(["-c", &line])
        .spawn();
    std::process::exit(0)
}

/// Log to the UI panel AND stderr — the page runs with `debug: true`, and a
/// console you can tail is what makes this window scriptable.
fn note(shared: &Arc<Mutex<Shared>>, message: String, kind: LogKind) {
    eprintln!("[governance] {message}");
    let message = format!("[{}] {message}", chrono::Local::now().format("%H:%M:%S"));
    let mut state = shared.lock().unwrap();
    state.view.log.push((message, kind));
    let excess = state.view.log.len().saturating_sub(120);
    if excess > 0 {
        state.view.log.drain(..excess);
    }
}

fn short(address: &str) -> String {
    if address.len() > 10 {
        format!("{}…{}", &address[..6], &address[address.len() - 4..])
    } else {
        address.to_string()
    }
}

fn first_name(address: &str) -> &'static str {
    DEMO.iter()
        .find(|(_, _, a)| a.eq_ignore_ascii_case(address))
        .map(|(label, _, _)| label.split_whitespace().last().unwrap_or("Peer"))
        .unwrap_or("Peer")
}

struct App {
    shared: Arc<Mutex<Shared>>,
}

impl App {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        Self { shared }
    }

    fn send(&self, command: Command) {
        self.shared.lock().unwrap().commands.push(command);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let view = self.shared.lock().unwrap().view.clone();
        if view.address.is_empty() {
            self.login_screen(ctx, &view);
        } else {
            self.app_screen(ctx, &view);
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    /// Signed out IS a state, and the door is the only thing in it (§4.1).
    fn login_screen(&mut self, ctx: &egui::Context, view: &View) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(SPACE_6 * 2.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(460.0, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        design::card(ui, |ui| {
                            design::eyebrow(ui, "governance");
                            ui.add_space(SPACE_2);
                            ui.heading("Role Promotion & Demotion");
                            ui.add_space(SPACE_2);
                            design::hint(
                                ui,
                                "The merit ladder, resolved by last-match-wins and signed \
                                 by an online superadmin: a guest is promoted to user in \
                                 ~5 seconds, climbs to manager at 2 points and admin at 4, \
                                 and dropping below a threshold auto-demotes.",
                            );
                            ui.add_space(SPACE_3);
                            design::hint(
                                ui,
                                "This window is a drop-in actor beside the browser page — \
                                 same room, same identities, same rules. Run it as the \
                                 relay, the engine, or the promoted peer.",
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
                            ui.label(
                                egui::RichText::new(
                                    "Fixed demo identities — public throwaway phrases, \
                                     the same three the browser page ships.",
                                )
                                .small()
                                .color(WARN),
                            );
                            ui.add_space(SPACE_3);
                            // The page keeps its reset on this front card; so
                            // do we. A fresh process IS the cleared state here.
                            ui.vertical_centered(|ui| {
                                if ui
                                    .button("Reset demo DB")
                                    .on_hover_text(
                                        "Start this window over (fresh process at this \
                                         door). Local, like the page's button: reset \
                                         every window to reset the whole demo.",
                                    )
                                    .clicked()
                                {
                                    relaunch_at_login();
                                }
                            });
                        });
                        ui.add_space(SPACE_3);
                        ui.label(design::mono(format!("room {DB_NAME}")));
                        // Joining can take a moment (public relays especially):
                        // a silent click reads as a dead button, so the last
                        // peer-thread note shows right here.
                        if let Some((line, kind)) = view.log.last() {
                            ui.add_space(SPACE_2);
                            let color = match kind {
                                LogKind::Info => TEXT_SECONDARY,
                                LogKind::Good => OK,
                                LogKind::Demote => WARN,
                                LogKind::Bad => DANGER,
                            };
                            ui.label(egui::RichText::new(line).small().color(color));
                        }
                    },
                );
            });
        });
    }

    fn app_screen(&mut self, ctx: &egui::Context, view: &View) {
        // ── Header: title left, identity + logout right ────────────────
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_5, SPACE_3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("Governance").color(TEXT_PRIMARY).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if logout_icon(ui).clicked() {
                            relaunch_at_login();
                        }
                        ui.label(
                            design::mono(format!(
                                "{} · {}",
                                first_name(&view.address),
                                abbr_addr(&view.address)
                            ))
                            .color(TEXT_SECONDARY),
                        );
                    });
                });
            });

        // ── Statusbar ──────────────────────────────────────────────────
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_5, SPACE_2)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let engine = if view.role == "superadmin" {
                        "Engine: running in this window"
                    } else {
                        "Engine: running in the superadmin's window"
                    };
                    ui.label(egui::RichText::new(engine).small().color(TEXT_TERTIARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            design::mono(format!(
                                "{} peer{}",
                                view.connected,
                                if view.connected == 1 { "" } else { "s" }
                            ))
                            .color(TEXT_SECONDARY),
                        );
                    });
                });
            });

        // ── Sidebar: MEMBERS with role pills ───────────────────────────
        egui::SidePanel::left("members")
            .exact_width(280.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_PRIMARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, SPACE_4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    design::eyebrow(ui, "members");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(design::mono(view.users.len().to_string()).color(TEXT_TERTIARY));
                    });
                });
                ui.add_space(SPACE_3);
                for (addr, value) in &view.users {
                    let role = value.get("role").and_then(Value::as_str).unwrap_or("guest");
                    let points = value.get("points").and_then(Value::as_i64).unwrap_or(0);
                    let me = addr.eq_ignore_ascii_case(&view.address);
                    let row = egui::Frame::none()
                        .fill(if me { BG_TERTIARY } else { BG_PRIMARY })
                        .rounding(egui::Rounding::same(RADIUS_SM))
                        .inner_margin(egui::Margin::symmetric(SPACE_3, SPACE_2 + 2.0));
                    let inner = row.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(first_name(addr))
                                    .color(TEXT_PRIMARY)
                                    .strong(),
                            );
                            if role != "superadmin" {
                                ui.label(
                                    design::mono(format!("{points} pts")).color(TEXT_TERTIARY),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    role_pill(ui, role);
                                },
                            );
                        });
                    });
                    if me {
                        let r = inner.response.rect;
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(r.left(), r.top()),
                                egui::vec2(2.5, r.height()),
                            ),
                            0.0,
                            ACCENT,
                        );
                    }
                    ui.add_space(2.0);
                }
            });

        // ── Main ───────────────────────────────────────────────────────
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_PRIMARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_6, SPACE_5)),
            )
            .show(ctx, |ui| {
              egui::ScrollArea::vertical()
                .id_salt("main")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                design::eyebrow(ui, "your role");
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(&view.role)
                        .size(44.0)
                        .color(TEXT_PRIMARY)
                        .strong(),
                );
                ui.add_space(SPACE_3);

                // The ladder, current rung outlined in accent.
                ui.horizontal(|ui| {
                    let ladder = [
                        ("guest", ""),
                        ("user", ""),
                        ("manager", "2 pts"),
                        ("admin", "4 pts"),
                    ];
                    for (i, (rung, note)) in ladder.iter().enumerate() {
                        if i > 0 {
                            ui.label(design::mono("→").color(TEXT_TERTIARY));
                        }
                        let current = &view.role == rung;
                        let (stroke, text) = if current {
                            (egui::Stroke::new(1.5_f32, ACCENT), TEXT_PRIMARY)
                        } else {
                            (egui::Stroke::new(1.0_f32, BORDER_STRONG), TEXT_SECONDARY)
                        };
                        let label = if note.is_empty() {
                            (*rung).to_string()
                        } else {
                            format!("{rung} {note}")
                        };
                        egui::Frame::none()
                            .stroke(stroke)
                            .rounding(egui::Rounding::same(RADIUS_LG))
                            .inner_margin(egui::Margin::symmetric(SPACE_3, 6.0))
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(label).color(text));
                            });
                    }
                });
                ui.add_space(SPACE_4);

                ui.label(
                    egui::RichText::new("The rules, as the engine reads them")
                        .color(TEXT_PRIMARY)
                        .strong(),
                );
                design::rule(ui);
                design::hint(
                    ui,
                    "Four objects passed to gdb(name, { sm: { governanceRules } }). Every \
                     rule that matches is listed, and the last one wins — which is why \
                     there are no demotion rules: drop below a threshold and the last rule \
                     that still matches is the one below it.",
                );
                ui.add_space(SPACE_2);

                let member = ["user", "manager", "admin"].contains(&view.role.as_str());
                let matches = [
                    view.role == "guest",
                    member,
                    member && view.points >= MANAGER_AT,
                    member && view.points >= ADMIN_AT,
                ];
                let in_force = matches.iter().rposition(|m| *m);
                let rules = [
                    (r#"{"role":"guest"} → user"#, "ONBOARDING — AFTER 5S"),
                    (r#"{"role":{"$in":["user","manager","admin"]}} → user"#, ""),
                    (
                        r#"{"role":{"$in":["user","manager","admin"]},"points":{"$gte":2}} → manager"#,
                        "CLIMB AT 2 POINTS",
                    ),
                    (
                        r#"{"role":{"$in":["user","manager","admin"]},"points":{"$gte":4}} → admin"#,
                        "CLIMB AT 4 POINTS",
                    ),
                ];
                for (i, (text, tag)) in rules.iter().enumerate() {
                    let live = in_force == Some(i);
                    let inner = egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(SPACE_3, 6.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let color = if live { TEXT_PRIMARY } else { TEXT_TERTIARY };
                                let tag_room = 150.0;
                                ui.add_sized(
                                    [ui.available_width() - tag_room, 16.0],
                                    egui::Label::new(design::mono(*text).small().color(color))
                                        .truncate(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (label, color) = if live {
                                            ("IN FORCE", OK)
                                        } else {
                                            (*tag, TEXT_TERTIARY)
                                        };
                                        if !label.is_empty() {
                                            ui.label(design::mono(label).small().color(color));
                                        }
                                    },
                                );
                            });
                        });
                    if live {
                        let r = inner.response.rect;
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(r.left(), r.top()),
                                egui::vec2(3.0, r.height()),
                            ),
                            0.0,
                            OK,
                        );
                    }
                    design::rule(ui);
                }

                // ── Earn points — the page's own section ───────────────
                if view.role != "superadmin" {
                    ui.add_space(SPACE_4);
                    ui.label(
                        egui::RichText::new("Earn points").color(TEXT_PRIMARY).strong(),
                    );
                    ui.add_space(SPACE_2);
                    ui.horizontal(|ui| {
                        ui.label(
                            design::mono(view.points.to_string())
                                .size(26.0)
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(egui::RichText::new("points").color(TEXT_SECONDARY));
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if outline_button(ui, "−1 point").clicked() {
                                    self.send(Command::Vote { delta: -1 });
                                }
                                if outline_button(ui, "+1 point").clicked() {
                                    self.send(Command::Vote { delta: 1 });
                                }
                            },
                        );
                    });
                    design::hint(
                        ui,
                        "Manager at 2 points, admin at 4. Losing points demotes you, \
                         because the rule below is the last one still matching.",
                    );
                }

                // ── Activity log ───────────────────────────────────────
                ui.add_space(SPACE_3);
                design::rule(ui);
                egui::ScrollArea::vertical()
                    .id_salt("log")
                    .stick_to_bottom(true)
                    .max_height(170.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for (line, kind) in &view.log {
                            let color = match kind {
                                LogKind::Info => TEXT_SECONDARY,
                                LogKind::Good => OK,
                                LogKind::Demote => WARN,
                                LogKind::Bad => DANGER,
                            };
                            ui.label(design::mono(line).small().color(color));
                        }
                    });
              });
            });
    }
}

/// The page's role badge: a filled pill for the superadmin, tinted pills
/// for the earned roles.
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

/// The page's outline button — quiet until hovered.
fn outline_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(TEXT_PRIMARY))
            .fill(BG_PRIMARY)
            .stroke(egui::Stroke::new(1.0_f32, BORDER_STRONG))
            .rounding(egui::Rounding::same(RADIUS_SM)),
    )
}


/// `--relay <url>` (repeatable), `--login <name>`. No relay = the
/// reference's public relays, so it pairs with the hosted page.
fn args() -> (Vec<String>, Option<String>) {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut relays = Vec::new();
    let mut login = None;
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--relay" if i + 1 < argv.len() => {
                relays.push(argv[i + 1].clone());
                i += 2;
            }
            "--login" if i + 1 < argv.len() => {
                login = Some(argv[i + 1].clone());
                i += 2;
            }
            other => {
                eprintln!("ignoring unknown argument: {other}");
                i += 1;
            }
        }
    }
    if relays.is_empty() {
        relays = Vec::new(); // empty = the published public relays (rtc: true)
    }
    (relays, login)
}

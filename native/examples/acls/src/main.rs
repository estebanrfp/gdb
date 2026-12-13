//! ACLs & Governance, native — the peer of `examples/acls.html`, built
//! ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//! Same room, same constitution, same custom role table: notes are nodes
//! whose `owner`/`collaborators` keys the Security Manager enforces —
//! create, edit, grant, revoke and delete ride `db.sm.acls.*`, promotion
//! is one signed `assignRole`, and the auto-promotion rule runs inside
//! the library ([src/ffi.rs](ffi.rs) is the whole surface).
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run
//!   cargo run -- --relay ws://127.0.0.1:8080 --login alice

mod design;
mod ffi;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use design::token::*;
use eframe::egui;
use ffi::Db;
use serde_json::{json, Value};

const DB_NAME: &str = "genosdb-acls-testbed";

/// ⚠️ TESTING ONLY — the same throwaway identities the browser page ships
/// with, so either side can log in with one click. Public phrases protect
/// nothing; never put a real one in source.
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

/// The page's `customRoles`, verbatim — the same JSON the browser passes,
/// handed to the library through the open cfg. Replaces the default table
/// WHOLESALE: a promoted `user` can also `delete`.
fn custom_roles() -> Value {
    json!({
        "superadmin": { "can": ["assignRole", "deleteAny"], "inherits": ["admin"] },
        "admin":      { "can": ["delete"],                  "inherits": ["manager"] },
        "manager":    { "can": ["publish"],                 "inherits": ["user"] },
        "user":       { "can": ["write", "link", "delete", "sync"], "inherits": ["guest"] },
        "guest":      { "can": ["read", "sync"],            "inherits": [] },
    })
}

/// The page's auto-promotion rule: a guest becomes a user after ~5 s.
fn promotion_rules() -> Value {
    json!([
        { "if": { "role": "guest" }, "offsetTimestamp": 5000, "then": { "assignRole": "user" } },
    ])
}

#[derive(Default, Clone)]
struct View {
    address: String,
    role: String,
    connected: usize,
    /// address → role, from the `user:` nodes.
    users: BTreeMap<String, String>,
    /// note id → value, every node with `type: "note"`.
    notes: BTreeMap<String, Value>,
    log: Vec<(String, LogKind)>,
}

#[derive(Clone, Copy, PartialEq)]
enum LogKind {
    Info,
    Good,
    Bad,
}

/// What the UI asks the peer thread to do. The note actions are the page's
/// buttons, one for one, riding `Room::acls_*`.
enum Command {
    LogIn { phrase: String },
    NewNote,
    SaveNote { id: String, content: String },
    Grant { id: String, address: String, permission: &'static str },
    Revoke { id: String, address: String },
    DeleteNote { id: String },
    Promote { address: String },
    LogOut,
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
        viewport: egui::ViewportBuilder::default().with_inner_size([980.0, 760.0]),
        ..Default::default()
    };

    let ui_state = shared.clone();
    eframe::run_native(
        "GenosDB — Permission as data",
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

/// One session: join as the chosen identity, keep the view fresh, run the
/// page-equivalent actions through the ACL API until log-out.
fn run_peer(relays: Vec<String>, shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    loop {
        let phrase = loop {
            let command = shared.lock().unwrap().commands.pop();
            match command {
                Some(Command::LogIn { phrase }) => break phrase,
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

        let db = match Db::open(
            DB_NAME,
            &relays,
            &phrase,
            &[SUPERADMIN],
            custom_roles(),
            promotion_rules(),
        ) {
            Ok(db) => db,
            Err(e) => {
                note(&shared, format!("could not join: {e}"), LogKind::Bad);
                ctx.request_repaint();
                continue;
            }
        };
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<String>();
        let _ = db.events_into(ev_tx);

        // The page's own TWO subscriptions, reactive through the C ABI:
        // `db.map({ query: { type: "note" } }, cb)` for the notes and
        // `db.map({ query: { role: { $exists: true } } }, cb)` for the
        // roster. The maps below are MIRRORS of those event streams.
        let (notes_tx, notes_rx) = std::sync::mpsc::channel::<serde_json::Value>();
        if let Err(e) = db.map_watch(Some(r#"{"query":{"type":"note"}}"#), notes_tx) {
            note(&shared, format!("notes watch: {e}"), LogKind::Bad);
        }
        let (roster_tx, roster_rx) = std::sync::mpsc::channel::<serde_json::Value>();
        if let Err(e) = db.map_watch(
            Some(r#"{"query":{"role":{"$exists":true}}}"#),
            roster_tx,
        ) {
            note(&shared, format!("roster watch: {e}"), LogKind::Bad);
        }
        let mut users: BTreeMap<String, String> = BTreeMap::new();
        let mut notes_mirror: BTreeMap<String, Value> = BTreeMap::new();

        {
            let mut state = shared.lock().unwrap();
            state.view.address = address.clone();
            state.view.role = if address.eq_ignore_ascii_case(SUPERADMIN) {
                "superadmin".into()
            } else {
                "guest".into()
            };
        }
        note(&shared, format!("signed in as {}", short(&address)), LogKind::Good);
        ctx.request_repaint();

        let mut tick = Instant::now() - Duration::from_secs(10);
        'session: loop {
            std::thread::sleep(Duration::from_millis(200));
            while ev_rx.try_recv().is_ok() {}

            // Both streams: per-node deltas, engine-filtered.
            let mut mirrors_dirty = false;
            while let Ok(event) = notes_rx.try_recv() {
                let Some(id) = event["id"].as_str().map(str::to_string) else { continue };
                match event["action"].as_str() {
                    Some("removed") => {
                        notes_mirror.remove(&id);
                    }
                    Some(_) => {
                        notes_mirror.insert(id, event["value"].clone());
                    }
                    None => {}
                }
                mirrors_dirty = true;
            }
            while let Ok(event) = roster_rx.try_recv() {
                let Some(addr) = event["id"].as_str().and_then(|i| i.strip_prefix("user:")) else {
                    continue;
                };
                match event["action"].as_str() {
                    Some("removed") => {
                        users.remove(addr);
                    }
                    Some(_) => {
                        let role =
                            event["value"]["role"].as_str().unwrap_or("guest").to_string();
                        users.insert(addr.to_string(), role);
                    }
                    None => {}
                }
                mirrors_dirty = true;
            }
            if mirrors_dirty {
                let mut state = shared.lock().unwrap();
                state.view.role = if address.eq_ignore_ascii_case(SUPERADMIN) {
                    "superadmin".into()
                } else {
                    users.get(&address).cloned().unwrap_or_else(|| "guest".into())
                };
                state.view.users = users.clone();
                state.view.notes = notes_mirror.clone();
                drop(state);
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
                    Command::NewNote => {
                        let mine = shared
                            .lock()
                            .unwrap()
                            .view
                            .notes
                            .values()
                            .filter(|v| owner_is(v, &address))
                            .count();
                        let value = json!({
                            "type": "note",
                            "title": format!("{}'s note #{}", first_name(&address), mine + 1),
                            "content": "Edit me…",
                        });
                        report(&shared, db.acls_set(&value, None).map(|_| "note created"));
                    }
                    Command::SaveNote { id, content } => {
                        // The page spreads the existing value; acls_set's
                        // merge does the same and strips the reserved keys.
                        report(
                            &shared,
                            db.acls_set(&json!({ "content": content }), Some(&id))
                                .map(|_| "saved"),
                        );
                    }
                    Command::Grant { id, address: target, permission } => {
                        report(&shared, db.acls_grant(&id, &target, permission).map(|_| "granted"));
                    }
                    Command::Revoke { id, address: target } => {
                        report(&shared, db.acls_revoke(&id, &target).map(|_| "revoked"));
                    }
                    Command::DeleteNote { id } => {
                        report(&shared, db.acls_delete(&id).map(|_| "note deleted"));
                    }
                    Command::Promote { address: target } => {
                        // The same call the engine makes on its own cycle —
                        // the button just does it now instead of in 4 s.
                        match db.assign_role(&target, "user") {
                            Ok(_) => note(
                                &shared,
                                format!("signed assignRole('user') → {}", short(&target)),
                                LogKind::Good,
                            ),
                            Err(e) => note(&shared, e, LogKind::Bad),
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

            // Assert our user node only while linked AND missing — the
            // roster mirror is the witness.
            if connected > 0 && !users.contains_key(&address) {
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

/// The page's `abbr_addr` — 0x1234…abcd.
fn abbr_addr(address: &str) -> String {
    if address.len() > 12 {
        format!("{}…{}", &address[..6], &address[address.len() - 4..])
    } else {
        address.to_string()
    }
}

fn report(shared: &Arc<Mutex<Shared>>, outcome: Result<&str, String>) {
    match outcome {
        Ok(message) => note(shared, message.into(), LogKind::Good),
        Err(e) => note(shared, format!("denied: {e}"), LogKind::Bad),
    }
}

fn note(shared: &Arc<Mutex<Shared>>, message: String, kind: LogKind) {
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

fn owner_is(value: &Value, address: &str) -> bool {
    value
        .get("owner")
        .and_then(Value::as_str)
        .is_some_and(|o| o.eq_ignore_ascii_case(address))
}

/// The page's `permFor`: a collaborator lookup by case-insensitive address.
fn perm_for<'a>(value: &'a Value, address: &str) -> Option<&'a str> {
    let collaborators = value.get("collaborators")?.as_object()?;
    collaborators
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(address))
        .and_then(|(_, v)| v.as_str())
}

struct App {
    shared: Arc<Mutex<Shared>>,
    /// Per-note draft content while editing (id → text).
    drafts: HashMap<String, String>,
    /// The content each draft started from: new content for the note starts
    /// the draft over, as the page repaints its editor from `note.content`.
    bases: HashMap<String, String>,
    /// The note open in the editor — the page's selected row.
    selected: Option<String>,
}

impl App {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        Self {
            shared,
            drafts: HashMap::new(),
            bases: HashMap::new(),
            selected: None,
        }
    }

    fn send(&self, command: Command) {
        self.shared.lock().unwrap().commands.push(command);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let view = self.shared.lock().unwrap().view.clone();
        if view.address.is_empty() {
            self.login_screen(ctx);
        } else {
            self.app_screen(ctx, &view);
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    /// Signed out IS a state, and the door is the only thing in it (§4.1):
    /// no standing "Sign in" button anywhere else in the chrome.
    fn login_screen(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(SPACE_6 * 2.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(420.0, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        design::card(ui, |ui| {
                            design::eyebrow(ui, "identity");
                            ui.add_space(SPACE_2);
                            ui.heading("ACLs & Governance");
                            ui.add_space(SPACE_2);
                            design::hint(
                                ui,
                                "Every identity starts as a zero-trust guest: it reads \
                                 everything and writes nothing. A superadmin's governance \
                                 engine promotes it to user, and only then do peers accept \
                                 what it signs.",
                            );
                            ui.add_space(SPACE_4);
                            design::rule(ui);
                            ui.add_space(SPACE_4);

                            for (label, phrase, addr) in DEMO {
                                ui.horizontal(|ui| {
                                    let clicked = ui
                                        .add_sized(
                                            [150.0, 30.0],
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
                        });
                        ui.add_space(SPACE_3);
                        ui.label(design::mono(format!("room {DB_NAME}")));
                    },
                );
            });
        });
    }

    fn app_screen(&mut self, ctx: &egui::Context, view: &View) {
        // ── Header ─────────────────────────────────────────────────────
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_5, SPACE_3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("ACLs").color(TEXT_PRIMARY).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if logout_icon(ui).clicked() {
                            self.send(Command::LogOut);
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
                    role_pill(ui, &view.role);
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

        // ── Sidebar: NOTES / MY NOTES / SHARED WITH ME ─────────────────
        let me = view.address.clone();
        egui::SidePanel::left("notes")
            .exact_width(260.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_PRIMARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, SPACE_4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    design::eyebrow(ui, "notes");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if outline_button(ui, "New note").clicked() {
                            self.send(Command::NewNote);
                        }
                    });
                });
                ui.add_space(SPACE_3);

                design::eyebrow(ui, "my notes");
                ui.add_space(SPACE_2);
                let mine: Vec<(String, Value)> = view
                    .notes
                    .iter()
                    .filter(|(_, v)| owner_is(v, &me))
                    .map(|(k, v)| (k.clone(), (*v).clone()))
                    .collect();
                if mine.is_empty() {
                    design::hint(ui, "Nothing yet.");
                }
                for (id, value) in &mine {
                    let can_write = view.role != "guest";
                    let tag = if can_write { "WRITE" } else { "READ" };
                    self.note_row(ui, id, value, tag);
                }
                ui.add_space(SPACE_4);

                design::eyebrow(ui, "shared with me");
                ui.add_space(SPACE_2);
                let shared: Vec<(String, Value)> = view
                    .notes
                    .iter()
                    .filter(|(_, v)| !owner_is(v, &me) && perm_for(v, &me).is_some())
                    .map(|(k, v)| (k.clone(), (*v).clone()))
                    .collect();
                if shared.is_empty() {
                    design::hint(ui, "Nothing yet.");
                }
                for (id, value) in &shared {
                    let tag = perm_for(value, &me).unwrap_or("read").to_uppercase();
                    self.note_row(ui, id, value, &tag);
                }
            });

        // ── Main: guest banner, the open note, the activity log ────────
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
                        if view.role == "guest" {
                            ui.label(
                                egui::RichText::new(
                                    "You are a zero-trust guest: you cannot write anything \
                                     yet. Keep the superadmin's window open — its engine \
                                     promotes you in about five seconds.",
                                )
                                .color(WARN),
                            );
                            ui.add_space(SPACE_4);
                        }

                        let selected = self
                            .selected
                            .clone()
                            .filter(|id| view.notes.contains_key(id));
                        match selected {
                            Some(id) => {
                                let value = view.notes.get(&id).cloned().unwrap_or_default();
                                if owner_is(&value, &me) {
                                    // Grants go to the OTHER demo member.
                                    let other = DEMO
                                        .iter()
                                        .find(|(_, _, a)| {
                                            !a.eq_ignore_ascii_case(&me)
                                                && !a.eq_ignore_ascii_case(SUPERADMIN)
                                        })
                                        .map(|(label, _, a)| {
                                            (label.split_whitespace().last().unwrap_or("Peer"), *a)
                                        });
                                    self.owned_note(ui, &id, &value, other);
                                } else {
                                    self.shared_note(ui, &id, &value, &me);
                                }
                            }
                            None => {
                                design::hint(
                                    ui,
                                    "Select a note on the left — or create one — to read, \
                                     edit, grant and revoke.",
                                );
                            }
                        }

                        // ── Activity log ───────────────────────────────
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
                                        LogKind::Bad => DANGER,
                                    };
                                    ui.label(design::mono(line).small().color(color));
                                }
                            });
                    });
            });
    }

    /// One sidebar row: title left, the effective permission right —
    /// click opens it in the editor.
    fn note_row(&mut self, ui: &mut egui::Ui, id: &str, value: &Value, tag: &str) {
        let title = value.get("title").and_then(Value::as_str).unwrap_or("Untitled");
        let selected = self.selected.as_deref() == Some(id);
        let row = egui::Frame::none()
            .fill(if selected { BG_TERTIARY } else { BG_PRIMARY })
            .rounding(egui::Rounding::same(RADIUS_SM))
            .inner_margin(egui::Margin::symmetric(SPACE_3, SPACE_2));
        let inner = row.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).color(TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(design::mono(tag).small().color(TEXT_TERTIARY));
                });
            });
        });
        let response = inner
            .response
            .interact(egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            self.selected = Some(id.to_string());
        }
        if selected {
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

    /// The note's draft, started over whenever new content arrives for it.
    fn draft(&mut self, id: &str, content: &str) -> &mut String {
        let stale = self.bases.get(id).map(String::as_str) != Some(content);
        if stale {
            self.bases.insert(id.to_string(), content.to_string());
        }
        let draft = self.drafts.entry(id.to_string()).or_insert_with(|| content.to_string());
        if stale {
            *draft = content.to_string();
        }
        draft
    }

    fn owned_note(&mut self, ui: &mut egui::Ui, id: &str, value: &Value, other: Option<(&str, &str)>) {
        let title = value.get("title").and_then(Value::as_str).unwrap_or("Untitled");
        let content = value.get("content").and_then(Value::as_str).unwrap_or("");
        design::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).strong().color(TEXT_PRIMARY));
                ui.label(design::mono(id.chars().take(8).collect::<String>()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Who else can see this, in the same grammar the role tag
                    // uses — colour carries the meaning, nothing is filled.
                    if let Some((label, addr)) = other {
                        let (text, color) = match perm_for(value, addr) {
                            Some(perm) => (format!("{label} · {perm}"), OK),
                            None => (format!("{label} · no access"), TEXT_TERTIARY),
                        };
                        ui.label(egui::RichText::new(text).small().color(color));
                    }
                });
            });
            ui.add_space(SPACE_2);
            let draft = self.draft(id, content);
            ui.add(
                egui::TextEdit::multiline(draft)
                    .desired_width(f32::INFINITY)
                    .desired_rows(3),
            );
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                if design::primary_button(ui, "Save").clicked() {
                    self.send(Command::SaveNote {
                        id: id.to_string(),
                        content: self.drafts.get(id).cloned().unwrap_or_default(),
                    });
                }
                if let Some((label, addr)) = other {
                    ui.add_space(SPACE_3);
                    ui.label(
                        egui::RichText::new(format!("grant {label}"))
                            .small()
                            .color(TEXT_TERTIARY),
                    );
                    for perm in ["read", "write", "delete"] {
                        if ui.small_button(perm).clicked() {
                            self.send(Command::Grant {
                                id: id.to_string(),
                                address: addr.to_string(),
                                permission: perm,
                            });
                        }
                    }
                    if ui.small_button("revoke").clicked() {
                        self.send(Command::Revoke {
                            id: id.to_string(),
                            address: addr.to_string(),
                        });
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // §5.2: destructive is a --danger OUTLINE, never filled.
                    if design::danger_button(ui, "Delete").clicked() {
                        self.send(Command::DeleteNote { id: id.to_string() });
                        self.drafts.remove(id);
                    }
                });
            });
        });
    }

    fn shared_note(&mut self, ui: &mut egui::Ui, id: &str, value: &Value, me: &str) {
        let title = value.get("title").and_then(Value::as_str).unwrap_or("Untitled");
        let content = value.get("content").and_then(Value::as_str).unwrap_or("");
        let owner = value.get("owner").and_then(Value::as_str).unwrap_or("?");
        let perm = perm_for(value, me).unwrap_or("read");
        let can_write = perm == "write" || perm == "delete";
        design::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).strong().color(TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("your access · {perm}"))
                            .small()
                            .color(if can_write { OK } else { TEXT_TERTIARY }),
                    );
                    ui.label(design::mono(abbr_addr(owner)));
                    ui.label(
                        egui::RichText::new(format!("from {}", first_name(owner)))
                            .small()
                            .color(TEXT_SECONDARY),
                    );
                });
            });
            ui.add_space(SPACE_2);
            if can_write {
                let draft = self.draft(id, content);
                ui.text_edit_multiline(draft);
            } else {
                ui.label(content);
            }
            ui.add_space(SPACE_2);
            ui.horizontal(|ui| {
                if can_write && design::primary_button(ui, "Save").clicked() {
                    self.send(Command::SaveNote {
                        id: id.to_string(),
                        content: self.drafts.get(id).cloned().unwrap_or_default(),
                    });
                }
                if perm == "delete" {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if design::danger_button(ui, "Delete").clicked() {
                            self.send(Command::DeleteNote { id: id.to_string() });
                            self.drafts.remove(id);
                        }
                    });
                }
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

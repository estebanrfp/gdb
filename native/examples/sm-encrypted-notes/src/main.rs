//! Encrypted notes, native — the peer of `examples/sm-encrypted-notes.html`,
//! built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//! Public titles, private bodies: a note is a plain node — `title` and
//! `owner` readable by every peer — whose `secret` field is an AES-GCM
//! envelope only the owner's key opens. The bottom panel shows WHAT EVERY
//! PEER STORES: the ciphertext, straight from `db.map`, no key needed
//! ([src/ffi.rs](ffi.rs) is the whole surface).
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run
//!   cargo run -- --relay ws://127.0.0.1:8080 --login superadmin

mod design;
mod ffi;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use design::token::*;
use eframe::egui;
use ffi::Db;
use serde_json::{json, Value};

const DB_NAME: &str = "genosdb-encrypted-notes";
/// The page's constitution — writes verify against it in every world.
const SUPERADMIN: &str = "0xbfDe0eCEC5332Fd86D2570085571D6051Df098dA";

/// ⚠️ TESTING ONLY — the same throwaway identities the browser pages ship
/// with. Public phrases protect nothing; never put a real one in source.
const DEMO: [(&str, &str); 3] = [
    (
        "Superadmin",
        "panic now afford carbon donate lecture drift excite collect essay stuff prosper",
    ),
    (
        "Alice",
        "prosper fossil kitten crisp view spread jeans shield prosper myself awake usage",
    ),
    (
        "Bob",
        "salmon grant recall neutral banner glow pluck divert cactus theory rally ship captain shaft cactus",
    ),
];

#[derive(Default, Clone)]
struct NoteRow {
    title: String,
    owner: String,
    secret: Value,
    /// The whole node value — edits spread it (`{ ...note, title, secret }`,
    /// the page's own saveEdit), so fields like `type` and `created` survive.
    raw: Value,
}

#[derive(Default, Clone)]
struct View {
    address: String,
    connected: usize,
    /// id → the public node (title, owner, ciphertext secret).
    notes: BTreeMap<String, NoteRow>,
    /// The open note's decrypted body, tagged with its id — None while
    /// sealed/foreign. The tag kills the race where a stale body from the
    /// previous note lands in the next one's editor.
    open_body: Option<(String, String)>,
    status: String,
}

enum Command {
    LogIn { phrase: String },
    New { title: String },
    Save { id: String, title: String, body: String },
    Open { id: String },
    Delete { id: String },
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
        if let Some((_, phrase)) = DEMO
            .iter()
            .find(|(label, _)| label.to_lowercase().contains(&name.to_lowercase()))
        {
            shared.lock().unwrap().commands.push(Command::LogIn {
                phrase: (*phrase).to_string(),
            });
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([980.0, 720.0]),
        ..Default::default()
    };

    let ui_state = shared.clone();
    eframe::run_native(
        "GenosDB — Encrypted notes (what peers actually hold)",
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
                set_status(&shared, &ctx, format!("that phrase is not valid: {e}"));
                continue;
            }
        };
        let db = match Db::open(DB_NAME, &relays, &phrase, &[SUPERADMIN]) {
            Ok(db) => db,
            Err(e) => {
                set_status(&shared, &ctx, format!("could not join: {e}"));
                continue;
            }
        };
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<String>();
        let _ = db.events_into(ev_tx);

        // The page's own subscription, reactive through the C ABI:
        // `db.map({ query: { type: "note" }, field: "created", order:
        // "desc" }, callback)` — the list below is a MIRROR of its events;
        // every peer's edit lands here the moment the engine applies it.
        let (watch_tx, watch_rx) = std::sync::mpsc::channel::<serde_json::Value>();
        if let Err(e) = db.map_watch(
            Some(r#"{"query":{"type":"note"},"field":"created","order":"desc"}"#),
            watch_tx,
        ) {
            eprintln!("map watch: {e}");
        }
        let mut notes_mirror: BTreeMap<String, NoteRow> = BTreeMap::new();
        {
            let mut s = shared.lock().unwrap();
            s.view.address = address.clone();
            s.view.status = format!("signed in as {}", abbr_addr(&address));
        }
        ctx.request_repaint();

        let mut tick = Instant::now() - Duration::from_secs(10);
        loop {
            std::thread::sleep(Duration::from_millis(200));
            while ev_rx.try_recv().is_ok() {}

            // The notes stream: per-node deltas, engine-filtered by the
            // page's own query. The pair contract holds — the whole raw
            // node rides each event, so spread-saves stay honest.
            let mut mirror_dirty = false;
            while let Ok(event) = watch_rx.try_recv() {
                let Some(id) = event["id"].as_str().map(str::to_string) else { continue };
                match event["action"].as_str() {
                    Some("removed") => {
                        notes_mirror.remove(&id);
                        mirror_dirty = true;
                    }
                    Some(_) => {
                        let value = event["value"].clone();
                        let (Some(title), Some(owner)) = (
                            value.get("title").and_then(Value::as_str),
                            value.get("owner").and_then(Value::as_str),
                        ) else {
                            continue;
                        };
                        if value.get("secret").is_none() {
                            continue;
                        }
                        notes_mirror.insert(
                            id,
                            NoteRow {
                                title: title.to_string(),
                                owner: owner.to_string(),
                                secret: value.get("secret").cloned().unwrap_or_default(),
                                raw: value.clone(),
                            },
                        );
                        mirror_dirty = true;
                    }
                    None => {}
                }
            }
            if mirror_dirty {
                let mut s = shared.lock().unwrap();
                s.view.notes = notes_mirror.clone();
                drop(s);
                ctx.request_repaint();
            }

            let pending: Vec<Command> = {
                let mut s = shared.lock().unwrap();
                std::mem::take(&mut s.commands)
            };
            for command in pending {
                match command {
                    Command::New { title } => {
                        // The page's shape, verbatim: public title + owner,
                        // sealed (empty) body.
                        match db.sm_encrypt(&json!({ "content": "" })) {
                            Ok(secret) => {
                                let created = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|d| d.as_millis() as u64)
                                    .unwrap_or(0);
                                db.put(
                                    &json!({
                                        "type": "note",
                                        "title": if title.is_empty() { "Untitled".into() } else { title },
                                        "owner": address,
                                        "created": created,
                                        "secret": secret,
                                    }),
                                    None,
                                );
                                set_status(&shared, &ctx, "note created".into());
                            }
                            Err(e) => set_status(&shared, &ctx, format!("encrypt failed: {e}")),
                        }
                    }
                    Command::Save { id, title, body } => {
                        let existing = shared
                            .lock()
                            .unwrap()
                            .view
                            .notes
                            .get(&id)
                            .cloned()
                            .unwrap_or_default();
                        match db.sm_encrypt(&json!({ "content": body })) {
                            Ok(secret) => {
                                let title = if title.trim().is_empty() {
                                    existing.title.clone()
                                } else {
                                    title
                                };
                                // `{ ...note, title, secret }` — the page's
                                // saveEdit: every other field survives.
                                let mut next = if existing.raw.is_object() {
                                    existing.raw.clone()
                                } else {
                                    json!({ "type": "note", "owner": existing.owner })
                                };
                                next["title"] = json!(title);
                                next["secret"] = json!(secret);
                                db.put(&next, Some(&id));
                                // Tell the editor the save landed — and the
                                // sidebar the new title — or the debounce
                                // re-saves forever against a stale body.
                                let mut s = shared.lock().unwrap();
                                s.view.open_body = Some((id.clone(), body));
                                if let Some(row) = s.view.notes.get_mut(&id) {
                                    row.title = title;
                                }
                                drop(s);
                                set_status(&shared, &ctx, "encrypted and saved".into());
                            }
                            Err(e) => set_status(&shared, &ctx, format!("encrypt failed: {e}")),
                        }
                    }
                    Command::Open { id } => {
                        let note = shared.lock().unwrap().view.notes.get(&id).cloned();
                        let body = note.and_then(|n| db.sm_decrypt(&n.secret)).map(|plain| {
                            plain
                                .get("content")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        });
                        // None = sealed: someone else's secret, shown as such.
                        shared.lock().unwrap().view.open_body = body.map(|b| (id.clone(), b));
                    }
                    Command::Delete { id } => match db.remove(&id) {
                        Ok(()) => set_status(&shared, &ctx, "note deleted".into()),
                        Err(e) => set_status(&shared, &ctx, format!("delete failed: {e}")),
                    },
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
            let mut s = shared.lock().unwrap();
            if s.view.connected != connected {
                s.view.connected = connected;
                drop(s);
                ctx.request_repaint();
            }
        }
    }
}

fn set_status(shared: &Arc<Mutex<Shared>>, ctx: &egui::Context, status: String) {
    eprintln!("[notes] {status}");
    shared.lock().unwrap().view.status = status;
    ctx.request_repaint();
}

fn abbr_addr(address: &str) -> String {
    if address.len() > 12 {
        format!("{}…{}", &address[..6], &address[address.len() - 4..])
    } else {
        address.to_string()
    }
}

/// The page's search magnifier, painted.
fn magnifier(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
    let stroke = egui::Stroke::new(1.5_f32, TEXT_TERTIARY);
    let painter = ui.painter();
    let c = rect.center() - egui::vec2(1.5, 1.5);
    painter.circle_stroke(c, 5.0, stroke);
    painter.line_segment([c + egui::vec2(3.6, 3.6), rect.max - egui::vec2(2.0, 2.0)], stroke);
}

/// The page's logout icon, painted — no font glyph, no tofu.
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

struct App {
    shared: Arc<Mutex<Shared>>,
    selected: Option<String>,
    search: String,
    draft_title: String,
    draft_body: String,
    body_loaded_for: Option<String>,
    /// Debounce clock for save-as-you-type.
    last_edit: Option<Instant>,
}

impl App {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        Self {
            shared,
            selected: None,
            search: String::new(),
            draft_title: String::new(),
            draft_body: String::new(),
            body_loaded_for: None,
            last_edit: None,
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
            self.login_screen(ctx, &view);
        } else {
            self.app_screen(ctx, &view);
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    fn login_screen(&mut self, ctx: &egui::Context, view: &View) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(SPACE_6 * 2.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(460.0, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        design::card(ui, |ui| {
                            design::eyebrow(ui, "encrypted notes");
                            ui.add_space(SPACE_2);
                            ui.heading("Public titles, private bodies");
                            ui.add_space(SPACE_2);
                            design::hint(
                                ui,
                                "Every peer stores every note — and only the owner's \
                                 twelve words open a body. Sign in as any demo identity \
                                 and compare with the page.",
                            );
                            ui.add_space(SPACE_3);
                            for (label, phrase) in DEMO {
                                if design::primary_button(ui, label).clicked() {
                                    self.send(Command::LogIn {
                                        phrase: phrase.to_string(),
                                    });
                                }
                                ui.add_space(4.0);
                            }
                            if !view.status.is_empty() {
                                ui.add_space(SPACE_2);
                                design::hint(ui, &view.status);
                            }
                        });
                    },
                );
            });
        });
    }

    fn app_screen(&mut self, ctx: &egui::Context, view: &View) {
        let me = view.address.clone();

        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_5, SPACE_3)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(
                        egui::RichText::new("Encrypted notes").color(TEXT_PRIMARY).strong(),
                    );
                    ui.label(
                        egui::RichText::new("· public titles, private bodies")
                            .color(TEXT_TERTIARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if logout_icon(ui).clicked() {
                            let mut s = self.shared.lock().unwrap();
                            s.view = View::default();
                            drop(s);
                            self.selected = None;
                            self.body_loaded_for = None;
                        }
                        ui.label(design::mono(abbr_addr(&me)).color(TEXT_SECONDARY));
                    });
                });
            });

        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_5, SPACE_2)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("YOURS").small().strong().color(OK));
                    ui.label(design::mono(abbr_addr(&me)).color(TEXT_SECONDARY));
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

        egui::SidePanel::left("list")
            .exact_width(260.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_PRIMARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, SPACE_4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    magnifier(ui);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Search titles…")
                            .frame(false)
                            .desired_width(ui.available_width() - 34.0),
                    );
                    if ui
                        .add(egui::Button::new(egui::RichText::new("+").strong()))
                        .on_hover_text("New note")
                        .clicked()
                    {
                        self.send(Command::New {
                            title: self.search.trim().to_string(),
                        });
                        self.search.clear();
                    }
                });
                ui.add_space(SPACE_2);
                design::rule(ui);
                ui.add_space(SPACE_2);

                let filter = self.search.to_lowercase();
                for (id, note) in &view.notes {
                    if !filter.is_empty() && !note.title.to_lowercase().contains(&filter) {
                        continue;
                    }
                    let selected = self.selected.as_deref() == Some(id);
                    let mine = note.owner.eq_ignore_ascii_case(&me);
                    let row = egui::Frame::none()
                        .fill(if selected { BG_TERTIARY } else { BG_PRIMARY })
                        .inner_margin(egui::Margin::symmetric(SPACE_3, SPACE_3));
                    let inner = row.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(&note.title).strong().color(TEXT_PRIMARY),
                            );
                            ui.label(
                                egui::RichText::new(if mine {
                                    "yours".to_string()
                                } else {
                                    format!("sealed · {}", abbr_addr(&note.owner))
                                })
                                .small()
                                .color(if mine { TEXT_SECONDARY } else { TEXT_TERTIARY }),
                            );
                        });
                    });
                    let response = inner
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        self.selected = Some(id.clone());
                        self.body_loaded_for = None;
                        self.send(Command::Open { id: id.clone() });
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
                    design::rule(ui);
                }
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_PRIMARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_6, SPACE_5)),
            )
            .show(ctx, |ui| {
                let selected = self
                    .selected
                    .clone()
                    .filter(|id| view.notes.contains_key(id));
                let Some(id) = selected else {
                    design::hint(ui, "Select a note — or create one with +.");
                    return;
                };
                let note = view.notes.get(&id).cloned().unwrap_or_default();
                let mine = note.owner.eq_ignore_ascii_case(&me);

                ui.horizontal(|ui| {
                    if mine {
                        if self.body_loaded_for.as_deref() != Some(&id) {
                            self.draft_title = note.title.clone();
                        }
                        let title_edit = ui.add(
                            egui::TextEdit::singleline(&mut self.draft_title)
                                .frame(false)
                                .font(egui::FontId::proportional(26.0))
                                .text_color(TEXT_PRIMARY)
                                .desired_width(ui.available_width() - 90.0),
                        );
                        if title_edit.changed() {
                            self.last_edit = Some(Instant::now());
                        }
                    } else {
                        ui.heading(
                            egui::RichText::new(&note.title)
                                .size(26.0)
                                .color(TEXT_PRIMARY)
                                .strong(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if mine && design::danger_button(ui, "Delete").clicked() {
                            self.send(Command::Delete { id: id.clone() });
                            self.selected = None;
                        }
                    });
                });
                design::rule(ui);
                ui.add_space(SPACE_2);

                // ── WHAT EVERY PEER STORES — anchored at the bottom ────
                egui::TopBottomPanel::bottom("cipher")
                    .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(0.0, SPACE_3)))
                    .show_inside(ui, |ui| {
                        ui.horizontal(|ui| {
                            design::eyebrow(ui, "what every peer stores");
                            ui.label(
                                egui::RichText::new("· db.map, no key needed")
                                    .small()
                                    .color(TEXT_TERTIARY),
                            );
                        });
                        ui.add_space(SPACE_2);
                        ui.label(design::mono(&id).color(TEXT_SECONDARY));
                        ui.add_space(2.0);
                        let cipher = note
                            .secret
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| note.secret.to_string());
                        egui::ScrollArea::vertical()
                            .id_salt("cipher-scroll")
                            .max_height(110.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(design::mono(cipher).small().color(VIOLET))
                                        .wrap(),
                                );
                            });
                    });

                match (&view.open_body, mine) {
                    (Some((body_id, body)), true) if *body_id == id => {
                        if self.body_loaded_for.as_deref() != Some(&id) {
                            self.draft_body = body.clone();
                            self.body_loaded_for = Some(id.clone());
                        }
                        // The page edits inline and saves as you type —
                        // frameless field, debounced save, plus one on blur.
                        let response = ui.add(
                            egui::TextEdit::multiline(&mut self.draft_body)
                                .frame(false)
                                .desired_width(f32::INFINITY)
                                .desired_rows(8),
                        );
                        if response.changed() {
                            self.last_edit = Some(Instant::now());
                        }
                        let debounced = self
                            .last_edit
                            .is_some_and(|t| t.elapsed() > Duration::from_millis(800));
                        let dirty =
                            self.draft_body != *body || self.draft_title != note.title;
                        if (debounced || response.lost_focus()) && dirty {
                            self.last_edit = None;
                            self.send(Command::Save {
                                id: id.clone(),
                                title: self.draft_title.clone(),
                                body: self.draft_body.clone(),
                            });
                        }
                    }
                    _ => {
                        design::hint(
                            ui,
                            "Sealed — this body belongs to its owner. Every peer \
                             stores it; only the owner's key opens it.",
                        );
                    }
                }
            });
    }
}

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
                eprintln!("[notes] ignoring argument {other}");
                i += 1;
            }
        }
    }
    (relays, login)
}

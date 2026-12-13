//! Passkeys, native — the peer of `examples/webauthn.html`, built ONLY on
//! the public artifact: libgenosdb + include/genosdb.h.
//!
//! The same identity lifecycle as the page: create an identity, save its
//! twelve words, protect it on this device, come back later and unlock
//! it, or recover it anywhere from the phrase. The identity is
//! wire-identical — the same words produce the same account here and in
//! the browser, so an identity created in this window signs in on the
//! page and vice versa.
//!
//! What protects the key here is NOT WebAuthn: it is the OS credential
//! store (Keychain / Secret Service), behind Touch ID on a Mac that has
//! one. The UI says so rather than
//! borrowing a name that would misdescribe it — same guarantee, reached
//! the way a native app can actually reach it.
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run

mod design;
mod ffi;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use design::token::*;
use eframe::egui;
use ffi::Db;

const DB_NAME: &str = "genosdb-webauthn-demo";
/// One stored identity per device, exactly like the page's passkey slot.
const VAULT_SERVICE: &str = "genosdb-webauthn-example";
const VAULT_ACCOUNT: &str = "identity";

/// ⚠️ TESTING ONLY — the page's demo superadmin, same phrase, same address.
const SUPERADMIN_PHRASE: &str =
    "panic now afford carbon donate lecture drift excite collect essay stuff prosper";
const SUPERADMIN: &str = "0xbfDe0eCEC5332Fd86D2570085571D6051Df098dA";

fn abbr_addr(address: &str) -> String {
    if address.len() > 12 {
        format!("{}…{}", &address[..6], &address[address.len() - 4..])
    } else {
        address.to_string()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Info,
    Ok,
    Error,
}

#[derive(Default, Clone)]
struct View {
    /// Empty while signed out.
    address: String,
    /// The freshly generated phrase, shown ONCE — the onboarding state.
    onboarding_phrase: Option<String>,
    /// An identity is stored on this device.
    stored: bool,
    /// The session's identity is the one the vault holds.
    protected: bool,
    /// "unlocked by vault" | "unlocked by mnemonic".
    auth_method: String,
    connected: usize,
    message: Option<(String, Tone)>,
}

enum Command {
    Generate,
    LoginMnemonic(String),
    LoginVault,
    LoginDemo,
    Protect,
    LogOut,
}

#[derive(Default)]
struct Shared {
    view: View,
    commands: Vec<Command>,
}

fn say(shared: &Arc<Mutex<Shared>>, message: impl Into<String>, tone: Tone) {
    shared.lock().unwrap().view.message = Some((message.into(), tone));
}

fn main() -> eframe::Result<()> {
    let relays: Vec<String> = {
        let mut relays = Vec::new();
        let mut argv = std::env::args().skip(1);
        while let Some(arg) = argv.next() {
            if arg == "--relay" {
                relays.extend(argv.next());
            }
        }
        relays
    };
    let shared = Arc::new(Mutex::new(Shared::default()));
    shared.lock().unwrap().view.stored = ffi::vault_status(VAULT_SERVICE, VAULT_ACCOUNT);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([760.0, 640.0]),
        ..Default::default()
    };

    let ui_state = shared.clone();
    eframe::run_native(
        "GenosDB — Passkeys (native vault)",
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

/// The lifecycle thread: mint or unlock identities at the door, hold the
/// session's handle while signed in.
fn run_peer(relays: Vec<String>, shared: Arc<Mutex<Shared>>, ctx: egui::Context) {
    loop {
        // ── The door ──
        let (phrase_or_key, method) = loop {
            let command = shared.lock().unwrap().commands.pop();
            match command {
                Some(Command::Generate) => {
                    match ffi::generate() {
                        Ok((phrase, _)) => {
                            let mut state = shared.lock().unwrap();
                            state.view.onboarding_phrase = Some(phrase);
                            state.view.message = Some((
                                "Identity generated — save the phrase before you leave".into(),
                                Tone::Ok,
                            ));
                        }
                        Err(e) => say(&shared, format!("Could not generate: {e}"), Tone::Error),
                    }
                    ctx.request_repaint();
                }
                Some(Command::Protect) => {
                    // Onboarding-time protect: store the fresh phrase, then
                    // keep onboarding — signing in is still the reader's move.
                    let phrase = shared.lock().unwrap().view.onboarding_phrase.clone();
                    let Some(phrase) = phrase else { continue };
                    match ffi::vault_protect(VAULT_SERVICE, VAULT_ACCOUNT, &phrase) {
                        Ok(()) => {
                            let mut state = shared.lock().unwrap();
                            state.view.stored = true;
                            state.view.message = Some((
                                "Stored in the OS vault — this device can unlock the identity now"
                                    .into(),
                                Tone::Ok,
                            ));
                        }
                        Err(e) => say(&shared, format!("Could not store: {e}"), Tone::Error),
                    }
                    ctx.request_repaint();
                }
                Some(Command::LoginMnemonic(phrase)) => {
                    let phrase = phrase.trim().to_string();
                    if phrase.is_empty() {
                        say(&shared, "Paste a mnemonic phrase first", Tone::Error);
                        ctx.request_repaint();
                        continue;
                    }
                    match ffi::sm_address(&phrase) {
                        Ok(_) => break (phrase, "unlocked by mnemonic"),
                        Err(_) => {
                            say(&shared, "That mnemonic is not valid", Tone::Error);
                            ctx.request_repaint();
                        }
                    }
                }
                Some(Command::LoginVault) => {
                    match ffi::vault_unlock(
                        VAULT_SERVICE,
                        VAULT_ACCOUNT,
                        "Unlock your GenosDB identity",
                    ) {
                        Ok((_, private_key)) => break (private_key, "unlocked by vault"),
                        Err(e) => {
                            say(&shared, format!("Could not unlock: {e}"), Tone::Error);
                            ctx.request_repaint();
                        }
                    }
                }
                Some(Command::LoginDemo) => {
                    break (SUPERADMIN_PHRASE.to_string(), "unlocked by mnemonic")
                }
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(150)),
            }
        };

        let address = match ffi::sm_address(&phrase_or_key) {
            Ok(address) => address,
            Err(e) => {
                say(&shared, format!("invalid identity: {e}"), Tone::Error);
                ctx.request_repaint();
                continue;
            }
        };

        let db = match Db::open(DB_NAME, &relays, &phrase_or_key, &[SUPERADMIN]) {
            Ok(db) => db,
            Err(e) => {
                say(&shared, format!("could not join: {e}"), Tone::Error);
                ctx.request_repaint();
                continue;
            }
        };

        // "Protected" is a fact about THIS session's identity. Probing the
        // vault to compare addresses would fire the biometric prompt out of
        // nowhere, so the honest cheap answer is the method itself: a vault
        // unlock proves it; a mnemonic login shows "no" until Protect.
        let protected = method == "unlocked by vault";

        {
            let mut state = shared.lock().unwrap();
            state.view.address = address.clone();
            state.view.onboarding_phrase = None;
            state.view.protected = protected;
            state.view.stored = ffi::vault_status(VAULT_SERVICE, VAULT_ACCOUNT);
            state.view.auth_method = method.into();
            state.view.message = None;
        }
        ctx.request_repaint();

        // ── The session ──
        'session: loop {
            std::thread::sleep(Duration::from_millis(400));
            let pending: Vec<Command> = {
                let mut state = shared.lock().unwrap();
                std::mem::take(&mut state.commands)
            };
            for command in pending {
                match command {
                    Command::LogOut => {
                        let mut state = shared.lock().unwrap();
                        let stored = state.view.stored;
                        state.view = View {
                            stored,
                            ..Default::default()
                        };
                        drop(state);
                        ctx.request_repaint();
                        break 'session;
                    }
                    Command::Protect => {
                        match ffi::vault_protect(VAULT_SERVICE, VAULT_ACCOUNT, &phrase_or_key) {
                            Ok(()) => {
                                let mut state = shared.lock().unwrap();
                                state.view.protected = true;
                                state.view.stored = true;
                                state.view.message = Some((
                                    "Stored in the OS vault — this device can unlock the \
                                     identity now"
                                        .into(),
                                    Tone::Ok,
                                ));
                            }
                            Err(e) => {
                                say(&shared, format!("Could not store: {e}"), Tone::Error)
                            }
                        }
                        ctx.request_repaint();
                    }
                    _ => {}
                }
            }
            let connected = db.connected_peers().max(0) as usize;
            let mut state = shared.lock().unwrap();
            if state.view.connected != connected {
                state.view.connected = connected;
                drop(state);
                ctx.request_repaint();
            }
        }
    }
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
    view: View,
    mnemonic_draft: String,
}

impl App {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        Self {
            shared,
            view: View::default(),
            mnemonic_draft: String::new(),
        }
    }

    fn send(&self, command: Command) {
        self.shared.lock().unwrap().commands.push(command);
    }

    fn message_line(&self, ui: &mut egui::Ui) {
        if let Some((text, tone)) = &self.view.message {
            let color = match tone {
                Tone::Ok => OK,
                Tone::Error => DANGER,
                Tone::Info => TEXT_SECONDARY,
            };
            ui.label(egui::RichText::new(text).small().color(color));
        }
    }

    /// The door — the page's mandatory "Passkeys" dialog.
    fn login_screen(&mut self, ctx: &egui::Context) {
        let onboarding = self.view.onboarding_phrase.clone();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(SPACE_6 * 2.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(520.0, 0.0),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        design::card(ui, |ui| {
                            ui.heading("Passkeys");
                            design::hint(
                                ui,
                                "A mnemonic identity, unlocked by your device — natively, \
                                 the OS vault plays the passkey's part.",
                            );
                            ui.add_space(SPACE_3);

                            match &onboarding {
                                Some(phrase) => {
                                    // The phrase, shown once, read-only.
                                    let mut shown = phrase.clone();
                                    ui.add(
                                        egui::TextEdit::multiline(&mut shown)
                                            .desired_rows(2)
                                            .desired_width(f32::INFINITY)
                                            .font(egui::TextStyle::Monospace)
                                            .interactive(false),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            "Save this phrase. There is no reset.",
                                        )
                                        .small()
                                        .strong()
                                        .color(WARN),
                                    );
                                    ui.add_space(SPACE_2);
                                    ui.horizontal(|ui| {
                                        if design::primary_button(
                                            ui,
                                            "Protect with the OS vault",
                                        )
                                        .clicked()
                                        {
                                            self.send(Command::Protect);
                                        }
                                        if design::primary_button(ui, "Sign in").clicked() {
                                            self.send(Command::LoginMnemonic(phrase.clone()));
                                        }
                                        if ui.button("Copy phrase").clicked() {
                                            ctx.copy_text(phrase.clone());
                                        }
                                    });
                                }
                                None => {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.mnemonic_draft)
                                            .hint_text(egui::RichText::new(
                                                "Enter your 12-word mnemonic phrase to log in \
                                                 or recover…",
                                            ).color(TEXT_TERTIARY))
                                            .desired_rows(2)
                                            .desired_width(f32::INFINITY)
                                            .font(egui::TextStyle::Monospace),
                                    );
                                    ui.add_space(SPACE_2);
                                    ui.horizontal_wrapped(|ui| {
                                        if design::primary_button(ui, "Generate new identity")
                                            .clicked()
                                        {
                                            self.send(Command::Generate);
                                        }
                                        if design::primary_button(ui, "Login with mnemonic")
                                            .clicked()
                                        {
                                            self.send(Command::LoginMnemonic(
                                                self.mnemonic_draft.clone(),
                                            ));
                                        }
                                        if self.view.stored
                                            && ui.button("Login with vault").clicked()
                                        {
                                            self.send(Command::LoginVault);
                                        }
                                        if ui.button("Superadmin (demo)").clicked() {
                                            self.send(Command::LoginDemo);
                                        }
                                    });
                                }
                            }

                            ui.add_space(SPACE_2);
                            self.message_line(ui);
                        });
                        ui.add_space(SPACE_3);
                        ui.label(design::mono(format!("room {DB_NAME}")));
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

        // ── Topbar ──
        egui::TopBottomPanel::top("topbar")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(egui::RichText::new("Passkeys").color(TEXT_PRIMARY));
                    ui.label(
                        egui::RichText::new("· native vault")
                            .small()
                            .color(TEXT_TERTIARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if logout_icon(ui).clicked() {
                            self.send(Command::LogOut);
                        }
                        let addr = ui
                            .button(design::mono(abbr_addr(&self.view.address)))
                            .on_hover_text("Copy your full address");
                        if addr.clicked() {
                            ctx.copy_text(self.view.address.clone());
                        }
                    });
                });
            });

        // ── Statusbar ──
        egui::TopBottomPanel::bottom("statusbar")
            .frame(
                egui::Frame::none()
                    .fill(BG_SECONDARY)
                    .inner_margin(egui::Margin::symmetric(SPACE_4, 7.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&self.view.auth_method)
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
                        ui.label(
                            egui::RichText::new(format!("libgenosdb {}", ffi::version()))
                                .small()
                                .color(TEXT_TERTIARY),
                        );
                    });
                });
            });

        // ── The identity ──
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_PRIMARY)
                    .inner_margin(egui::Margin::same(SPACE_6)),
            )
            .show(ctx, |ui| {
                ui.heading(egui::RichText::new("You are signed in").color(TEXT_PRIMARY));
                design::hint(
                    ui,
                    "This address signs every write you make. It was derived from your \
                     phrase — no server issued it, and no server can revoke it.",
                );
                ui.add_space(SPACE_4);

                design::card(ui, |ui| {
                    ui.label(
                        egui::RichText::new(&self.view.address)
                            .monospace()
                            .size(15.0)
                            .color(TEXT_PRIMARY),
                    );
                });
                ui.add_space(SPACE_4);

                let fact = |ui: &mut egui::Ui, label: &str, yes: bool| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(label).color(TEXT_SECONDARY));
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    egui::RichText::new(if yes { "yes" } else { "no" })
                                        .strong()
                                        .color(if yes { OK } else { TEXT_TERTIARY }),
                                );
                            },
                        );
                    });
                    design::rule(ui);
                };
                fact(ui, "Protected by the OS vault", self.view.protected);
                fact(ui, "Identity stored on this device", self.view.stored);
                ui.add_space(SPACE_4);

                if !self.view.protected {
                    if design::primary_button(ui, "Protect this identity with the OS vault")
                        .clicked()
                    {
                        self.send(Command::Protect);
                    }
                    design::hint(
                        ui,
                        "Stores the key in the OS credential store, behind the machine's \
                         biometric gate where one exists — then \"Login with vault\" unlocks \
                         it without typing the phrase again.",
                    );
                }
                ui.add_space(SPACE_2);
                self.message_line(ui);
            });
    }
}

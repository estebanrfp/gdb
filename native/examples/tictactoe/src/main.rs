//! Tic Tac Toe — the native peer of `examples/tictactoc.html`.
//!
//! The odd one out among these examples: **it never writes to the graph.**
//! A match is not state worth persisting — it is a conversation between two
//! peers that ends when they stop playing. So the whole game rides one
//! ephemeral room channel, `gamesync`, carrying three kinds of message:
//!
//!   · `role`  — "I took X", so the other side becomes O
//!   · `state` — board, turn and winner after a move
//!   · `reset` — start again, on both boards
//!
//! Which makes it the smallest possible showing of the other half of
//! GenosDB: `db.room.channel(name)` is a peer-to-peer data channel with no
//! server in the middle, usable on its own, with the database sitting this
//! one out entirely. A late joiner is caught up by the `peer:join` handler
//! re-broadcasting the board, exactly as the page does (the block editor
//! addresses its newcomer alone, with `gdb_channel_send_to`).
//!
//! Built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run --release -- --relay ws://127.0.0.1:8080

mod ffi;

use eframe::egui::{self, Color32, RichText};
use ffi::Db;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

const ROOM: &str = "tic-tac-toe";
const CHANNEL: &str = "gamesync";

/// The page's palette — light, unlike every other example here, because the
/// page is light: a board game is not a tool.
const BG: Color32 = Color32::from_rgb(0xe4, 0xed, 0xf7);
const SURFACE: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
const SLATE: Color32 = Color32::from_rgb(0x3a, 0x4d, 0x63);
const MUTED: Color32 = Color32::from_rgb(0x7c, 0x8b, 0xa1);
const MARK_X: Color32 = Color32::from_rgb(0xff, 0x6b, 0x6b);
const MARK_O: Color32 = Color32::from_rgb(0x4d, 0xab, 0xf7);

const COMBOS: [[usize; 3]; 8] = [
    [0, 1, 2], [3, 4, 5], [6, 7, 8], // rows
    [0, 3, 6], [1, 4, 7], [2, 5, 8], // columns
    [0, 4, 8], [2, 4, 6],            // diagonals
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    X,
    O,
}

impl Mark {
    fn other(self) -> Self {
        match self {
            Mark::X => Mark::O,
            Mark::O => Mark::X,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Mark::X => "X",
            Mark::O => "O",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s {
            "X" => Some(Mark::X),
            "O" => Some(Mark::O),
            _ => None,
        }
    }
    fn color(self) -> Color32 {
        match self {
            Mark::X => MARK_X,
            Mark::O => MARK_O,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Won(Mark),
    Tie,
}

/// The board's verdict: a line of three, a full board, or play on.
fn winner(board: &[Option<Mark>; 9]) -> Option<Outcome> {
    for [a, b, c] in COMBOS {
        if let (Some(x), Some(y), Some(z)) = (board[a], board[b], board[c]) {
            if x == y && y == z {
                return Some(Outcome::Won(x));
            }
        }
    }
    board.iter().all(Option::is_some).then_some(Outcome::Tie)
}

/// The winning line, so it can be drawn through.
fn winning_line(board: &[Option<Mark>; 9]) -> Option<[usize; 3]> {
    COMBOS.into_iter().find(|[a, b, c]| {
        matches!((board[*a], board[*b], board[*c]), (Some(x), Some(y), Some(z)) if x == y && y == z)
    })
}

enum Command {
    Send(serde_json::Value),
}

enum Event {
    Message(serde_json::Value),
    Peers(i32),
    Joined,
    Left,
    Ready(String),
    Failed(String),
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 660.0])
            .with_min_inner_size([380.0, 520.0])
            .with_title("GenosDB — Tic Tac Toe"),
        ..Default::default()
    };
    eframe::run_native("genosdb-tictactoe", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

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
    emit(Event::Ready(Db::version()));
    if let Err(e) = db.channel_open(CHANNEL) {
        emit(Event::Failed(format!("channel: {e}")));
        return;
    }
    {
        let events = events.clone();
        let repaint = repaint.clone();
        if let Err(e) = db.on_event(move |json| {
            let Ok(event) = serde_json::from_str::<serde_json::Value>(&json) else { return };
            match (event["type"].as_str(), event["channel"].as_str()) {
                (Some("channelMessage"), Some(CHANNEL)) => {
                    let _ = events.send(Event::Message(event["data"].clone()));
                }
                // The page's peer:join: the channel is open, so the board
                // reaches the newcomer. An announce arrives before any link.
                (Some("channelOpen"), _) if event["room"] == "app" => {
                    let _ = events.send(Event::Joined);
                }
                (Some("peerLeft"), _) => {
                    let _ = events.send(Event::Left);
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
        match commands.recv_timeout(Duration::from_millis(500)) {
            Ok(Command::Send(msg)) => {
                let _ = db.channel_send(CHANNEL, &msg);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        let peers = db.connected_peers().max(0);
        if peers != last_peers {
            last_peers = peers;
            emit(Event::Peers(peers));
        }
    }
}

struct App {
    commands: Sender<Command>,
    events: Receiver<Event>,
    board: [Option<Mark>; 9],
    turn: Mark,
    outcome: Option<Outcome>,
    /// Which side this peer plays; None until a role is picked.
    me: Option<Mark>,
    peers: i32,
    status: String,
    note: Option<String>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals = egui::Visuals::light();
        style.visuals.panel_fill = BG;
        style.visuals.override_text_color = Some(SLATE);
        cc.egui_ctx.set_style(style);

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
            board: Default::default(),
            turn: Mark::X,
            outcome: None,
            me: None,
            peers: 0,
            status: "joining…".into(),
            note: None,
        }
    }

    fn send(&self, msg: serde_json::Value) {
        let _ = self.commands.send(Command::Send(msg));
    }

    /// Board, turn and winner — everything the other side needs to draw.
    fn broadcast_state(&self) {
        let board: Vec<serde_json::Value> = self
            .board
            .iter()
            .map(|c| match c {
                Some(m) => serde_json::json!(m.as_str()),
                None => serde_json::Value::Null,
            })
            .collect();
        self.send(serde_json::json!({
            "type": "state",
            "board": board,
            "current": self.turn.as_str(),
            "winner": match self.outcome {
                Some(Outcome::Won(m)) => serde_json::json!(m.as_str()),
                Some(Outcome::Tie) => serde_json::json!("T"),
                None => serde_json::Value::Null,
            },
        }));
    }

    /// A local move: only legal on your turn, on an empty square, before
    /// the game is decided.
    fn play(&mut self, index: usize) {
        let Some(me) = self.me else { return };
        if self.outcome.is_some() || self.board[index].is_some() || self.turn != me {
            return;
        }
        self.board[index] = Some(me);
        self.outcome = winner(&self.board);
        if self.outcome.is_none() {
            self.turn = self.turn.other();
        }
        self.note = None;
        self.broadcast_state();
    }

    fn pick_role(&mut self, role: Mark) {
        if self.me.is_some() {
            return;
        }
        self.me = Some(role);
        self.send(serde_json::json!({ "type": "role", "role": role.as_str() }));
    }

    fn reset(&mut self, broadcast: bool) {
        self.board = Default::default();
        self.turn = Mark::X;
        self.outcome = None;
        self.note = None;
        if broadcast {
            self.send(serde_json::json!({ "type": "reset" }));
        }
    }

    fn drain(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Message(msg) => match msg["type"].as_str() {
                    Some("role") => {
                        // They took a side, so this peer takes the other.
                        if self.me.is_none() {
                            if let Some(theirs) = msg["role"].as_str().and_then(Mark::parse) {
                                self.me = Some(theirs.other());
                            }
                        }
                    }
                    Some("state") => {
                        // A newcomer's emptier board must not wipe the game in progress.
                        let theirs = msg["board"].as_array().map(|cells| {
                            cells.iter().take(9).filter_map(|c| c.as_str().and_then(Mark::parse)).count()
                        });
                        if theirs.is_some_and(|n| n < self.board.iter().flatten().count()) {
                            continue;
                        }
                        if let Some(cells) = msg["board"].as_array() {
                            for (n, cell) in cells.iter().take(9).enumerate() {
                                self.board[n] = cell.as_str().and_then(Mark::parse);
                            }
                        }
                        if let Some(turn) = msg["current"].as_str().and_then(Mark::parse) {
                            self.turn = turn;
                        }
                        self.outcome = match msg["winner"].as_str() {
                            Some("T") => Some(Outcome::Tie),
                            Some(m) => Mark::parse(m).map(Outcome::Won),
                            None => None,
                        };
                        self.note = None;
                    }
                    Some("reset") => self.reset(false),
                    _ => {}
                },
                // Share the current board with whoever just arrived.
                Event::Joined => self.broadcast_state(),
                Event::Left => {
                    if self.outcome.is_none() {
                        self.note =
                            Some("A player has left. Reset to start a new game.".into());
                    }
                }
                Event::Peers(n) => self.peers = n,
                Event::Ready(v) => self.status = format!("libgenosdb {v}"),
                Event::Failed(e) => self.status = e,
            }
        }
    }

    fn headline(&self) -> String {
        match self.outcome {
            Some(Outcome::Tie) => "It's a tie!".into(),
            Some(Outcome::Won(m)) => format!("{} has won!", m.as_str()),
            None => match self.me {
                Some(me) => format!("You are {}. Turn: {}", me.as_str(), self.turn.as_str()),
                None => format!("Turn: {}", self.turn.as_str()),
            },
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain();

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(28.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Tic Tac Toe").size(26.0).strong().color(SLATE));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("The whole match rides one ephemeral channel — \
                                       nothing here is ever written to the graph.")
                            .size(11.5)
                            .color(MUTED),
                    );
                    ui.add_space(18.0);

                    // Role picker, until a side is taken.
                    if self.me.is_none() {
                        ui.label(RichText::new("Pick a side").size(13.0).color(MUTED));
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let full = ui.available_width();
                            ui.add_space((full - 168.0).max(0.0) / 2.0);
                            if role_button(ui, Mark::X) {
                                self.pick_role(Mark::X);
                            }
                            ui.add_space(8.0);
                            if role_button(ui, Mark::O) {
                                self.pick_role(Mark::O);
                            }
                        });
                        ui.add_space(18.0);
                    }

                    ui.label(RichText::new(self.headline()).size(17.0).color(SLATE));
                    ui.add_space(16.0);
                    self.board_ui(ui);
                    ui.add_space(18.0);

                    if ui
                        .add(
                            egui::Button::new(RichText::new("Reset").size(13.0).color(SLATE))
                                .fill(SURFACE)
                                .rounding(8.0)
                                .min_size(egui::vec2(120.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.reset(true);
                    }

                    if let Some(note) = &self.note {
                        ui.add_space(10.0);
                        ui.label(RichText::new(note).size(12.0).color(MUTED));
                    }
                });

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} peer{} · {}",
                            self.peers,
                            if self.peers == 1 { "" } else { "s" },
                            self.status
                        ))
                        .size(10.5)
                        .color(MUTED),
                    );
                });
            });
    }
}

impl App {
    fn board_ui(&mut self, ui: &mut egui::Ui) {
        const CELL: f32 = 92.0;
        const GAP: f32 = 10.0;
        let side = CELL * 3.0 + GAP * 2.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
        let my_turn = self.me == Some(self.turn) && self.outcome.is_none();

        let mut clicked = None;
        for index in 0..9 {
            let (row, col) = (index / 3, index % 3);
            let at = egui::Rect::from_min_size(
                rect.min + egui::vec2(col as f32 * (CELL + GAP), row as f32 * (CELL + GAP)),
                egui::vec2(CELL, CELL),
            );
            let playable = my_turn && self.board[index].is_none();
            let response = ui.allocate_rect(
                at,
                if playable { egui::Sense::click() } else { egui::Sense::hover() },
            );
            let hovered = playable && response.hovered();
            ui.painter().rect_filled(
                at,
                14.0,
                if hovered { Color32::from_rgb(0xf4, 0xf8, 0xfd) } else { SURFACE },
            );
            if let Some(mark) = self.board[index] {
                ui.painter().text(
                    at.center(),
                    egui::Align2::CENTER_CENTER,
                    mark.as_str(),
                    egui::FontId::proportional(46.0),
                    mark.color(),
                );
            } else if hovered {
                // A ghost of the mark you are about to place.
                if let Some(me) = self.me {
                    ui.painter().text(
                        at.center(),
                        egui::Align2::CENTER_CENTER,
                        me.as_str(),
                        egui::FontId::proportional(46.0),
                        me.color().linear_multiply(0.25),
                    );
                }
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                clicked = Some(index);
            }
        }

        // The line through the three that won.
        if let Some([a, _, c]) = winning_line(&self.board) {
            let centre = |i: usize| {
                let (row, col) = (i / 3, i % 3);
                rect.min
                    + egui::vec2(
                        col as f32 * (CELL + GAP) + CELL / 2.0,
                        row as f32 * (CELL + GAP) + CELL / 2.0,
                    )
            };
            let color = self.board[a].map_or(SLATE, Mark::color);
            ui.painter().line_segment(
                [centre(a), centre(c)],
                egui::Stroke::new(5.0_f32, color.linear_multiply(0.55)),
            );
        }

        if let Some(index) = clicked {
            self.play(index);
        }
    }
}

/// One side of the role picker, in that side's own colour.
fn role_button(ui: &mut egui::Ui, mark: Mark) -> bool {
    ui.add(
        egui::Button::new(
            RichText::new(format!("Play as {}", mark.as_str()))
                .size(13.0)
                .strong()
                .color(mark.color()),
        )
        .fill(SURFACE)
        .rounding(8.0)
        .min_size(egui::vec2(80.0, 36.0)),
    )
    .clicked()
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

//! Cursor pagination with real page controls — the native peer of
//! `examples/pagination.html`.
//!
//! The database only ever offers ONE primitive: "give me the N rows after
//! this one" —
//!
//!   { field: "timestamp", order: "desc", $after: <cursor>, $limit: 12 }
//!
//! A cursor cannot jump: there is no "page 7" to ask for. The page builds
//! numbered navigation on top of it with one idea — **remember the last id
//! of every page you have seen**. With `pageLastPostCursors[6]` in hand,
//! page 7 is just `$after` that id. Which is why:
//!
//!   · « and ‹ are always available once you have moved forward,
//!   · a numbered button only appears for a page already discovered,
//!   · and » can only reach the furthest page walked so far.
//!
//! `field`/`order` are what make it deterministic — without them `$after`
//! walks insertion order, which differs between P2P peers, and two peers
//! would number the same graph differently.
//!
//! DIVERGENCE from the page, and why: the browser seeds itself from
//! dummyjson.com and shows a photo per post. An example built only on
//! `libgenosdb` has no HTTP client, so this one mints its sample posts
//! locally and paints a colour block where the photo would be. Nothing
//! about pagination changes. The page also persists its cursors in
//! localStorage between reloads; this peer keeps them for the session.
//!
//! Built ONLY on the public artifact: libgenosdb + include/genosdb.h.
//!
//!   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
//!   cargo run --release -- --relay ws://127.0.0.1:8080

mod ffi;

use eframe::egui::{self, Color32, RichText};
use ffi::Db;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

const ROOM: &str = "blog-grid-persistent-db";
/// The page's own numbers.
const POSTS_PER_PAGE: usize = 12;
const VISIBLE_PAGE_NUMBERS: usize = 5;
const SAMPLE_POSTS: usize = 96;

const BG: Color32 = Color32::from_rgb(0x0d, 0x0f, 0x12);
const CARD: Color32 = Color32::from_rgb(0x15, 0x18, 0x1d);
const TEXT: Color32 = Color32::from_rgb(0xe8, 0xea, 0xed);
const TEXT_2: Color32 = Color32::from_rgb(0x9a, 0xa3, 0xad);
const TEXT_3: Color32 = Color32::from_rgb(0x5c, 0x65, 0x70);
const ACCENT: Color32 = Color32::from_rgb(0xf0, 0x9d, 0x2f);
const ACTIVE: Color32 = Color32::from_rgb(0x0f, 0x2f, 0x66);

#[derive(Clone)]
struct Post {
    id: String,
    title: String,
    description: String,
    tags: Vec<String>,
    seed: u32,
}

enum Command {
    /// Load one page. `cursor` is the last id of the PREVIOUS page — None
    /// for page 1, which is the only page a cursor store never needs.
    /// `append` is the page's mixed mode: scrolling grows the list, a
    /// numbered jump replaces it.
    Load { page: usize, cursor: Option<String>, append: bool },
    Seed,
}

enum Event {
    Page { page: usize, posts: Vec<Post>, append: bool },
    Seeded,
    Peers(i32),
    Ready(String),
    Failed(String),
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([980.0, 820.0])
            .with_min_inner_size([560.0, 460.0])
            .with_title("GenosDB — Blog Grid with Cursor Pagination"),
        ..Default::default()
    };
    eframe::run_native("genosdb-pagination", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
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

    loop {
        // A tick when nobody clicks, so the peer count follows joins and
        // leaves on its own, like the page's.
        let command = match commands.recv_timeout(std::time::Duration::from_secs(1)) {
            Ok(command) => command,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                emit(Event::Peers(db.connected_peers().max(0)));
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match command {
            Command::Load { page, cursor, append } => {
                let mut options = serde_json::json!({
                    "query": {},
                    "field": "timestamp",
                    "order": "desc",
                    "$limit": POSTS_PER_PAGE,
                });
                if let Some(after) = &cursor {
                    options["$after"] = serde_json::json!(after);
                }
                match db.map(Some(&options.to_string())) {
                    Ok(nodes) => {
                        let posts = nodes
                            .iter()
                            .map(|n| Post {
                                id: n["id"].as_str().unwrap_or_default().to_string(),
                                title: n["value"]["title"].as_str().unwrap_or("").to_string(),
                                description: n["value"]["description"]
                                    .as_str()
                                    .unwrap_or("")
                                    .to_string(),
                                tags: n["value"]["tags"]
                                    .as_array()
                                    .map(|a| {
                                        a.iter()
                                            .filter_map(|t| t.as_str().map(str::to_string))
                                            .collect()
                                    })
                                    .unwrap_or_default(),
                                seed: n["value"]["seed"].as_u64().unwrap_or(0) as u32,
                            })
                            .collect();
                        emit(Event::Page { page, posts, append });
                    }
                    Err(e) => emit(Event::Failed(format!("query failed: {e}"))),
                }
            }
            Command::Seed => {
                let base = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                for n in 1..=SAMPLE_POSTS {
                    let post = serde_json::json!({
                        "title": format!("{} · post {n}", TITLES[n % TITLES.len()]),
                        "description": BODY,
                        "tags": [TAGS[n % TAGS.len()], TAGS[(n * 7) % TAGS.len()]],
                        "seed": n,
                        // Spread apart so the desc ordering is unambiguous.
                        "timestamp": base - (SAMPLE_POSTS - n) as i64 * 100_000,
                    });
                    if let Err(e) = db.put(&post, None) {
                        emit(Event::Failed(format!("seed failed: {e}")));
                        break;
                    }
                }
                emit(Event::Seeded);
            }
        }
        emit(Event::Peers(db.connected_peers().max(0)));
    }
}

const TITLES: [&str; 6] = ["Field notes", "On convergence", "A quiet protocol",
                           "Working offline", "The shortest path", "What peers hold"];
const TAGS: [&str; 6] = ["p2p", "crdt-free", "graph", "offline", "sync", "local-first"];
const BODY: &str = "A cursor asks the graph for the rows after a known one, so rows written \
meanwhile never shift the window: nothing is skipped and nothing repeats. Numbered pages are \
built on top by remembering the last id of every page already visited — the database itself \
never learns what a page number is.";

struct App {
    commands: Sender<Command>,
    events: Receiver<Event>,
    /// Every row remembers the page it arrived with — that is what lets
    /// the controls follow the scroll instead of only the clicks.
    posts: Vec<(usize, Post)>,
    /// The furthest page appended so far; the next scroll asks for +1.
    last_loaded_page: usize,
    /// A numbered jump to a page already on screen scrolls instead of
    /// re-querying.
    scroll_to_page: Option<usize>,
    /// The whole trick: page → id of its last row. Page N+1 is `$after`
    /// this. A page nobody has walked to has no cursor, so it cannot be
    /// jumped to — which is exactly what the controls reflect.
    cursors: HashMap<usize, String>,
    current_page: usize,
    max_known_page: usize,
    /// The last batch was short, so the walk is over.
    exhausted: bool,
    loading: bool,
    peers: i32,
    status: String,
    open_post: Option<Post>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.visuals.dark_mode = true;
        style.visuals.panel_fill = BG;
        style.visuals.override_text_color = Some(TEXT);
        cc.egui_ctx.set_style(style);
        // Arrows and dots: of egui's default faces only Hack, the monospace one,
        // has them. Let proportional text fall back to it instead of a box.
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.entry(egui::FontFamily::Proportional).or_default().push("Hack".into());
        cc.egui_ctx.set_fonts(fonts);

        let (commands_tx, commands_rx) = channel();
        let (events_tx, events_rx) = channel();
        let repaint = cc.egui_ctx.clone();
        std::thread::Builder::new()
            .name("genosdb-worker".into())
            .spawn(move || worker(commands_rx, events_tx, repaint))
            .expect("worker thread");
        let _ = commands_tx.send(Command::Load { page: 1, cursor: None, append: false });
        Self {
            commands: commands_tx,
            events: events_rx,
            posts: Vec::new(),
            last_loaded_page: 1,
            scroll_to_page: None,
            cursors: HashMap::new(),
            current_page: 1,
            max_known_page: 1,
            exhausted: false,
            loading: true,
            peers: 0,
            status: "joining…".into(),
            open_post: None,
        }
    }

    /// Jump to a page. If its rows are already on screen this only scrolls
    /// — the page does the same, and it is why the numbers keep working
    /// while you drift through an appended list. Otherwise the walk starts
    /// again from that page, which needs the previous page's cursor: the
    /// honest limit of cursor pagination.
    fn go_to(&mut self, page: usize) {
        if self.loading || page == 0 {
            return;
        }
        if self.posts.iter().any(|(p, _)| *p == page) {
            self.scroll_to_page = Some(page);
            self.current_page = page;
            return;
        }
        self.load(page, false);
    }

    /// Ask for a page. `append` grows the list (the scroll's way); otherwise
    /// the list is replaced (the numbered jump's way).
    fn load(&mut self, page: usize, append: bool) {
        if self.loading {
            return;
        }
        let cursor = match page {
            1 => None,
            n => match self.cursors.get(&(n - 1)) {
                Some(c) => Some(c.clone()),
                None => {
                    self.status = format!("no cursor for page {}", n - 1);
                    return;
                }
            },
        };
        self.loading = true;
        self.status = match &cursor {
            Some(c) => format!("loading page {page} · $after {}…", &c[..c.len().min(8)]),
            None => format!("loading page {page}…"),
        };
        let _ = self.commands.send(Command::Load { page, cursor, append });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Page { page, posts, append } => {
                    self.loading = false;
                    self.status = format!("page {page} → {} rows", posts.len());
                    if posts.is_empty() {
                        // Walked past the end — for now. This is a live P2P
                        // graph: rows can arrive by sync a second later, so
                        // the walk is marked finished but never sealed.
                        self.exhausted = true;
                        self.max_known_page =
                            self.max_known_page.max(page.saturating_sub(1)).max(1);
                    } else {
                        self.exhausted = posts.len() < POSTS_PER_PAGE;
                        if let Some((_, last)) = posts.last().map(|p| (page, p)) {
                            self.cursors.insert(page, last.id.clone());
                        }
                        self.current_page = page;
                        self.max_known_page = self.max_known_page.max(page);
                        self.last_loaded_page = if append {
                            self.last_loaded_page.max(page)
                        } else {
                            page
                        };
                        let rows = posts.into_iter().map(|post| (page, post));
                        if append {
                            self.posts.extend(rows);
                        } else {
                            self.posts = rows.collect();
                            self.scroll_to_page = None;
                        }
                    }
                }
                Event::Seeded => {
                    self.cursors.clear();
                    self.current_page = 1;
                    self.max_known_page = 1;
                    self.exhausted = false;
                    self.posts.clear();
                    self.last_loaded_page = 1;
                    self.load(1, false);
                    self.status = format!("{SAMPLE_POSTS} sample posts written");
                }
                Event::Peers(n) => self.peers = n,
                Event::Ready(v) => self.status = format!("libgenosdb {v}"),
                Event::Failed(e) => {
                    self.loading = false;
                    self.status = e;
                }
            }
        }

        self.head(ctx);
        self.controls(ctx);
        self.grid(ctx);
        self.modal(ctx);
    }
}

impl App {
    fn head(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("head")
            .frame(egui::Frame::none().fill(BG).inner_margin(14.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Blog grid · cursor pagination").size(16.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(RichText::new("Load sample posts").size(12.0)).clicked() {
                            let _ = self.commands.send(Command::Seed);
                        }
                        ui.label(
                            RichText::new(format!(
                                "{} peer{}",
                                self.peers,
                                if self.peers == 1 { "" } else { "s" }
                            ))
                                .monospace()
                                .size(11.0)
                                .color(TEXT_3),
                        );
                    });
                });
                ui.label(
                    RichText::new(
                        r#"{ field: "timestamp", order: "desc", $after: <cursor>, $limit: 12 }"#,
                    )
                    .monospace()
                    .size(11.0)
                    .color(ACCENT),
                );
            });
    }

    /// « ‹ 6 7 8 [9] 10 › » — a window of page numbers centred on the
    /// current one, never wider than the pages actually discovered.
    fn controls(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("controls")
            .frame(egui::Frame::none().fill(BG).inner_margin(12.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    egui::Frame::none()
                        .fill(CARD)
                        .rounding(24.0)
                        .inner_margin(egui::Margin::symmetric(14.0, 8.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let first = self.current_page > 1;
                                if pager(ui, "«", first, false) {
                                    self.go_to(1);
                                }
                                if pager(ui, "‹", first, false) {
                                    self.go_to(self.current_page - 1);
                                }

                                let half = VISIBLE_PAGE_NUMBERS / 2;
                                let mut start = self.current_page.saturating_sub(half).max(1);
                                let end =
                                    self.max_known_page.min(start + VISIBLE_PAGE_NUMBERS - 1);
                                if end + 1 - start < VISIBLE_PAGE_NUMBERS && start > 1 {
                                    start = (end + 1).saturating_sub(VISIBLE_PAGE_NUMBERS).max(1);
                                }
                                for page in start..=end {
                                    let is_current = page == self.current_page;
                                    if pager(ui, &page.to_string(), true, is_current) && !is_current
                                    {
                                        self.go_to(page);
                                    }
                                }

                                // Next can walk INTO undiscovered ground —
                                // that is how a page becomes known at all.
                                let can_next = self.current_page < self.max_known_page
                                    || !self.exhausted;
                                if pager(ui, "›", can_next, false) {
                                    self.go_to(self.current_page + 1);
                                }
                                let can_last = self.current_page != self.max_known_page;
                                if pager(ui, "»", can_last, false) {
                                    self.go_to(self.max_known_page);
                                }
                            });
                        });
                    ui.add_space(4.0);
                    let known = if self.exhausted {
                        format!("{} pages", self.max_known_page)
                    } else {
                        format!("{}+ pages walked", self.max_known_page)
                    };
                    ui.label(
                        RichText::new(format!(
                            "page {} · {known} · {} cursors remembered · {}",
                            self.current_page,
                            self.cursors.len(),
                            self.status
                        ))
                        .monospace()
                        .size(10.5)
                        .color(TEXT_3),
                    );
                });
            });
    }

    fn grid(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(14.0))
            .show(ctx, |ui| {
                if self.posts.is_empty() {
                    ui.add_space(60.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(if self.loading {
                                "loading…"
                            } else {
                                "No posts yet — press “Load sample posts”."
                            })
                            .size(13.0)
                            .color(TEXT_3),
                        );
                    });
                    return;
                }
                const GAP: f32 = 10.0;
                const CARD_H: f32 = 220.0;
                // Where each page's rows ended up on screen this frame, so
                // the controls can follow the scroll.
                let mut page_spans: Vec<(usize, f32, f32)> = Vec::new();
                let jump_to = self.scroll_to_page.take();

                let out = egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let avail = ui.available_width();
                        let columns = ((avail / 260.0) as usize).clamp(1, 4);
                        let width = (avail - GAP * (columns as f32 - 1.0)) / columns as f32;
                        let rows = self.posts.clone();
                        for chunk in rows.chunks(columns) {
                            let top = ui.cursor().top();
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = GAP;
                                for (_, post) in chunk {
                                    // Each cell gets its OWN box and its own
                                    // top-down layout: inside a horizontal ui
                                    // a child would inherit the row's
                                    // direction and lay the card out sideways.
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(width, CARD_H),
                                        egui::Layout::top_down(egui::Align::LEFT),
                                        |ui| self.card(ui, post),
                                    );
                                }
                            });
                            ui.add_space(GAP);
                            let bottom = ui.cursor().top();
                            let page = chunk[0].0;
                            match page_spans.last_mut() {
                                Some((p, _, end)) if *p == page => *end = bottom,
                                _ => page_spans.push((page, top, bottom)),
                            }
                            // A numbered jump into rows already on screen is
                            // a scroll, not a query.
                            if jump_to == Some(page) && chunk[0].0 == page {
                                if page_spans.last().map(|(p, _, _)| *p) == Some(page) {
                                    ui.scroll_to_rect(
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, top),
                                            egui::pos2(1.0, top + 1.0),
                                        ),
                                        Some(egui::Align::TOP),
                                    );
                                }
                            }
                        }
                        if self.loading {
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("loading…").size(12.0).color(TEXT_3));
                            });
                        }
                    });

                // ── The scroll IS a page control ────────────────────────
                // Reaching the bottom appends the next page, and whichever
                // page fills the viewport becomes the active number — the
                // page does this with an IntersectionObserver; here the
                // layout already told us where every row landed.
                let viewport_top = out.state.offset.y;
                let viewport_bottom = viewport_top + out.inner_rect.height();
                if let Some((page, _, _)) = page_spans
                    .iter()
                    .find(|(_, top, bottom)| *bottom > viewport_top + 40.0 && *top < viewport_bottom)
                {
                    if *page != self.current_page && jump_to.is_none() {
                        self.current_page = *page;
                    }
                }
                let at_bottom = viewport_bottom >= out.content_size.y - 160.0;
                if at_bottom && !self.loading && !self.exhausted && !self.posts.is_empty() {
                    self.load(self.last_loaded_page + 1, true);
                }
            });
    }

    fn card(&mut self, ui: &mut egui::Ui, post: &Post) {
        let response = egui::Frame::none()
            .fill(CARD)
            .rounding(8.0)
            .inner_margin(0.0)
            .show(ui, |ui| {
                let width = ui.available_width();
                ui.set_width(width);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, 96.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 8.0, seed_color(post.seed));
                egui::Frame::none().inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(width - 20.0);
                    ui.label(RichText::new(&post.title).size(13.0).strong());
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(post.description.chars().take(96).collect::<String>() + "…")
                            .size(11.0)
                            .color(TEXT_2),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for tag in &post.tags {
                            ui.label(
                                RichText::new(format!("#{tag}"))
                                    .monospace()
                                    .size(9.5)
                                    .color(ACCENT),
                            );
                        }
                    });
                });
            })
            .response
            .interact(egui::Sense::click());
        if response.clicked() {
            self.open_post = Some(post.clone());
        }
    }

    fn modal(&mut self, ctx: &egui::Context) {
        let Some(post) = self.open_post.clone() else { return };
        egui::Window::new(RichText::new(&post.title).size(15.0))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(egui::Frame::window(&ctx.style()).fill(CARD))
            .show(ctx, |ui| {
                ui.set_max_width(460.0);
                let (rect, _) = ui
                    .allocate_exact_size(egui::vec2(ui.available_width(), 130.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 6.0, seed_color(post.seed));
                ui.add_space(10.0);
                ui.label(RichText::new(&post.description).size(13.0).color(TEXT_2));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    for tag in &post.tags {
                        ui.label(RichText::new(format!("#{tag}")).monospace().size(10.0).color(ACCENT));
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new(format!("id · {}", post.id)).monospace().size(10.0).color(TEXT_3));
                ui.add_space(6.0);
                if ui.button("Close").clicked() {
                    self.open_post = None;
                }
            });
    }
}

/// One pagination button, in the page's own livery.
fn pager(ui: &mut egui::Ui, label: &str, enabled: bool, current: bool) -> bool {
    let fill = if current { ACTIVE } else { ACCENT };
    let text = if enabled || current { Color32::from_rgb(0x1a, 0x1a, 0x1a) } else { TEXT_3 };
    let text = if current { TEXT } else { text };
    let button = egui::Button::new(RichText::new(label).size(13.0).strong().color(text))
        .fill(if enabled || current { fill } else { fill.linear_multiply(0.35) })
        .rounding(6.0)
        .min_size(egui::vec2(34.0, 30.0));
    let clicked = ui.add_enabled(enabled || current, button).clicked();
    ui.add_space(4.0);
    clicked
}

/// The photo's stand-in: a stable colour per post.
fn seed_color(seed: u32) -> Color32 {
    let hue = (seed.wrapping_mul(47) % 360) as f32;
    let (c, x) = (0.45f32, 0.45 * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs()));
    let (r, g, b) = match (hue / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = 0.30f32;
    let byte = |v: f32| (((v + m) * 255.0).clamp(0.0, 255.0)) as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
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

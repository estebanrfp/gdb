//! GenosDB native geo queries — a peer of `examples/query-geo.html`.
//!
//! `$near` ships in the core query engine (genosdb 0.31.0): haversine proximity as
//! a plain query operator, `$between` pairs as bounding boxes. Same room
//! (`genosdb-geo-queries`), same eight seeded places, same seven catalogue
//! queries, same editable JSON field — Enter runs it. The browser draws on
//! Leaflet tiles; this peer draws the same shapes on its own canvas: the
//! answer (markers) and the question (the operator's outline), framed
//! together. No transport — nothing here is about the wire.
//!
//! Built ONLY on the public artifact (libgenosdb + genosdb.h).

mod ffi;

use eframe::egui;
use ffi::Db;

const ROOM: &str = "genosdb-geo-queries";

/// One catalogue entry — the page's `.query-item`s, verbatim.
const PRESETS: [(&str, &str); 7] = [
    (
        "Within 5 km of Times Square",
        r#"{"query": {"location": {"$near": {"latitude": 40.7589, "longitude": -73.9851, "radius": 5}}}, "order": "asc", "field": "name"}"#,
    ),
    (
        "Within 10 km of the Empire State",
        r#"{"query": {"location": {"$near": {"latitude": 40.7484, "longitude": -73.9857, "radius": 10}}}, "order": "asc", "field": "name"}"#,
    ),
    (
        "Within 2 km of Coney Island",
        r#"{"query": {"location": {"$near": {"latitude": 40.5755, "longitude": -73.9813, "radius": 2}}}, "order": "asc", "field": "name"}"#,
    ),
    (
        "Within 3 km of JFK Airport",
        r#"{"query": {"location": {"$near": {"latitude": 40.6413, "longitude": -73.7781, "radius": 3}}}, "order": "asc", "field": "name"}"#,
    ),
    (
        "Inside Manhattan",
        r#"{"query": {"location.latitude": {"$between": [40.700, 40.800]}, "location.longitude": {"$between": [-74.020, -73.900]}}, "order": "asc", "field": "name"}"#,
    ),
    (
        "Inside the harbour and south",
        r#"{"query": {"location.latitude": {"$between": [40.550, 40.720]}, "location.longitude": {"$between": [-74.100, -73.900]}}, "order": "asc", "field": "name"}"#,
    ),
    (
        "Inside Manhattan, name starting with T",
        r#"{"query": {"location.latitude": {"$between": [40.700, 40.800]}, "location.longitude": {"$between": [-74.020, -73.900]}, "name": {"$regex": "^T"}}, "order": "asc", "field": "name"}"#,
    ),
];

/// The page's seed: place name as node id, so every run rewrites the same
/// eight nodes instead of piling up copies.
const PLACES: [(&str, f64, f64); 8] = [
    ("Central Park", 40.7829, -73.9654),
    ("Empire State Building", 40.7484, -73.9857),
    ("Statue of Liberty", 40.6892, -74.0445),
    ("Brooklyn Bridge", 40.7061, -73.9969),
    ("Times Square", 40.7589, -73.9851),
    ("Yankee Stadium", 40.8296, -73.9262),
    ("Coney Island", 40.5755, -73.9813),
    ("The Met Museum", 40.7794, -73.9632),
];

/// One kilometre in degrees of latitude; with x scaled by cos(lat) the same
/// figure serves both axes, so a `$near` circle IS a circle on this map.
const KM_PER_DEG: f64 = 111.32;
/// NYC's parallel — the equirectangular x-compression for this area.
const COS_LAT: f64 = 0.7578; // cos(40.73°)

struct Marker {
    name: String,
    lat: f64,
    lng: f64,
}

enum Shape {
    /// A `$near`: centre and radius in kilometres.
    Circle { lat: f64, lng: f64, radius_km: f64 },
    /// A `$between` pair: the rectangle's corners.
    Rect { lat: [f64; 2], lng: [f64; 2] },
}

struct App {
    db: Option<Db>,
    query_text: String,
    active_preset: Option<usize>,
    current_label: String,
    status: String,
    status_ok: bool,
    invalid_json: bool,
    markers: Vec<Marker>,
    shapes: Vec<Shape>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_style(&cc.egui_ctx);
        let mut app = Self {
            db: None,
            query_text: String::new(),
            active_preset: None,
            current_label: String::new(),
            status: String::new(),
            status_ok: false,
            invalid_json: false,
            markers: Vec::new(),
            shapes: Vec::new(),
        };
        match Db::open(ROOM) {
            Ok(db) => {
                for (name, lat, lng) in PLACES {
                    let value = serde_json::json!({
                        "name": name, "location": { "latitude": lat, "longitude": lng }
                    });
                    if let Err(e) = db.put(&value, name) {
                        eprintln!("seed {name}: {e}");
                    }
                }
                app.status = format!("{} places ready · libgenosdb {}", PLACES.len(), Db::version());
                app.db = Some(db);
                // Open on a live query, not an empty map — the page's own move.
                app.run_preset(0);
            }
            Err(e) => app.status = format!("could not open: {e}"),
        }
        app
    }

    fn run_preset(&mut self, index: usize) {
        let (label, query) = PRESETS[index];
        self.active_preset = Some(index);
        self.current_label = label.to_string();
        // Pretty-printed into the field first: what ran is on screen, and
        // editing it is the next gesture rather than a fresh start.
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(query) {
            self.query_text = serde_json::to_string_pretty(&parsed).unwrap_or_else(|_| query.into());
        }
        self.invalid_json = false;
        self.execute(query.to_string());
    }

    fn run_from_field(&mut self) {
        // Once the field differs from its preset, the catalogue is no longer
        // describing what is on screen — so it stops claiming to.
        if let Some(index) = self.active_preset {
            let preset_pretty = serde_json::from_str::<serde_json::Value>(PRESETS[index].1)
                .ok()
                .and_then(|v| serde_json::to_string_pretty(&v).ok());
            if preset_pretty.as_deref() != Some(self.query_text.as_str()) {
                self.active_preset = None;
                self.current_label = "Edited query".into();
            }
        }
        match serde_json::from_str::<serde_json::Value>(&self.query_text) {
            Ok(options) => {
                self.invalid_json = false;
                self.execute(options.to_string());
            }
            Err(_) => {
                self.invalid_json = true;
                self.status = "Invalid JSON — the field is not a query object.".into();
                self.status_ok = false;
            }
        }
    }

    fn execute(&mut self, options_json: String) {
        let Some(db) = &self.db else { return };
        let started = std::time::Instant::now();
        match db.map(&options_json) {
            Ok(results) => {
                let elapsed = started.elapsed().as_secs_f64() * 1000.0;
                self.markers = results
                    .iter()
                    .filter_map(|r| {
                        let v = &r["value"];
                        let geo = if v["location"].is_object() { &v["location"] } else { v };
                        Some(Marker {
                            name: v["name"].as_str().unwrap_or("Unnamed").to_string(),
                            lat: geo["latitude"].as_f64()?,
                            lng: geo["longitude"].as_f64()?,
                        })
                    })
                    .collect();
                self.shapes = shapes_of(&options_json);
                let n = self.markers.len();
                self.status = if n > 0 {
                    format!("{n} {} · {elapsed:.2} ms", if n == 1 { "place" } else { "places" })
                } else {
                    format!("No place inside the shape · {elapsed:.2} ms")
                };
                self.status_ok = n > 0;
            }
            Err(e) => {
                self.status = e;
                self.status_ok = false;
            }
        }
    }
}

/// The question, as geometry — the page's `draw`: a `$near` becomes a
/// dashed circle plus its centre, a `$between` pair a dashed rectangle.
fn shapes_of(options_json: &str) -> Vec<Shape> {
    let mut shapes = Vec::new();
    let Ok(options) = serde_json::from_str::<serde_json::Value>(options_json) else {
        return shapes;
    };
    let query = &options["query"];
    let near = &query["location"]["$near"];
    if let (Some(lat), Some(lng), Some(radius_km)) = (
        near["latitude"].as_f64(),
        near["longitude"].as_f64(),
        near["radius"].as_f64(),
    ) {
        shapes.push(Shape::Circle { lat, lng, radius_km });
    }
    let lat_b = query["location.latitude"]["$between"].as_array();
    let lng_b = query["location.longitude"]["$between"].as_array();
    if let (Some(lat_b), Some(lng_b)) = (lat_b, lng_b) {
        if let (Some(l0), Some(l1), Some(g0), Some(g1)) = (
            lat_b[0].as_f64(),
            lat_b[1].as_f64(),
            lng_b[0].as_f64(),
            lng_b[1].as_f64(),
        ) {
            shapes.push(Shape::Rect { lat: [l0, l1], lng: [g0, g1] });
        }
    }
    shapes
}

fn apply_style(ctx: &egui::Context) {
    catppuccin_egui::set_theme(ctx, catppuccin_egui::MOCHA);
    let mut style = (*ctx.style()).clone();
    use egui::{FontFamily, FontId, TextStyle};
    style.text_styles = [
        (TextStyle::Heading, FontId::new(24.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(15.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(15.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(11.0, 5.0);
    ctx.set_style(style);
}

/// Project into "map space": x = lng·cos(NYC), y = −lat — equirectangular,
/// locally faithful, and a km is the same length on both axes.
fn project(lat: f64, lng: f64) -> egui::Pos2 {
    egui::pos2((lng * COS_LAT) as f32, (-lat) as f32)
}

/// The map: frames the last answer and its question together (the page's
/// `fitBounds(pad .15)`), grid for texture, shapes dashed in the accent.
fn draw_map(ui: &mut egui::Ui, markers: &[Marker], shapes: &[Shape]) {
    let mocha = catppuccin_egui::MOCHA;
    let (rect, _) =
        ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, mocha.crust);

    // Bounds over everything drawn, in map space.
    let mut min = egui::pos2(f32::MAX, f32::MAX);
    let mut max = egui::pos2(f32::MIN, f32::MIN);
    let mut include = |p: egui::Pos2| {
        min = min.min(p);
        max = max.max(p);
    };
    for m in markers {
        include(project(m.lat, m.lng));
    }
    for s in shapes {
        match s {
            Shape::Circle { lat, lng, radius_km } => {
                let r = (radius_km / KM_PER_DEG) as f32;
                let c = project(*lat, *lng);
                include(c - egui::vec2(r, r));
                include(c + egui::vec2(r, r));
            }
            Shape::Rect { lat, lng } => {
                include(project(lat[0], lng[0]));
                include(project(lat[1], lng[1]));
            }
        }
    }
    if min.x > max.x {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Run a query to draw the map",
            egui::TextStyle::Body.resolve(ui.style()),
            mocha.overlay0,
        );
        return;
    }
    // The page's pad(.15), then fit preserving aspect.
    let pad = (max - min).max(egui::vec2(0.01, 0.01)) * 0.15;
    let (min, max) = (min - pad, max + pad);
    let span = max - min;
    let scale = (rect.width() / span.x).min(rect.height() / span.y);
    let offset = rect.center().to_vec2()
        - egui::vec2((min.x + max.x) / 2.0, (min.y + max.y) / 2.0) * scale;
    let to_screen = |p: egui::Pos2| egui::pos2(p.x * scale, p.y * scale) + offset;

    // A quiet graticule every 0.05° — texture where tiles would be.
    let grid = egui::Stroke::new(0.5_f32, mocha.surface0);
    let (deg, cos) = (0.05_f32, COS_LAT as f32);
    let (mut gx, gx_end) = ((min.x / cos / deg).floor() * deg, max.x / cos);
    while gx <= gx_end {
        let x = to_screen(egui::pos2(gx * cos, 0.0)).x;
        painter.line_segment([egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())], grid);
        gx += deg;
    }
    let (mut gy, gy_end) = ((min.y / deg).floor() * deg, max.y);
    while gy <= gy_end {
        let y = to_screen(egui::pos2(0.0, gy)).y;
        painter.line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], grid);
        gy += deg;
    }

    // The question: dashed outlines, faintly filled.
    for s in shapes {
        match s {
            Shape::Circle { lat, lng, radius_km } => {
                let c = to_screen(project(*lat, *lng));
                let r = (radius_km / KM_PER_DEG) as f32 * scale;
                painter.circle_filled(c, r, mocha.mauve.gamma_multiply(0.08));
                let points: Vec<egui::Pos2> = (0..=64)
                    .map(|i| {
                        let a = i as f32 / 64.0 * std::f32::consts::TAU;
                        c + egui::vec2(a.cos(), a.sin()) * r
                    })
                    .collect();
                painter.add(egui::Shape::dashed_line(
                    &points,
                    egui::Stroke::new(1.5_f32, mocha.mauve),
                    5.0,
                    5.0,
                ));
                // The centre of a $near is a place too, even unmatched.
                painter.circle_filled(c, 3.0, mocha.mauve);
            }
            Shape::Rect { lat, lng } => {
                let a = to_screen(project(lat[0], lng[0]));
                let b = to_screen(project(lat[1], lng[1]));
                let r = egui::Rect::from_two_pos(a, b);
                painter.rect_filled(r, 0.0, mocha.mauve.gamma_multiply(0.08));
                let corners = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                painter.add(egui::Shape::dashed_line(
                    &corners,
                    egui::Stroke::new(1.5_f32, mocha.mauve),
                    5.0,
                    5.0,
                ));
            }
        }
    }

    // The answer: markers, name on hover.
    for m in markers {
        let p = to_screen(project(m.lat, m.lng));
        painter.circle_filled(p, 7.0, mocha.mauve);
        painter.circle_stroke(p, 7.0, egui::Stroke::new(2.0_f32, mocha.surface0));
        let hit = egui::Rect::from_center_size(p, egui::vec2(16.0, 16.0));
        if ui.rect_contains_pointer(hit) {
            painter.text(
                p + egui::vec2(0.0, -14.0),
                egui::Align2::CENTER_BOTTOM,
                &m.name,
                egui::TextStyle::Small.resolve(ui.style()),
                mocha.text,
            );
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mocha = catppuccin_egui::MOCHA;

        egui::SidePanel::left("catalogue")
            .exact_width(330.0)
            .frame(
                egui::Frame::none()
                    .fill(mocha.base)
                    .inner_margin(egui::Margin::symmetric(14.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.heading(egui::RichText::new("Geo queries").color(mocha.text));
                ui.label(
                    egui::RichText::new("$near ships in the core query engine")
                        .small()
                        .color(mocha.subtext0),
                );
                ui.add_space(8.0);

                let mut run: Option<usize> = None;
                for (i, (label, _)) in PRESETS.iter().enumerate() {
                    let active = self.active_preset == Some(i);
                    let text = if active {
                        egui::RichText::new(*label).color(mocha.mauve).strong()
                    } else {
                        egui::RichText::new(*label).color(mocha.text)
                    };
                    if ui
                        .add(egui::Button::new(text).frame(false))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        run = Some(i);
                    }
                }
                if let Some(i) = run {
                    self.run_preset(i);
                }

                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(&self.current_label)
                        .small()
                        .color(mocha.subtext0),
                );
                let field = ui.add(
                    egui::TextEdit::multiline(&mut self.query_text)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(9)
                        .desired_width(f32::INFINITY)
                        .text_color(if self.invalid_json { mocha.red } else { mocha.text }),
                );
                // Enter runs; Shift+Enter is a newline — the page's binding.
                if field.has_focus()
                    && ctx.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift)
                {
                    self.query_text = self.query_text.trim_end().trim_end_matches('\n').to_string();
                    self.run_from_field();
                }
                if ui.button("Run query").clicked() {
                    self.run_from_field();
                }
                ui.label(
                    egui::RichText::new(&self.status)
                        .small()
                        .color(if self.status_ok { mocha.green } else { mocha.subtext0 }),
                );

                ui.add_space(6.0);
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for m in &self.markers {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&m.name).strong().color(mocha.text));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{:.3}, {:.3}",
                                            m.lat, m.lng
                                        ))
                                        .small()
                                        .color(mocha.overlay1),
                                    );
                                },
                            );
                        });
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(mocha.mantle)
                    .inner_margin(egui::Margin::same(10.0)),
            )
            .show(ctx, |ui| {
                draw_map(ui, &self.markers, &self.shapes);
            });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1060.0, 700.0])
            .with_min_inner_size([820.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(
        "GenosDB — Geo queries on a map (native)",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

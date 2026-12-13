//! GenosDB's design language, ported to egui.
//!
//! Every value here is copied from the reference's own guide,
//! `GenosDB/docs/genosdb-design-guide.md` §2 — not invented. The guide says
//! plainly what these are: *"Token values and component contracts here are the
//! reference implementation targets for the official examples and testbeds."*
//! A native example that looks like a different product teaches the wrong
//! thing about the ecosystem it is meant to join, so the tokens are ported
//! with the same discipline as the wire format.
//!
//! What the guide asks for and this module provides:
//!
//! - §1.2 **borders, not shadows** — one depth strategy, committed to.
//! - §2 the token block verbatim, on an 8 px grid.
//! - §3 **monospace is mandatory for machine data** — addresses, ids, hashes —
//!   in `--text-tertiary`, and addresses always abbreviated.
//! - §4.3 the **trust ramp**, colour on the text and never a filled pill.
//! - §5.2 destructive actions as `--danger` **outline**, never filled.
//!
//! The module is carried WHOLE into each example even where one of them uses
//! only part of it. That is deliberate: these examples are meant to be copied
//! out and started from, and a half-copied design system is exactly how two
//! surfaces of the same product drift apart.
#![allow(dead_code)]

use eframe::egui::{self, Color32, RichText, Stroke};

/// The `:root` block of the guide, one constant per token.
///
/// Ported whole even where a given app uses only part of it: the point is that
/// every GenosDB surface draws from the same block, and a half-copied token
/// set is how palettes drift apart.
pub mod token {
    use eframe::egui::Color32;

    // Backgrounds (dark → elevated)
    pub const BG_PRIMARY: Color32 = Color32::from_rgb(0x0d, 0x0f, 0x12);
    pub const BG_SECONDARY: Color32 = Color32::from_rgb(0x14, 0x17, 0x1c);
    pub const BG_TERTIARY: Color32 = Color32::from_rgb(0x1c, 0x20, 0x26);
    pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x22, 0x26, 0x2d);

    // Text
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xe8, 0xea, 0xed);
    pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x9a, 0xa3, 0xad);
    /// Hints, timestamps, addresses.
    pub const TEXT_TERTIARY: Color32 = Color32::from_rgb(0x5c, 0x65, 0x70);

    // Accent & status
    pub const ACCENT: Color32 = Color32::from_rgb(0x4c, 0x8d, 0xff);
    pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x6b, 0xa1, 0xff);
    pub const OK: Color32 = Color32::from_rgb(0x34, 0xc7, 0x7b);
    pub const WARN: Color32 = Color32::from_rgb(0xf5, 0xa6, 0x23);
    pub const DANGER: Color32 = Color32::from_rgb(0xef, 0x53, 0x50);
    /// Superadmin / root of trust.
    pub const VIOLET: Color32 = Color32::from_rgb(0xa7, 0x8b, 0xfa);

    // Borders
    pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x26, 0x2b, 0x33);
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x33, 0x3a, 0x44);

    // Shape & rhythm (8 px grid)
    pub const RADIUS_SM: f32 = 6.0;
    pub const RADIUS_MD: f32 = 10.0;
    pub const RADIUS_LG: f32 = 14.0;
    pub const SPACE_2: f32 = 8.0;
    pub const SPACE_3: f32 = 12.0;
    pub const SPACE_4: f32 = 16.0;
    pub const SPACE_5: f32 = 24.0;
    pub const SPACE_6: f32 = 32.0;
}

use token::*;

/// Install the language. Call once, before the first frame.
pub fn install(ctx: &egui::Context) {
    // Arrows and dots: of egui's default faces only Hack, the monospace one,
    // has them. Let proportional text fall back to it instead of a box.
    let mut fonts = egui::FontDefinitions::default();
    fonts.families.entry(egui::FontFamily::Proportional).or_default().push("Hack".into());
    ctx.set_fonts(fonts);
    use egui::{FontFamily::Proportional, FontId, TextStyle};
    let mut style = (*ctx.style()).clone();

    style.text_styles = [
        (TextStyle::Heading, FontId::new(21.0, Proportional)),
        (TextStyle::Body, FontId::new(14.0, Proportional)),
        (TextStyle::Button, FontId::new(14.0, Proportional)),
        (TextStyle::Small, FontId::new(11.5, Proportional)),
        (
            TextStyle::Monospace,
            FontId::new(13.0, egui::FontFamily::Monospace),
        ),
    ]
    .into();

    let v = &mut style.visuals;
    v.dark_mode = true;
    v.panel_fill = BG_PRIMARY;
    v.window_fill = BG_ELEVATED;
    v.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.extreme_bg_color = BG_SECONDARY; // text edits
    v.override_text_color = Some(TEXT_PRIMARY);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    // §1.2: subtle borders INSTEAD of shadows. One depth strategy, committed.
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow::NONE;

    v.widgets.noninteractive.bg_fill = BG_SECONDARY;
    v.widgets.noninteractive.weak_bg_fill = BG_SECONDARY;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);

    v.widgets.inactive.bg_fill = BG_TERTIARY;
    v.widgets.inactive.weak_bg_fill = BG_TERTIARY;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    v.widgets.hovered.bg_fill = BG_ELEVATED;
    v.widgets.hovered.weak_bg_fill = BG_ELEVATED;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    v.widgets.active.bg_fill = BG_ELEVATED;
    v.widgets.active.weak_bg_fill = BG_ELEVATED;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_HOVER);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    // §6 forms: focus swaps the border to --accent. No outlines, no glows.
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);

    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.rounding = egui::Rounding::same(RADIUS_SM);
        w.expansion = 0.0;
    }

    // The 8 px grid.
    style.spacing.item_spacing = egui::vec2(SPACE_2, SPACE_2);
    style.spacing.button_padding = egui::vec2(SPACE_3, 7.0);
    style.spacing.menu_margin = egui::Margin::same(SPACE_2);
    style.spacing.window_margin = egui::Margin::same(SPACE_5);
    style.spacing.interact_size.y = 30.0;

    ctx.set_style(style);
}

/// An uppercase eyebrow — §5.4's instrument header, and the label above a
/// section anywhere else. Quiet by construction: small, tertiary, spaced.
pub fn eyebrow(ui: &mut egui::Ui, text: &str) {
    let spaced: String = text
        .to_uppercase()
        .chars()
        .flat_map(|c| [c, ' '])
        .collect::<String>()
        .trim_end()
        .to_string();
    ui.label(
        RichText::new(spaced)
            .small()
            .color(TEXT_TERTIARY)
            .strong(),
    );
}

/// The one-line hint under a title (§5.4).
pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(TEXT_SECONDARY));
}

/// Machine data — an address, a node id, a hash. Monospace and tertiary, as
/// §3 requires. Abbreviate addresses with `abbr_addr` first.
pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace().color(TEXT_TERTIARY)
}

/// The trust ramp of §4.3, and the roles of this room's `customRoles` table
/// land on it exactly: `guest` reads, `user` writes, `manager` publishes,
/// `admin` moderates, `superadmin` signs.
///
/// Colour on the TEXT, never a filled pill — the guide's "restraint over
/// decoration". Rendered bracketed, the canonical `abbrAddr [role]` shape.
pub fn role_tag(role: &str) -> RichText {
    let color = match role {
        "guest" => TEXT_TERTIARY,
        "user" => OK,
        "manager" => ACCENT,
        "admin" => WARN,
        "superadmin" => VIOLET,
        _ => TEXT_SECONDARY,
    };
    RichText::new(format!("[{role}]")).color(color).strong()
}

/// A card: `--bg-secondary`, `--border-subtle`, `--radius-md` (§5.1).
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(BG_SECONDARY)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(egui::Rounding::same(RADIUS_MD))
        .inner_margin(egui::Margin::same(SPACE_4))
        .show(ui, add)
        .inner
}

/// A stat: a mono value over a quiet label (§5.4).
pub fn stat(ui: &mut egui::Ui, label: &str, value: impl Into<String>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(
            RichText::new(value)
                .monospace()
                .size(17.0)
                .color(TEXT_PRIMARY),
        );
        ui.label(RichText::new(label).small().color(TEXT_TERTIARY));
    });
}

/// A destructive action: `--danger` **outline**, never filled (§5.2).
pub fn danger_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let button = egui::Button::new(RichText::new(label).color(DANGER))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::new(1.0_f32, DANGER.gamma_multiply(0.6)));
    ui.add(button)
}

/// The primary action of a view — the one place `--accent` fills a surface.
pub fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let button = egui::Button::new(RichText::new(label).color(BG_PRIMARY).strong())
        .fill(ACCENT)
        .stroke(Stroke::NONE);
    ui.add(button)
}

/// A hairline rule — the separator between sections, quieter than
/// `ui.separator()`, which draws at widget-stroke weight.
pub fn rule(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
}

/// An empty state: one sentence that teaches the ladder (§6).
pub fn empty_state(ui: &mut egui::Ui, sentence: &str) {
    ui.add_space(SPACE_2);
    ui.label(RichText::new(sentence).color(TEXT_SECONDARY));
    ui.add_space(SPACE_2);
}

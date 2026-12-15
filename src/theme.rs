//! Dark/black theme and small reusable widgets.

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Layout, Margin, RichText, Stroke,
    TextStyle, Ui,
};

// ---- Palette -------------------------------------------------------------
pub const BG: Color32 = Color32::from_rgb(4, 6, 10);
pub const HEADER_BG: Color32 = Color32::from_rgb(8, 11, 16);
pub const CARD: Color32 = Color32::from_rgb(12, 16, 23);
pub const CARD_BORDER: Color32 = Color32::from_rgb(27, 37, 52);
pub const INPUT_BG: Color32 = Color32::from_rgb(5, 8, 13);
pub const TERM_BG: Color32 = Color32::from_rgb(5, 7, 11);
pub const ROW_BG: Color32 = Color32::from_rgb(16, 22, 32);
pub const ROW_BORDER: Color32 = Color32::from_rgb(27, 37, 52);
pub const ACCENT: Color32 = Color32::from_rgb(96, 170, 255);
pub const ACCENT_BG: Color32 = Color32::from_rgb(17, 35, 58);
pub const ACCENT_BORDER: Color32 = Color32::from_rgb(42, 88, 140);
pub const TEXT: Color32 = Color32::from_rgb(233, 237, 243);
pub const MUTED: Color32 = Color32::from_rgb(140, 150, 167);
pub const DIM: Color32 = Color32::from_rgb(92, 101, 117);
pub const OUT_TEXT: Color32 = Color32::from_rgb(200, 207, 218);
pub const SUCCESS: Color32 = Color32::from_rgb(74, 222, 128);
pub const WARN: Color32 = Color32::from_rgb(251, 191, 36);
pub const ERROR: Color32 = Color32::from_rgb(248, 113, 113);
pub const INFO: Color32 = Color32::from_rgb(125, 211, 252);

pub fn rgba(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Applies the dark/black theme to the whole application.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(22.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::new(13.5, FontFamily::Proportional));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::new(11.5, FontFamily::Proportional));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));

        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.scroll.bar_width = 7.0;
        style.spacing.scroll.floating = true;
        style.interaction.selectable_labels = true;

        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.window_stroke = Stroke::new(1.0, CARD_BORDER);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = INPUT_BG;
        v.faint_bg_color = Color32::from_rgb(11, 15, 22);
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = WARN;
        v.error_fg_color = ERROR;
        v.selection.bg_fill = rgba(ACCENT, 70);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = Color32::from_rgb(15, 21, 31);
        w.noninteractive.weak_bg_fill = Color32::from_rgb(15, 21, 31);
        w.noninteractive.bg_stroke = Stroke::new(1.0, CARD_BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = CornerRadius::same(10);

        w.inactive.bg_fill = Color32::from_rgb(20, 27, 40);
        w.inactive.weak_bg_fill = Color32::from_rgb(20, 27, 40);
        w.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(38, 50, 69));
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = CornerRadius::same(10);

        w.hovered.bg_fill = Color32::from_rgb(28, 40, 58);
        w.hovered.weak_bg_fill = Color32::from_rgb(28, 40, 58);
        w.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(72, 96, 128));
        w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.hovered.corner_radius = CornerRadius::same(10);

        w.active.bg_fill = Color32::from_rgb(28, 46, 70);
        w.active.weak_bg_fill = Color32::from_rgb(28, 46, 70);
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.active.corner_radius = CornerRadius::same(10);

        w.open.bg_fill = Color32::from_rgb(22, 31, 46);
        w.open.weak_bg_fill = Color32::from_rgb(22, 31, 46);
        w.open.bg_stroke = Stroke::new(1.0, Color32::from_rgb(48, 64, 88));
        w.open.fg_stroke = Stroke::new(1.0, TEXT);
        w.open.corner_radius = CornerRadius::same(10);
    });
}

// ---- Widgets -------------------------------------------------------------

/// Coloured "pill" label (status badge).
pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(rgba(color, 26))
        .stroke(Stroke::new(1.0, rgba(color, 80)))
        .corner_radius(100)
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(text).size(10.5).strong().color(color))
                    .selectable(false)
                    .extend(),
            );
        });
}

/// Primary button (orange when enabled).
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> egui::Response {
    let (fill, fg) = if enabled {
        (ACCENT, Color32::from_rgb(5, 15, 30))
    } else {
        (Color32::from_rgb(27, 34, 46), DIM)
    };
    let btn = egui::Button::new(RichText::new(text).size(13.0).strong().color(fg))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(9)
        .min_size(egui::vec2(108.0, 30.0));
    ui.add_enabled(enabled, btn)
}

/// Secondary button (uses the theme widget colours, with hover).
pub fn secondary_button(ui: &mut Ui, text: &str) -> egui::Response {
    let btn = egui::Button::new(RichText::new(text).size(12.5).color(TEXT))
        .corner_radius(9)
        .min_size(egui::vec2(0.0, 30.0));
    ui.add(btn)
}

/// Cancel button (dark red).
pub fn danger_button(ui: &mut Ui, text: &str) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(text)
            .size(12.5)
            .strong()
            .color(Color32::from_rgb(252, 165, 165)),
    )
    .fill(Color32::from_rgb(46, 20, 24))
    .stroke(Stroke::new(1.0, Color32::from_rgb(127, 45, 52)))
    .corner_radius(9)
    .min_size(egui::vec2(88.0, 30.0));
    ui.add(btn)
}

/// Segment of a segmented control (mode selector).
pub fn segment_button(ui: &mut Ui, text: &str, selected: bool) -> egui::Response {
    let btn = if selected {
        egui::Button::new(RichText::new(text).size(12.0).strong().color(ACCENT))
            .fill(ACCENT_BG)
            .stroke(Stroke::new(1.0, ACCENT_BORDER))
            .corner_radius(8)
            .min_size(egui::vec2(0.0, 27.0))
    } else {
        egui::Button::new(RichText::new(text).size(12.0).color(MUTED))
            .fill(Color32::from_rgb(15, 21, 31))
            .stroke(Stroke::new(1.0, ROW_BORDER))
            .corner_radius(8)
            .min_size(egui::vec2(0.0, 27.0))
    };
    ui.add(btn)
}

/// Small orange pill for the step number in the card headers.
pub fn step_badge(ui: &mut Ui, step: &str) {
    egui::Frame::new()
        .fill(ACCENT_BG)
        .stroke(Stroke::new(1.0, ACCENT_BORDER))
        .corner_radius(7)
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(step).size(12.0).strong().color(ACCENT))
                    .selectable(false)
                    .extend(),
            );
        });
}

/// Card with a header: numbered badge + title + right-aligned content.
pub fn card_with_header<R>(
    ui: &mut Ui,
    step: &str,
    title: &str,
    header_right: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, CARD_BORDER))
        .corner_radius(14)
        .inner_margin(Margin::symmetric(16, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                step_badge(ui, step);
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(RichText::new(title).size(14.0).strong().color(TEXT))
                        .selectable(false)
                        .extend(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    header_right(ui);
                });
            });
            ui.add_space(4.0);
            body(ui)
        })
        .inner
}

/// Selectable row used in lists (ports, folders, files).
/// Returns the clickable response (with hover feedback).
pub fn row_frame<R>(
    ui: &mut Ui,
    selected: bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> (egui::Response, R) {
    let fill = if selected {
        Color32::from_rgb(19, 34, 56)
    } else {
        ROW_BG
    };
    let stroke = if selected {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, ROW_BORDER)
    };
    let inner = egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(10)
        .inner_margin(Margin::symmetric(11, 5))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui)
        });
    let resp = inner.response.interact(egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (resp, inner.inner)
}

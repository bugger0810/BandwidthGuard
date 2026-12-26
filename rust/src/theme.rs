//! Dark / light colour palettes and the egui style built from them.
//!
//! All colours of the UI come from the [`Palette`] struct. To tweak the look
//! of the app, change the values below.

use egui::{Color32, Context, FontFamily, FontId, Rounding, Stroke, TextStyle};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub bg: Color32,
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub danger: Color32,
    pub danger_hover: Color32,
    pub field: Color32,
    pub row_hover: Color32,
    pub selection: Color32,
    pub down: Color32,
    pub up: Color32,
    pub grid: Color32,
    pub graph_bg: Color32,
    pub switch_off: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const DARK: Palette = Palette {
    is_dark: true,
    bg: rgb(0x0f1115),
    card: rgb(0x171a21),
    border: rgb(0x262b36),
    text: rgb(0xe6e8ee),
    muted: rgb(0x8b93a7),
    accent: rgb(0x3b82f6),
    accent_hover: rgb(0x5b9bff),
    accent_pressed: rgb(0x2f6fe0),
    danger: rgb(0xef4444),
    danger_hover: rgb(0x7f2020),
    field: rgb(0x0f1218),
    row_hover: rgb(0x1d222c),
    selection: rgb(0x1e3a6e),
    down: rgb(0x4c9aff),
    up: rgb(0xffa14a),
    grid: rgb(0x252b37),
    graph_bg: rgb(0x12151b),
    switch_off: rgb(0x3a4152),
};

pub const LIGHT: Palette = Palette {
    is_dark: false,
    bg: rgb(0xf3f5f9),
    card: rgb(0xffffff),
    border: rgb(0xe1e5ed),
    text: rgb(0x1b1f2a),
    muted: rgb(0x6b7385),
    accent: rgb(0x2563eb),
    accent_hover: rgb(0x3b78f2),
    accent_pressed: rgb(0x1d4fc4),
    danger: rgb(0xdc2626),
    danger_hover: rgb(0xfee2e2),
    field: rgb(0xf6f8fb),
    row_hover: rgb(0xf1f4fa),
    selection: rgb(0xdbe8ff),
    down: rgb(0x2563eb),
    up: rgb(0xea7a12),
    grid: rgb(0xe7ebf2),
    graph_bg: rgb(0xf9fafc),
    switch_off: rgb(0xc3cad8),
};

/// Map a setting value ("auto" / "dark" / "light") to a palette.
pub fn resolve(name: &str) -> Palette {
    let resolved = if name == "auto" {
        crate::platform::detect_system_theme()
    } else {
        name
    };
    if resolved == "light" {
        LIGHT
    } else {
        DARK
    }
}

/// Apply the palette to the whole egui context.
pub fn apply(ctx: &Context, palette: &Palette) {
    let mut visuals = if palette.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = palette.bg;
    visuals.window_fill = palette.card;
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.window_rounding = Rounding::same(14.0);
    visuals.menu_rounding = Rounding::same(8.0);
    visuals.extreme_bg_color = palette.field;
    visuals.faint_bg_color = palette.field;
    visuals.override_text_color = Some(palette.text);
    visuals.selection.bg_fill = palette.selection;
    visuals.selection.stroke = Stroke::new(1.0_f32, palette.accent);
    visuals.hyperlink_color = palette.accent;

    let widgets = &mut visuals.widgets;
    for state in [&mut widgets.noninteractive, &mut widgets.inactive] {
        state.bg_fill = palette.field;
        state.weak_bg_fill = palette.field;
        state.bg_stroke = Stroke::new(1.0_f32, palette.border);
        state.fg_stroke = Stroke::new(1.0_f32, palette.text);
        state.rounding = Rounding::same(8.0);
    }
    widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.muted);
    widgets.hovered.bg_fill = palette.row_hover;
    widgets.hovered.weak_bg_fill = palette.row_hover;
    widgets.hovered.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    widgets.hovered.fg_stroke = Stroke::new(1.0_f32, palette.text);
    widgets.hovered.rounding = Rounding::same(8.0);
    widgets.active.bg_fill = palette.accent_pressed;
    widgets.active.weak_bg_fill = palette.accent_pressed;
    widgets.active.bg_stroke = Stroke::new(1.0_f32, palette.accent);
    widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    widgets.active.rounding = Rounding::same(8.0);
    widgets.open.bg_fill = palette.row_hover;
    widgets.open.weak_bg_fill = palette.row_hover;
    widgets.open.bg_stroke = Stroke::new(1.0_f32, palette.border);
    widgets.open.fg_stroke = Stroke::new(1.0_f32, palette.text);
    widgets.open.rounding = Rounding::same(8.0);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.interact_size.y = 34.0;
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = true;
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(22.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.5, FontFamily::Proportional),
    );
    ctx.set_style(style);
}

//! The egui user interface: program list, limit controls, active limits,
//! tray icon and the settings / about / error dialogs.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout,
    Margin, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, TextureHandle,
    TextureOptions, TopBottomPanel, Ui, Vec2,
};

use crate::engine::BandwidthEngine;
use crate::formatting::{
    bytes_per_s_to_mbit, bytes_per_s_to_mbyte, format_bytes, format_limit, format_number,
    parse_number, to_mbit, UNIT_MBIT, UNIT_MBYTE,
};
use crate::i18n::{self, t, tf, LANGUAGES};
use crate::platform::{self, ProcessGroup};
use crate::settings::Settings;
use crate::theme::{self, Palette};
use crate::tray::{Tray, TrayEvent};
use crate::widgets::{card_frame, paint_badge, Switch, TrafficGraph, GRAPH_SAMPLES};
use crate::{APP_NAME, GITHUB_URL, VERSION};

const TICK: Duration = Duration::from_millis(500);
const PROCESS_REFRESH: Duration = Duration::from_secs(4);
const MAX_VISIBLE_NAME_CHARS: usize = 38;

pub fn run(settings: Settings, start_hidden: bool) -> Result<(), String> {
    let (rgba, width, height) = load_icon();
    let icon = egui::IconData {
        rgba: rgba.clone(),
        width,
        height,
    };

    // Create the tray icon before the window: a hidden start is only safe when a
    // tray icon exists to bring the window back. Without a tray the window is
    // always shown, so the app can never run invisible.
    let tray = Tray::create(rgba.clone(), width, height);
    if let Some(tray) = &tray {
        tray.set_texts(&t("tray.open"), &t("tray.stop"), &t("tray.quit"));
        tray.set_tooltip(&t("tray.idle"));
    }
    let start_hidden = start_hidden && tray.is_some();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([settings.window_width as f32, settings.window_height as f32])
            .with_min_inner_size([980.0, 600.0])
            .with_icon(icon)
            .with_visible(!start_hidden),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            Ok(Box::new(App::new(cc, settings, &rgba, width, height, tray)) as Box<dyn eframe::App>)
        }),
    )
    .map_err(|e| e.to_string())
}

fn load_icon() -> (Vec<u8>, u32, u32) {
    match image::load_from_memory(include_bytes!("../assets/icon.png")) {
        Ok(image) => {
            let rgba = image.to_rgba8();
            let (width, height) = rgba.dimensions();
            (rgba.into_raw(), width, height)
        }
        Err(_) => (vec![59, 130, 246, 255], 1, 1),
    }
}

fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "dejavu".to_owned(),
        FontData::from_static(include_bytes!("../assets/DejaVuSans.ttf")),
    );
    // DejaVu Sans covers Latin (including Turkish), Cyrillic and symbols.
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.insert(0, "dejavu".to_owned());
    }
    if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
        family.push("dejavu".to_owned());
    }
    ctx.set_fonts(fonts);
}

#[derive(Clone)]
struct CardState {
    name: String,
    key: String,
    limit_mbit: Option<f64>,
    limit_text: String,
    value: f64,
    unit: String,
    measure_only: bool,
    last_in: u64,
    last_out: u64,
    down_rate: f32,
    up_rate: f32,
    down_hist: VecDeque<f32>,
    up_hist: VecDeque<f32>,
}

impl CardState {
    fn new(
        name: &str,
        limit_mbit: Option<f64>,
        limit_text: String,
        value: f64,
        unit: &str,
        measure_only: bool,
    ) -> Self {
        Self {
            name: name.to_string(),
            key: name.to_lowercase(),
            limit_mbit,
            limit_text,
            value,
            unit: unit.to_string(),
            measure_only,
            last_in: 0,
            last_out: 0,
            down_rate: 0.0,
            up_rate: 0.0,
            down_hist: VecDeque::from(vec![0.0; GRAPH_SAMPLES]),
            up_hist: VecDeque::from(vec![0.0; GRAPH_SAMPLES]),
        }
    }

    fn reconfigure(
        &mut self,
        limit_mbit: Option<f64>,
        limit_text: String,
        value: f64,
        unit: &str,
        measure_only: bool,
    ) {
        self.limit_mbit = limit_mbit;
        self.limit_text = limit_text;
        self.value = value;
        self.unit = unit.to_string();
        self.measure_only = measure_only;
        self.last_in = 0;
        self.last_out = 0;
        self.down_rate = 0.0;
        self.up_rate = 0.0;
        self.down_hist = VecDeque::from(vec![0.0; GRAPH_SAMPLES]);
        self.up_hist = VecDeque::from(vec![0.0; GRAPH_SAMPLES]);
    }
}

pub struct App {
    settings: Settings,
    engine: BandwidthEngine,
    palette: Palette,
    logo: TextureHandle,

    selected: Option<String>,
    search: String,
    only_net: bool,
    limit_text: String,
    unit: String,
    measure_only: bool,

    processes: Vec<ProcessGroup>,
    filtered: Vec<ProcessGroup>,
    cards: Vec<CardState>,

    last_tick: Instant,
    last_process_refresh: Instant,

    show_settings: bool,
    show_about: bool,
    settings_autostart: bool,
    error_dialog: Option<String>,

    tray: Option<Tray>,
    tray_notified: bool,
    tray_tooltip: String,
    quitting: bool,

    first_frame: bool,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        settings: Settings,
        icon_rgba: &[u8],
        icon_width: u32,
        icon_height: u32,
        tray: Option<Tray>,
    ) -> Self {
        let ctx = &cc.egui_ctx;
        install_fonts(ctx);
        let palette = theme::resolve(&settings.theme);
        theme::apply(ctx, &palette);

        let color_image =
            egui::ColorImage::from_rgba_unmultiplied([icon_width as usize, icon_height as usize], icon_rgba);
        let logo = ctx.load_texture("logo", color_image, TextureOptions::LINEAR);

        let selected = if settings.last_process.is_empty() {
            None
        } else {
            Some(settings.last_process.clone())
        };
        let processes = platform::list_process_groups();

        let mut app = Self {
            selected,
            search: String::new(),
            only_net: true,
            limit_text: format_number(settings.limit),
            unit: settings.unit.clone(),
            measure_only: settings.measure_only,
            processes,
            filtered: Vec::new(),
            cards: Vec::new(),
            last_tick: Instant::now(),
            last_process_refresh: Instant::now(),
            show_settings: false,
            show_about: false,
            settings_autostart: false,
            error_dialog: None,
            tray,
            tray_notified: false,
            tray_tooltip: String::new(),
            quitting: false,
            first_frame: true,
            settings,
            engine: BandwidthEngine::new(),
            palette,
            logo,
        };
        app.apply_filter();
        app
    }

    // ------------------------------------------------------------------ state
    fn refresh_processes(&mut self) {
        self.processes = platform::list_process_groups();
        self.apply_filter();
    }

    fn apply_filter(&mut self) {
        let needle = self.search.trim().to_lowercase();
        let selected_key = self.selected.as_deref().unwrap_or("").to_lowercase();
        let mut rows: Vec<ProcessGroup> = self
            .processes
            .iter()
            .filter(|group| {
                let key = group.name.to_lowercase();
                if !needle.is_empty() && !key.contains(&needle) {
                    return false;
                }
                if self.only_net
                    && group.connections == 0
                    && key != selected_key
                    && !self.cards.iter().any(|c| c.key == key)
                {
                    return false;
                }
                true
            })
            .cloned()
            .collect();
        rows.sort_by(|a, b| {
            b.connections
                .cmp(&a.connections)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        self.filtered = rows;
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick).as_secs_f64().max(1e-3);
        self.last_tick = now;

        if let Some(message) = self.engine.take_error() {
            self.engine.stop();
            self.cards.clear();
            self.error_dialog = Some(tf("err.stopped", &[("error", &message)]));
            self.apply_filter();
            return;
        }
        if self.cards.is_empty() {
            return;
        }

        let snapshots = self.engine.snapshot();
        let mut total_down = 0.0f64;
        let mut total_up = 0.0f64;
        for card in &mut self.cards {
            let (downloaded, uploaded) = snapshots
                .get(&card.key)
                .copied()
                .unwrap_or((card.last_in, card.last_out));
            let down_rate = (downloaded.saturating_sub(card.last_in)) as f64 / elapsed;
            let up_rate = (uploaded.saturating_sub(card.last_out)) as f64 / elapsed;
            card.last_in = downloaded;
            card.last_out = uploaded;
            card.down_rate = bytes_per_s_to_mbit(down_rate) as f32;
            card.up_rate = bytes_per_s_to_mbit(up_rate) as f32;
            card.down_hist.push_back(card.down_rate);
            card.up_hist.push_back(card.up_rate);
            total_down += down_rate;
            total_up += up_rate;
        }

        let tooltip = tf(
            "tray.active",
            &[
                ("count", &self.cards.len().to_string()),
                ("down", &format!("{:.1} Mbit/s", bytes_per_s_to_mbit(total_down))),
                ("up", &format!("{:.1} Mbit/s", bytes_per_s_to_mbit(total_up))),
            ],
        );
        if tooltip != self.tray_tooltip {
            self.tray_tooltip = tooltip;
            if let Some(tray) = &self.tray {
                tray.set_tooltip(&self.tray_tooltip);
            }
        }
    }

    fn start_rule(&mut self) {
        let Some(name) = self.selected.clone() else {
            self.error_dialog = Some(t("err.no_sel"));
            return;
        };
        let Some(value) = parse_number(&self.limit_text).filter(|v| *v > 0.0) else {
            self.error_dialog = Some(t("err.bad_limit"));
            return;
        };
        let measure_only = self.measure_only;
        let limit_mbit = if measure_only {
            None
        } else {
            Some(to_mbit(value, &self.unit))
        };
        if let Err(error) = self.engine.add_rule(&name, limit_mbit) {
            self.error_dialog = Some(tf("err.start", &[("error", &error)]));
            return;
        }
        let limit_text = format_limit(value, &self.unit);
        let key = name.to_lowercase();
        if let Some(card) = self.cards.iter_mut().find(|c| c.key == key) {
            card.reconfigure(limit_mbit, limit_text, value, &self.unit, measure_only);
        } else {
            self.cards
                .push(CardState::new(&name, limit_mbit, limit_text, value, &self.unit, measure_only));
        }
        if self.cards.len() == 1 {
            self.last_tick = Instant::now();
        }
        if let Some(tray) = &self.tray {
            tray.set_stop_enabled(true);
            tray.set_tooltip(&t("tray.idle"));
        }
        self.tray_tooltip.clear();
        self.apply_filter();
    }

    fn stop_rule(&mut self, key: &str) {
        if let Some(index) = self.cards.iter().position(|c| c.key == key) {
            let card = self.cards.remove(index);
            self.engine.remove_rule(&card.name);
        }
        self.after_rules_changed();
    }

    fn stop_all(&mut self) {
        self.engine.stop();
        self.cards.clear();
        self.after_rules_changed();
    }

    fn after_rules_changed(&mut self) {
        if let Some(tray) = &self.tray {
            tray.set_stop_enabled(!self.cards.is_empty());
            tray.set_tooltip(&t("tray.idle"));
        }
        self.tray_tooltip.clear();
        self.apply_filter();
    }

    fn set_language(&mut self, code: &str) {
        self.settings.language = code.to_string();
        i18n::set_language(code);
        if let Some(tray) = &self.tray {
            tray.set_texts(&t("tray.open"), &t("tray.stop"), &t("tray.quit"));
            tray.set_tooltip(&t("tray.idle"));
        }
        self.tray_tooltip.clear();
    }

    fn set_theme(&mut self, ctx: &Context, name: &str) {
        self.settings.theme = name.to_string();
        self.palette = theme::resolve(name);
        theme::apply(ctx, &self.palette);
        platform::set_dark_titlebar(APP_NAME, self.palette.is_dark);
    }

    fn set_autostart(&mut self, enabled: bool) -> bool {
        let ok = if enabled {
            platform::autostart::enable()
        } else {
            platform::autostart::disable()
        };
        if !ok {
            self.error_dialog = Some(t("err.autostart"));
        }
        ok
    }

    fn save_settings(&mut self, ctx: &Context) {
        let size = ctx.input(|i| i.viewport().inner_rect.map(|r| r.size()));
        if let Some(size) = size {
            if size.x >= 640.0 && size.y >= 480.0 {
                self.settings.window_width = size.x.round() as u32;
                self.settings.window_height = size.y.round() as u32;
            }
        }
        if let Some(value) = parse_number(&self.limit_text).filter(|v| *v > 0.0) {
            self.settings.limit = value;
        }
        self.settings.unit = self.unit.clone();
        self.settings.measure_only = self.measure_only;
        self.settings.last_process = self.selected.clone().unwrap_or_default();
        self.settings = self.settings.clone().sanitized();
        self.settings.save();
    }

    // ------------------------------------------------------------------ events
    fn handle_close_and_tray(&mut self, ctx: &Context) {
        if !self.first_frame {
            for event in self.tray.as_ref().map(|t| t.poll()).unwrap_or_default() {
                match event {
                    TrayEvent::Open => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    TrayEvent::StopAll => self.stop_all(),
                    TrayEvent::Quit => {
                        self.quitting = true;
                        self.engine.stop();
                        self.save_settings(ctx);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
        }

        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested && !self.quitting {
            let minimize =
                self.settings.minimize_to_tray_on_close && self.tray.is_some() && !self.error_dialog.is_some();
            if minimize {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                if !self.tray_notified {
                    self.tray_notified = true;
                    platform::notify(&t("tray.hidden_title"), &t("tray.hidden_msg"));
                }
            } else {
                self.quitting = true;
                self.engine.stop();
                self.save_settings(ctx);
            }
        }
    }

    // ------------------------------------------------------------------ drawing
    fn header(&mut self, ui: &mut Ui) {
        let p = self.palette;
        ui.horizontal(|ui| {
            ui.add(
                egui::Image::from_texture(&self.logo)
                    .fit_to_exact_size(Vec2::new(44.0, 44.0)),
            );
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.label(RichText::new("BandwidthGuard").size(22.0).color(p.text));
                ui.label(RichText::new(t("tagline")).size(12.5).color(p.muted));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let settings_clicked = icon_button(ui, "⚙", &t("btn.settings"), &p).clicked();
                let about_clicked = icon_button(ui, "ℹ", &t("btn.about"), &p).clicked();
                if settings_clicked {
                    self.settings_autostart = platform::autostart::is_enabled();
                    self.show_settings = true;
                }
                if about_clicked {
                    self.show_about = true;
                }
            });
        });
    }

    fn programs_card(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let full_height = ui.available_height();
        card_frame(&p).show(ui, |ui| {
            ui.set_min_height(full_height - 2.0);
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("proc.title")).size(15.5).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = egui::Button::new(RichText::new(t("proc.refresh")).size(12.5).color(p.muted))
                        .fill(p.field)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .rounding(Rounding::same(8.0));
                    if ui.add(button).clicked() {
                        self.refresh_processes();
                    }
                });
            });

            // Search field
            let search_changed = field_frame(&p)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .frame(false)
                            .hint_text(RichText::new(t("proc.search")).color(p.muted))
                            .desired_width(f32::INFINITY)
                            .text_color(p.text),
                    )
                })
                .inner
                .changed();
            if search_changed {
                self.apply_filter();
            }

            // "Only programs with network connections"
            let only_net_changed = ui
                .horizontal(|ui| {
                    let changed = ui.add(Switch::new(&mut self.only_net)).changed();
                    ui.label(RichText::new(t("proc.only_net")).size(12.5).color(p.muted));
                    changed
                })
                .inner;
            if only_net_changed {
                self.apply_filter();
            }

            // Column headers
            let (header_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
            let painter = ui.painter();
            let small = FontId::proportional(11.5);
            painter.text(
                Pos2::new(header_rect.left() + 10.0, header_rect.center().y),
                Align2::LEFT_CENTER,
                t("proc.col_name"),
                small.clone(),
                p.muted,
            );
            painter.text(
                Pos2::new(header_rect.right() - 128.0, header_rect.center().y),
                Align2::CENTER_CENTER,
                t("proc.col_inst"),
                small.clone(),
                p.muted,
            );
            painter.text(
                Pos2::new(header_rect.right() - 42.0, header_rect.center().y),
                Align2::CENTER_CENTER,
                t("proc.col_conn"),
                small,
                p.muted,
            );
            painter.line_segment(
                [
                    Pos2::new(header_rect.left(), header_rect.bottom() - 1.0),
                    Pos2::new(header_rect.right(), header_rect.bottom() - 1.0),
                ],
                Stroke::new(1.0_f32, p.border),
            );

            // Program list
            let mut new_selection: Option<String> = None;
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.filtered.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(t("proc.empty")).size(12.5).color(p.muted));
                        });
                    }
                    for group in &self.filtered {
                        let key = group.name.to_lowercase();
                        let is_selected = self.selected.as_deref().map(|s| s.to_lowercase()) == Some(key.clone());
                        let is_limited = self.cards.iter().any(|c| c.key == key);
                        if process_row(ui, &p, group, is_selected, is_limited) {
                            new_selection = Some(group.name.clone());
                        }
                    }
                });

            if let Some(name) = new_selection {
                let key = name.to_lowercase();
                if self.selected.as_deref().map(|s| s.to_lowercase()).as_deref() != Some(key.as_str()) {
                    self.selected = Some(name);
                    if let Some(card) = self.cards.iter().find(|c| c.key == key) {
                        // Show the settings of the existing limit.
                        self.limit_text = format_number(card.value);
                        self.unit = card.unit.clone();
                        self.measure_only = card.measure_only;
                    }
                }
            }
        });
    }

    fn control_card(&mut self, ui: &mut Ui) {
        let p = self.palette;
        card_frame(&p).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(t("ctl.title")).size(15.5).color(p.text));
            ui.add_space(2.0);
            ui.label(RichText::new(t("ctl.selected")).size(11.5).color(p.muted));
            match &self.selected {
                Some(name) => {
                    ui.label(RichText::new(name).size(15.5).color(p.text));
                }
                None => {
                    ui.label(RichText::new(t("ctl.none")).size(15.0).color(p.muted));
                }
            }
            ui.add_space(4.0);
            ui.label(RichText::new(t("ctl.limit")).size(11.5).color(p.muted));

            ui.horizontal(|ui| {
                field_frame(&p).show(ui, |ui| {
                    ui.set_width(76.0);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.limit_text)
                            .frame(false)
                            .desired_width(f32::INFINITY)
                            .text_color(p.text),
                    );
                    // Only digits and one decimal separator (comma or dot).
                    if response.changed() {
                        let cleaned: String = self
                            .limit_text
                            .chars()
                            .filter(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
                            .take(8)
                            .collect();
                        if cleaned != self.limit_text {
                            self.limit_text = cleaned;
                        }
                    }
                });

                // Segmented unit selector: [ Mbit/s | MB/s ]
                for (index, (unit, label)) in [(UNIT_MBIT, "Mbit/s"), (UNIT_MBYTE, "MB/s")]
                    .into_iter()
                    .enumerate()
                {
                    let active = self.unit == unit;
                    let rounding = if index == 0 {
                        Rounding {
                            nw: 8.0,
                            sw: 8.0,
                            ne: 0.0,
                            se: 0.0,
                        }
                    } else {
                        Rounding {
                            nw: 0.0,
                            sw: 0.0,
                            ne: 8.0,
                            se: 8.0,
                        }
                    };
                    let button = egui::Button::new(
                        RichText::new(label)
                            .size(13.5)
                            .color(if active { Color32::WHITE } else { p.text }),
                    )
                    .fill(if active { p.accent } else { p.field })
                    .stroke(Stroke::new(1.0_f32, if active { p.accent } else { p.border }))
                    .rounding(rounding)
                    .min_size(Vec2::new(64.0, 36.0));
                    if ui.add(button).clicked() && !active {
                        if let Some(value) = parse_number(&self.limit_text) {
                            let converted = if unit == UNIT_MBIT { value * 8.0 } else { value / 8.0 };
                            self.limit_text = format_number((converted * 100.0).round() / 100.0);
                        }
                        self.unit = unit.to_string();
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.add(Switch::new(&mut self.measure_only));
                ui.label(RichText::new(t("ctl.measure_only")).size(12.5).color(p.muted));
            });

            let already = self
                .selected
                .as_deref()
                .map(|s| self.cards.iter().any(|c| c.key == s.to_lowercase()))
                .unwrap_or(false);
            let label = if already { t("ctl.update") } else { t("ctl.start") };
            let enabled = self.selected.is_some();
            let button = egui::Button::new(RichText::new(label).size(15.0).color(Color32::WHITE))
                .fill(if enabled { p.accent } else { p.border })
                .stroke(Stroke::NONE)
                .rounding(Rounding::same(8.0))
                .min_size(Vec2::new(ui.available_width(), 44.0));
            let clicked = ui.add_enabled(enabled, button).clicked();
            if clicked {
                self.start_rule();
            }
        });
    }

    fn rules_card(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let height = ui.available_height();
        card_frame(&p).show(ui, |ui| {
            ui.set_min_height(height - 2.0);
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(t("rules.title")).size(15.5).color(p.text));

            if self.cards.is_empty() {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(t("rules.empty")).size(13.0).color(p.muted));
                });
                return;
            }

            let mut stop_key: Option<String> = None;
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for card in &self.cards {
                        if rule_card(ui, &p, card) {
                            stop_key = Some(card.key.clone());
                        }
                        ui.add_space(10.0);
                    }
                });
            if let Some(key) = stop_key {
                self.stop_rule(&key);
            }
        });
    }

    fn right_panel(&mut self, ui: &mut Ui) {
        self.control_card(ui);
        ui.add_space(6.0);
        self.rules_card(ui);
    }

    // ------------------------------------------------------------------ dialogs
    fn modals(&mut self, ctx: &Context) {
        if self.show_settings || self.show_about || self.error_dialog.is_some() {
            dim_backdrop(ctx);
        }
        if self.show_settings {
            self.settings_modal(ctx);
        }
        if self.show_about {
            self.about_modal(ctx);
        }
        if let Some(message) = self.error_dialog.clone() {
            let mut open = true;
            egui::Window::new(t("err.title"))
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(modal_frame(ctx))
                .show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(RichText::new(t("err.title")).size(17.0).color(self.palette.text));
                    ui.add_space(6.0);
                    ui.label(RichText::new(&message).size(13.5).color(self.palette.text));
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new(t("btn.close")).color(Color32::WHITE))
                                    .fill(self.palette.accent)
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::same(8.0))
                                    .min_size(Vec2::new(110.0, 36.0)),
                            )
                            .clicked()
                        {
                            open = false;
                        }
                    });
                });
            if !open {
                self.error_dialog = None;
            }
        }
    }

    fn settings_modal(&mut self, ctx: &Context) {
        let p = self.palette;
        let mut open = self.show_settings;
        let mut new_language: Option<String> = None;
        let mut new_theme: Option<String> = None;
        let mut new_autostart: Option<bool> = None;
        let mut minimize_to_tray = self.settings.minimize_to_tray_on_close;
        let mut start_minimized = self.settings.start_minimized;
        let mut autostart = self.settings_autostart;

        let current_lang = i18n::current_language();
        let lang_label = if self.settings.language == "auto" {
            t("set.language_auto")
        } else {
            i18n::language_name(&current_lang).to_string()
        };
        let theme_label = match self.settings.theme.as_str() {
            "dark" => t("set.theme_dark"),
            "light" => t("set.theme_light"),
            _ => t("set.theme_auto"),
        };

        egui::Window::new(t("set.title"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(modal_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new(t("set.title")).size(20.0).color(p.text));
                ui.add_space(8.0);

                // Language
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("set.language")).size(13.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("lang_combo")
                            .width(190.0)
                            .selected_text(RichText::new(lang_label.clone()).color(p.text))
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(self.settings.language == "auto", t("set.language_auto"))
                                    .clicked()
                                {
                                    new_language = Some("auto".to_string());
                                }
                                for (code, name) in LANGUAGES {
                                    if ui
                                        .selectable_label(self.settings.language == *code, *name)
                                        .clicked()
                                    {
                                        new_language = Some(code.to_string());
                                    }
                                }
                            });
                    });
                });

                // Appearance
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("set.theme")).size(13.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("theme_combo")
                            .width(190.0)
                            .selected_text(RichText::new(theme_label.clone()).color(p.text))
                            .show_ui(ui, |ui| {
                                for (value, key) in [
                                    ("auto", "set.theme_auto"),
                                    ("dark", "set.theme_dark"),
                                    ("light", "set.theme_light"),
                                ] {
                                    if ui
                                        .selectable_label(self.settings.theme == value, t(key))
                                        .clicked()
                                    {
                                        new_theme = Some(value.to_string());
                                    }
                                }
                            });
                    });
                });

                ui.add_space(4.0);
                // Start with Windows / start automatically on Linux
                let autostart_label = platform_text("set.autostart", "set.autostart_unix");
                let autostart_tip = platform_text("set.autostart_tip", "set.autostart_tip_unix");
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(autostart_label).size(13.5).color(p.text));
                        ui.label(RichText::new(autostart_tip).size(11.5).color(p.muted));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(Switch::new(&mut autostart)).changed() {
                            new_autostart = Some(autostart);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("set.tray_close")).size(13.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(Switch::new(&mut minimize_to_tray));
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t("set.start_min")).size(13.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(Switch::new(&mut start_minimized));
                    });
                });

                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new(t("btn.close")).color(Color32::WHITE))
                                .fill(p.accent)
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(8.0))
                                .min_size(Vec2::new(100.0, 36.0)),
                        )
                        .clicked()
                    {
                        open = false;
                    }
                });
            });

        if let Some(code) = new_language.clone() {
            self.settings_autostart = autostart;
            self.set_language(&code);
        }
        if let Some(name) = new_theme.clone() {
            self.settings_autostart = autostart;
            self.set_theme(ctx, &name);
        }
        if let Some(enabled) = new_autostart {
            if self.set_autostart(enabled) {
                self.settings_autostart = enabled;
            }
        } else if new_language.is_none() && new_theme.is_none() {
            self.settings_autostart = autostart;
        }
        self.settings.minimize_to_tray_on_close = minimize_to_tray;
        self.settings.start_minimized = start_minimized;
        self.show_settings = open;
    }

    fn about_modal(&mut self, ctx: &Context) {
        let p = self.palette;
        let mut open = self.show_about;
        egui::Window::new(t("about.title"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(modal_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.vertical_centered(|ui| {
                    ui.add(
                        egui::Image::from_texture(&self.logo)
                            .fit_to_exact_size(Vec2::new(76.0, 76.0)),
                    );
                    ui.label(RichText::new("BandwidthGuard").size(20.0).color(p.text));
                    ui.label(RichText::new(tf("about.version", &[("version", VERSION)])).size(12.0).color(p.muted));
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(platform_text("about.text", "about.text_unix"))
                            .size(13.0)
                            .color(p.text),
                    );
                    ui.label(RichText::new(t("about.vibe")).size(12.0).color(p.muted));
                    ui.label(RichText::new(t("about.license")).size(12.0).color(p.muted));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new(t("about.github")).color(p.text))
                                    .fill(p.field)
                                    .stroke(Stroke::new(1.0_f32, p.border))
                                    .rounding(Rounding::same(8.0)),
                            )
                            .clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(GITHUB_URL));
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new(t("btn.close")).color(Color32::WHITE))
                                    .fill(p.accent)
                                    .stroke(Stroke::NONE)
                                    .rounding(Rounding::same(8.0)),
                            )
                            .clicked()
                        {
                            open = false;
                        }
                    });
                });
            });
        self.show_about = open;
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("bg_palette"), self.palette));

        if self.first_frame {
            self.first_frame = false;
            platform::set_dark_titlebar(APP_NAME, self.palette.is_dark);
        }

        self.handle_close_and_tray(ctx);

        let now = Instant::now();
        if now.duration_since(self.last_tick) >= TICK {
            self.tick();
            self.last_tick = now;
        }
        if now.duration_since(self.last_process_refresh) >= PROCESS_REFRESH {
            self.refresh_processes();
            self.last_process_refresh = now;
        }
        ctx.request_repaint_after(Duration::from_millis(250));

        let p = self.palette;
        let transparent = Frame::none().fill(p.bg);

        TopBottomPanel::top("header")
            .frame(transparent.inner_margin(Margin {
                left: 24.0,
                right: 24.0,
                top: 18.0,
                bottom: 4.0,
            }))
            .show(ctx, |ui| self.header(ui));

        let screen_width = ctx.screen_rect().width();
        let left_width = (screen_width * 0.46).clamp(410.0, 620.0);

        egui::SidePanel::left("programs")
            .resizable(false)
            .exact_width(left_width)
            .frame(transparent.inner_margin(Margin {
                left: 24.0,
                right: 10.0,
                top: 8.0,
                bottom: 22.0,
            }))
            .show(ctx, |ui| self.programs_card(ui));

        egui::CentralPanel::default()
            .frame(transparent.inner_margin(Margin {
                left: 10.0,
                right: 24.0,
                top: 8.0,
                bottom: 22.0,
            }))
            .show(ctx, |ui| self.right_panel(ui));

        self.modals(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.engine.stop();
        self.settings.clone().sanitized().save();
    }
}

// ---------------------------------------------------------------------- helpers

/// Pick a translated text: the Windows key on Windows, the other key elsewhere.
fn platform_text(windows_key: &str, other_key: &str) -> String {
    t(if cfg!(windows) { windows_key } else { other_key })
}

fn modal_frame(ctx: &Context) -> Frame {
    let p = ctx
        .data(|d| d.get_temp::<Palette>(egui::Id::new("bg_palette")))
        .unwrap_or(theme::DARK);
    Frame::popup(&ctx.style())
        .fill(p.card)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(14.0))
        .inner_margin(Margin::same(22.0))
}

fn dim_backdrop(ctx: &Context) {
    egui::Area::new(egui::Id::new("modal_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(Pos2::ZERO)
        .show(ctx, |ui| {
            let rect = ctx.screen_rect();
            ui.allocate_rect(rect, Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, Rounding::ZERO, Color32::from_black_alpha(130));
        });
}

fn field_frame(palette: &Palette) -> Frame {
    Frame::none()
        .fill(palette.field)
        .rounding(Rounding::same(8.0))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10.0, 8.0))
}

fn icon_button(ui: &mut Ui, icon: &str, tooltip: &str, palette: &Palette) -> egui::Response {
    let response = ui.add(
        egui::Button::new(RichText::new(icon).size(17.0).color(palette.muted))
            .frame(false)
            .min_size(Vec2::new(34.0, 34.0)),
    );
    response.on_hover_text(tooltip)
}

fn truncate_name(name: &str) -> String {
    if name.chars().count() <= MAX_VISIBLE_NAME_CHARS {
        name.to_string()
    } else {
        let mut text: String = name.chars().take(MAX_VISIBLE_NAME_CHARS - 1).collect();
        text.push('…');
        text
    }
}

/// One row of the program list. Returns true when it was clicked.
fn process_row(
    ui: &mut Ui,
    palette: &Palette,
    group: &ProcessGroup,
    selected: bool,
    limited: bool,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        if selected {
            painter.rect_filled(rect, Rounding::same(8.0), palette.selection);
        } else if response.hovered() {
            painter.rect_filled(rect, Rounding::same(8.0), palette.row_hover);
        }
        let badge = Rect::from_min_size(
            Pos2::new(rect.left() + 10.0, rect.center().y - 10.0),
            Vec2::new(20.0, 20.0),
        );
        paint_badge(&painter, badge, &group.name);
        let name_color = if limited { palette.accent } else { palette.text };
        painter.text(
            Pos2::new(rect.left() + 40.0, rect.center().y),
            Align2::LEFT_CENTER,
            truncate_name(&group.name),
            FontId::proportional(13.5),
            name_color,
        );
        painter.text(
            Pos2::new(rect.right() - 128.0, rect.center().y),
            Align2::CENTER_CENTER,
            group.instances.to_string(),
            FontId::proportional(13.0),
            palette.muted,
        );
        painter.text(
            Pos2::new(rect.right() - 42.0, rect.center().y),
            Align2::CENTER_CENTER,
            group.connections.to_string(),
            FontId::proportional(13.0),
            palette.muted,
        );
    }
    response.clicked()
}

/// One card of the active-limits list. Returns true when "Stop" was clicked.
fn rule_card(ui: &mut Ui, palette: &Palette, card: &CardState) -> bool {
    let mut stop_clicked = false;
    let p = *palette;
    let limit_label = if card.limit_mbit.is_some() {
        tf("traf.limit", &[("value", &card.limit_text)])
    } else {
        String::new()
    };
    Frame::none()
        .fill(p.graph_bg)
        .rounding(Rounding::same(12.0))
        .stroke(Stroke::new(1.0_f32, p.border))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (badge, _) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
                paint_badge(ui.painter(), badge, &card.name);
                ui.label(RichText::new(&card.name).size(15.0).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let stop = egui::Button::new(RichText::new(t("ctl.stop")).size(12.5).color(p.danger))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0_f32, p.danger))
                        .rounding(Rounding::same(8.0));
                    if ui.add(stop).clicked() {
                        stop_clicked = true;
                    }
                    let chip_text = if card.measure_only {
                        t("rules.measuring")
                    } else {
                        card.limit_text.clone()
                    };
                    Frame::none()
                        .fill(p.field)
                        .rounding(Rounding::same(8.0))
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .inner_margin(Margin::symmetric(9.0, 4.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new(chip_text).size(12.0).color(p.accent));
                        });
                });
            });

            ui.horizontal(|ui| {
                let down_bytes = (card.down_rate as f64) * 1_000_000.0 / 8.0;
                let up_bytes = (card.up_rate as f64) * 1_000_000.0 / 8.0;
                ui.label(
                    RichText::new(format!(
                        "↓ {:.2} Mbit/s  ·  {:.2} MB/s",
                        card.down_rate,
                        bytes_per_s_to_mbyte(down_bytes)
                    ))
                    .size(15.5)
                    .color(p.down),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("↑ {:.2} Mbit/s", card.up_rate))
                        .size(15.5)
                        .color(p.up),
                );
                let _ = up_bytes;
            });

            let totals = format!(
                "↓ {}   ↑ {}",
                format_bytes(card.last_in as f64),
                format_bytes(card.last_out as f64)
            );
            ui.label(
                RichText::new(tf("traf.total", &[("value", &totals)]))
                    .size(12.0)
                    .color(p.muted),
            );

            ui.add(TrafficGraph {
                down: &card.down_hist,
                up: &card.up_hist,
                limit_mbit: card.limit_mbit,
                limit_text: &limit_label,
                palette: p,
            });
        });
    stop_clicked
}

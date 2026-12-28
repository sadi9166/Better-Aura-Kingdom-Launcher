//! Full 7-tab Options modal for the native `egui` launcher:
//! Video, Audio, Language, Accounts, Game, Themes, About.

use crate::assets::AssetCache;
use crate::prefs::LauncherPrefs;
use crate::renderer::RendererChoice;
use crate::celestial::{self, CelestialVariant};
use akos_core::accounts::ProfileInfo;
use akos_core::ini::{self, AUDIO_DEFAULT, LANGUAGES, RESOLUTIONS};
use akos_core::self_update::{ReleaseInfo, UpdateCheckResult, UpdateMode, UpdatePrefs};
use akos_core::server::ClientKind;
use akos_core::theme::{self, THEMES};
use akos_core::tweaks::{self, AkFixConfig};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId,
    Layout, Rect, Sense, Stroke, StrokeKind, Ui,
};
use std::collections::HashMap;

pub const DISCORD_URL: &str = "https://discord.com/users/250930704911826944";
pub const GITHUB_URL: &str = "https://github.com/sadi9166/Better-Aura-Kingdom-Launcher";
pub const KOFI_URL: &str = "https://ko-fi.com/sadi9166";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptTab {
    Video,
    Audio,
    Language,
    Accounts,
    Game,
    Tweaks,
    Themes,
    About,
}

impl OptTab {
    pub const ALL: [Self; 8] = [
        Self::Video,
        Self::Audio,
        Self::Language,
        Self::Accounts,
        Self::Game,
        Self::Tweaks,
        Self::Themes,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Language => "Language",
            Self::Accounts => "Accounts",
            Self::Game => "Game",
            Self::Tweaks => "Tweaks",
            Self::Themes => "Themes",
            Self::About => "About",
        }
    }

    fn is_cfg(self) -> bool {
        matches!(self, Self::Video | Self::Audio | Self::Language)
    }
}

pub struct UpdaterUiState {
    pub prefs: UpdatePrefs,
    pub check: Option<UpdateCheckResult>,
    pub staged_version: Option<String>,
    pub checking: bool,
    pub downloading: bool,
    pub status_text: String,
    pub is_err: bool,
}

impl Default for UpdaterUiState {
    fn default() -> Self {
        Self {
            prefs: UpdatePrefs::default(),
            check: None,
            staged_version: None,
            checking: false,
            downloading: false,
            status_text: "Not checked yet.".to_string(),
            is_err: false,
        }
    }
}

impl UpdaterUiState {
    pub fn pill(&self) -> Option<(String, bool)> {
        let latest = self.check.as_ref()?.latest.as_ref()?;
        if let Some(staged) = &self.staged_version {
            if staged == &latest.version {
                return Some((format!("Restart to update (v{})", latest.version), true));
            }
        }
        let check = self.check.as_ref()?;
        if check.update_available && !check.skipped {
            return Some((format!("Update available: v{}", latest.version), false));
        }
        None
    }
}

pub struct OptionsModalState {
    pub open: bool,
    pub tab: OptTab,
    pub cfg: HashMap<String, String>,
    pub draft: HashMap<String, String>,
    pub msg: String,
    pub msg_is_err: bool,

    // Accounts tab
    pub new_profile_name: String,
    pub auto_close_shortcut: bool,
    pub rename_target: Option<String>,
    pub rename_input: String,
    pub acct_err: String,
    pub presets: Vec<String>,
    pub new_preset_name: String,
    pub confirm_delete_account: Option<String>,
    pub confirm_delete_preset: Option<String>,

    // Game tab
    pub dir_draft: String,
    pub dir_err: String,

    // Tweaks tab
    pub logs_readonly_actual: bool,
    pub has_tweaks_backup: bool,
    pub client_fix_installed: bool,
    pub client_fix_busy: bool,
    pub client_fix_status: String,
    pub client_fix_is_err: bool,
    pub client_fix_installed_version: Option<String>,
    pub client_fix_update_available: Option<String>,
    pub ak_fix_cfg: AkFixConfig,
}

impl Default for OptionsModalState {
    fn default() -> Self {
        Self {
            open: false,
            tab: OptTab::Video,
            cfg: HashMap::new(),
            draft: HashMap::new(),
            msg: String::new(),
            msg_is_err: false,

            new_profile_name: String::new(),
            auto_close_shortcut: false,
            rename_target: None,
            rename_input: String::new(),
            acct_err: String::new(),
            presets: Vec::new(),
            new_preset_name: String::new(),
            confirm_delete_account: None,
            confirm_delete_preset: None,

            dir_draft: String::new(),
            dir_err: String::new(),

            logs_readonly_actual: false,
            has_tweaks_backup: false,
            client_fix_installed: false,
            client_fix_busy: false,
            client_fix_status: String::new(),
            client_fix_is_err: false,
            client_fix_installed_version: None,
            client_fix_update_available: None,
            ak_fix_cfg: AkFixConfig::default(),
        }
    }
}

#[derive(Default)]
pub struct OptionsActions {
    pub save_ini: Option<HashMap<String, String>>,
    pub close: bool,
    pub save_account: Option<String>,
    pub select_account: Option<String>,
    pub rename_account: Option<(String, String)>,
    pub delete_account: Option<String>,
    pub create_shortcut: Option<(String, bool)>,
    pub save_preset: Option<String>,
    pub apply_preset: Option<String>,
    pub delete_preset: Option<String>,
    pub assign_account_preset: Option<(String, Option<String>)>,
    pub browse_game_dir: bool,
    pub open_game_dir: bool,
    pub save_game_dir: Option<String>,
    pub set_theme: Option<String>,
    pub open_url: Option<String>,
    pub check_update: bool,
    pub download_update: Option<ReleaseInfo>,
    pub apply_update: Option<String>,
    pub set_update_prefs: Option<(UpdateMode, Option<String>)>,
    pub set_renderer: Option<RendererChoice>,
    pub restart_launcher: bool,
    pub set_launcher_prefs: Option<LauncherPrefs>,
    pub check_compact: bool,
    pub apply_compact: bool,
    pub toggle_readonly_logs: Option<bool>,
    pub apply_tweak_key: Option<(String, String, String)>,
    pub apply_recommended_tweaks: bool,
    pub restore_tweaks_backup: bool,
    pub toggle_client_fix_opt_in: Option<bool>,
    pub check_client_fix_update: bool,
    pub toggle_check_client_fix_on_launch: Option<bool>,
    pub install_client_fix: bool,
    pub uninstall_client_fix: bool,
    pub save_ak_fix_ini: Option<AkFixConfig>,
}

#[derive(Debug, Clone)]
pub struct RendererUiInfo {
    pub active: RendererChoice,
    pub saved: RendererChoice,
    pub cli_override: bool,
    pub fallback_notice: Option<String>,
}

struct ModalColors {
    bg: Color32,
    bar: Color32,
    tabs_bg: Color32,
    card: Color32,
    border: Color32,
    line_soft: Color32,
    accent: Color32,
    accent_bg: Color32,
    text: Color32,
    text_soft: Color32,
    muted: Color32,
    btn_fill: Color32,
    btn_hover: Color32,
    btn_border: Color32,
    btn_text: Color32,
    accent_btn_fill: Color32,
    accent_btn_border: Color32,
    accent_btn_text: Color32,
    track_bg: Color32,
    ok: Color32,
    err: Color32,
    bar_title: Color32,
    is_official: bool,
    is_light: bool,
    radius: CornerRadius,
}

impl ModalColors {
    fn for_theme(theme_id: &str) -> Self {
        let is_official = theme::find_theme(theme_id)
            .map(|m| m.is_official)
            .unwrap_or(false);
        if is_official {
            return Self {
                bg: Color32::WHITE,
                bar: Color32::from_rgb(0x65, 0x6f, 0x7e),
                tabs_bg: Color32::from_rgb(0xd8, 0xe5, 0xe9),
                card: Color32::from_rgb(0xf4, 0xf7, 0xf9),
                border: Color32::from_rgb(0xc8, 0xa5, 0x67),
                line_soft: Color32::from_rgb(0xcb, 0xd5, 0xe1),
                accent: Color32::from_rgb(0x55, 0x61, 0x7a),
                accent_bg: Color32::from_rgb(0xe9, 0xf0, 0xf3),
                text: Color32::from_rgb(0x1e, 0x29, 0x3b),
                text_soft: Color32::from_rgb(0x33, 0x41, 0x55),
                muted: Color32::from_rgb(0x64, 0x74, 0x8b),
                btn_fill: Color32::from_rgb(0xe9, 0xf0, 0xf3),
                btn_hover: Color32::from_rgb(0xd8, 0xe5, 0xe9),
                btn_border: Color32::from_rgb(0x94, 0xa3, 0xb8),
                btn_text: Color32::from_rgb(0x1e, 0x29, 0x3b),
                accent_btn_fill: Color32::from_rgb(0x65, 0x6f, 0x7e),
                accent_btn_border: Color32::from_rgb(0x55, 0x61, 0x7a),
                accent_btn_text: Color32::WHITE,
                track_bg: Color32::from_rgb(0xcb, 0xd5, 0xe1),
                ok: Color32::from_rgb(0x16, 0x65, 0x34),
                err: Color32::from_rgb(0xa3, 0x33, 0x33),
                bar_title: Color32::WHITE,
                is_official: true,
                is_light: true,
                radius: CornerRadius::same(6),
            };
        }
        let v = CelestialVariant::from_theme_id(theme_id);
        let p = celestial::Palette::for_variant(v);
        Self {
            bg: match v {
                CelestialVariant::Oled => Color32::from_rgb(0x05, 0x05, 0x05),
                CelestialVariant::Light => Color32::WHITE,
                CelestialVariant::Midnight => Color32::from_rgb(0x11, 0x18, 0x27),
            },
            bar: match v {
                CelestialVariant::Oled => Color32::from_rgb(0x0b, 0x0b, 0x0b),
                CelestialVariant::Light => Color32::from_rgb(0xf1, 0xf5, 0xf9),
                CelestialVariant::Midnight => Color32::from_rgb(0x19, 0x23, 0x38),
            },
            tabs_bg: match v {
                CelestialVariant::Oled => Color32::BLACK,
                CelestialVariant::Light => Color32::from_rgb(0xf8, 0xfa, 0xfc),
                CelestialVariant::Midnight => Color32::from_rgb(0x0f, 0x17, 0x2a),
            },
            card: p.banner_bg,
            border: p.line,
            line_soft: p.line_soft,
            accent: p.gold,
            accent_bg: p.gold_bg,
            text: p.text,
            text_soft: p.text_soft,
            muted: p.muted,
            btn_fill: p.surface_soft,
            btn_hover: p.surface_hover,
            btn_border: p.line_soft,
            btn_text: p.text,
            accent_btn_fill: p.gold_btn_bg,
            accent_btn_border: p.gold_btn_border,
            accent_btn_text: p.gold_btn_text,
            track_bg: match v {
                CelestialVariant::Light => Color32::from_rgb(0xcb, 0xd5, 0xe1),
                CelestialVariant::Oled => Color32::from_rgb(0x27, 0x27, 0x2a),
                CelestialVariant::Midnight => Color32::from_rgb(0x27, 0x34, 0x4d),
            },
            ok: Color32::from_rgb(0x34, 0xd3, 0x99),
            err: Color32::from_rgb(0xf8, 0x71, 0x71),
            bar_title: p.gold,
            is_official: false,
            is_light: p.is_light,
            radius: CornerRadius::same(12),
        }
    }

    fn apply_visuals(&self, ui: &mut Ui) {
        let mut v = if self.is_light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        let rad = CornerRadius::same(6);
        v.extreme_bg_color = if self.is_light {
            Color32::WHITE
        } else {
            self.tabs_bg
        };
        v.widgets.noninteractive.bg_fill = self.bg;
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.text_soft);
        v.widgets.inactive.bg_fill = self.btn_fill;
        v.widgets.inactive.weak_bg_fill = self.btn_fill;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.btn_border);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, self.btn_text);
        v.widgets.inactive.corner_radius = rad;
        v.widgets.hovered.bg_fill = self.btn_hover;
        v.widgets.hovered.weak_bg_fill = self.btn_hover;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, self.accent);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, self.text);
        v.widgets.hovered.corner_radius = rad;
        v.widgets.active.bg_fill = self.accent_bg;
        v.widgets.active.weak_bg_fill = self.accent_bg;
        v.widgets.active.bg_stroke = Stroke::new(1.0_f32, self.accent);
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, self.text);
        v.widgets.active.corner_radius = rad;
        v.window_fill = self.tabs_bg;
        v.window_stroke = Stroke::new(1.0_f32, self.line_soft);
        v.selection.bg_fill = self.accent_bg;
        v.selection.stroke = Stroke::new(1.0_f32, self.accent);
        v.popup_shadow = egui::epaint::Shadow::NONE;
        ui.style_mut().visuals = v;
        ui.style_mut().spacing.button_padding = vec2(11.0, 5.0);
        ui.style_mut().spacing.item_spacing = vec2(8.0, 6.0);
    }
}

fn sb_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("segoe_bold".into()))
}

fn cur_val<'a>(opt: &'a OptionsModalState, key: &str) -> &'a str {
    opt.draft
        .get(key)
        .or_else(|| opt.cfg.get(key))
        .map(String::as_str)
        .unwrap_or("")
}

fn combo_row(
    ui: &mut Ui,
    opt: &mut OptionsModalState,
    mc: &ModalColors,
    key: &str,
    label: &str,
    options: &[(&str, &str)],
) {
    combo_row_with_tooltip(ui, opt, mc, key, label, options, None);
}

fn combo_row_with_tooltip(
    ui: &mut Ui,
    opt: &mut OptionsModalState,
    mc: &ModalColors,
    key: &str,
    label: &str,
    options: &[(&str, &str)],
    tooltip: Option<&str>,
) {
    let row_w = ui.available_width();
    let (row_r, row_resp) = ui.allocate_exact_size(vec2(row_w, 30.0), Sense::hover());
    if let Some(tip) = tooltip {
        row_resp.on_hover_text(tip);
    }
    ui.painter().text(
        pos2(row_r.min.x, row_r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        mc.text_soft,
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row_r), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let now = cur_val(opt, key).to_string();
            let disp = options
                .iter()
                .find(|(v, _)| *v == now)
                .map(|(_, l)| (*l).to_string())
                .unwrap_or_else(|| format!("{now} (current)"));
            egui::ComboBox::from_id_salt(("opt_cb", key))
                .selected_text(egui::RichText::new(disp).size(12.0).color(mc.text))
                .width(200.0)
                .show_ui(ui, |ui| {
                    for (val, lbl) in options {
                        if ui.selectable_label(now == *val, *lbl).clicked() {
                            opt.draft.insert(key.to_string(), (*val).to_string());
                        }
                    }
                });
        });
    });
}

fn gold_slider(
    ui: &mut Ui,
    _id: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    width: f32,
    mc: &ModalColors,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click_and_drag());
    let mut changed = false;
    if (resp.clicked() || resp.dragged()) && rect.width() > 0.0 {
        if let Some(p) = resp.interact_pointer_pos() {
            let t = ((p.x - (rect.min.x + 6.0)) / (rect.width() - 12.0)).clamp(0.0, 1.0);
            let raw = min + t * (max - min);
            let snapped = ((raw / step).round() * step).clamp(min, max);
            if (snapped - *value).abs() > f32::EPSILON {
                *value = snapped;
                changed = true;
            }
        }
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let track = Rect::from_min_max(
        pos2(rect.min.x + 6.0, rect.center().y - 2.0),
        pos2(rect.max.x - 6.0, rect.center().y + 2.0),
    );
    let fill_x = track.min.x + track.width() * t;
    ui.painter()
        .rect_filled(track, CornerRadius::same(2), mc.track_bg);
    ui.painter().rect_filled(
        Rect::from_min_max(track.min, pos2(fill_x, track.max.y)),
        CornerRadius::same(2),
        mc.accent,
    );
    ui.painter()
        .circle_filled(pos2(fill_x, rect.center().y), 6.0, mc.accent);
    changed
}

fn slider_row(
    ui: &mut Ui,
    opt: &mut OptionsModalState,
    mc: &ModalColors,
    key: &str,
    label: &str,
    min: f32,
    max: f32,
    step: f32,
) {
    let row_w = ui.available_width();
    let (row_r, _) = ui.allocate_exact_size(vec2(row_w, 30.0), Sense::hover());
    ui.painter().text(
        pos2(row_r.min.x, row_r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        mc.text_soft,
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row_r), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut val: f32 = cur_val(opt, key).parse().unwrap_or(min);
            let formatted = if step < 1.0 {
                format!("{val:.1}")
            } else {
                format!("{}", val.round() as i32)
            };
            ui.allocate_ui_with_layout(
                vec2(34.0, 20.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.label(egui::RichText::new(&formatted).size(12.0).color(mc.accent));
                },
            );
            ui.add_space(6.0);
            if gold_slider(ui, key, &mut val, min, max, step, 170.0, mc) {
                let next = if step < 1.0 {
                    format!("{val:.1}")
                } else {
                    format!("{}", val.round() as i32)
                };
                opt.draft.insert(key.to_string(), next);
            }
        });
    });
}

pub fn draw_options_modal(
    ctx: &egui::Context,
    assets: &mut AssetCache,
    theme_id: &str,
    game_dir: Option<&str>,
    game_dir_source: &str,
    detected_client: Option<ClientKind>,
    current_locate: &str,
    profiles: &[ProfileInfo],
    updater: &UpdaterUiState,
    renderer_info: &RendererUiInfo,
    launcher_prefs: &LauncherPrefs,
    compact_summary: &str,
    compact_has_work: bool,
    busy: bool,
    opt: &mut OptionsModalState,
) -> OptionsActions {
    let mut actions = OptionsActions::default();
    if !opt.open {
        return actions;
    }

    let mc = ModalColors::for_theme(theme_id);
    // Dim backdrop
    let screen = ctx.screen_rect();
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::new("opt_backdrop"));
    let painter = ctx.layer_painter(layer);
    painter.rect_filled(
        screen,
        CornerRadius::ZERO,
        Color32::from_black_alpha(if mc.is_official { 90 } else { 175 }),
    );

    let modal_size = vec2(740.0, 486.0);
    let modal_pos = pos2((1013.0 - modal_size.x) * 0.5, (636.0 - modal_size.y) * 0.5);
    egui::Area::new(egui::Id::new("opt_modal_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(modal_pos)
        .show(ctx, |ui| {
            mc.apply_visuals(ui);
            let (rect, _) = ui.allocate_exact_size(modal_size, Sense::hover());
            ui.painter().rect_filled(rect, mc.radius, mc.bg);
            ui.painter().rect_stroke(
                rect,
                mc.radius,
                Stroke::new(if mc.is_official { 2.0_f32 } else { 1.0_f32 }, mc.border),
                StrokeKind::Inside,
            );

            // Title bar
            let hdr = Rect::from_min_size(rect.min, vec2(rect.width(), 44.0));
            ui.painter().rect_filled(
                hdr,
                CornerRadius {
                    nw: mc.radius.nw,
                    ne: mc.radius.ne,
                    sw: 0,
                    se: 0,
                },
                mc.bar,
            );
            ui.painter().text(
                pos2(hdr.min.x + 18.0, hdr.center().y),
                Align2::LEFT_CENTER,
                "Options",
                FontId::proportional(14.5),
                mc.bar_title,
            );

            // Tab bar
            let tabs_r = Rect::from_min_size(
                pos2(rect.min.x + 1.0, hdr.max.y),
                vec2(rect.width() - 2.0, 36.0),
            );
            ui.painter().rect_filled(tabs_r, CornerRadius::ZERO, mc.tabs_bg);
            ui.painter().line_segment(
                [pos2(tabs_r.min.x, tabs_r.max.y), pos2(tabs_r.max.x, tabs_r.max.y)],
                Stroke::new(1.0_f32, mc.line_soft),
            );
            let show_tweaks = detected_client == Some(ClientKind::Akos);
            if opt.tab == OptTab::Tweaks && !show_tweaks {
                opt.tab = OptTab::Game;
            }
            let visible_tabs: Vec<OptTab> = OptTab::ALL
                .iter()
                .copied()
                .filter(|t| *t != OptTab::Tweaks || show_tweaks)
                .collect();
            let tw = tabs_r.width() / visible_tabs.len() as f32;
            for (i, t) in visible_tabs.iter().enumerate() {
                let tr = Rect::from_min_size(
                    pos2(tabs_r.min.x + i as f32 * tw, tabs_r.min.y),
                    vec2(tw, tabs_r.height()),
                );
                let active = opt.tab == *t;
                let resp = ui.interact(tr, egui::Id::new(("opt_tab", i)), Sense::click());
                if active {
                    ui.painter().rect_filled(tr, CornerRadius::ZERO, mc.accent_bg);
                    ui.painter().line_segment(
                        [pos2(tr.min.x, tr.max.y - 1.0), pos2(tr.max.x, tr.max.y - 1.0)],
                        Stroke::new(2.0_f32, mc.accent),
                    );
                } else if resp.hovered() {
                    ui.painter().rect_filled(tr, CornerRadius::ZERO, mc.btn_fill);
                }
                ui.painter().text(
                    tr.center(),
                    Align2::CENTER_CENTER,
                    t.label(),
                    FontId::proportional(12.0),
                    if active { mc.accent } else { mc.muted },
                );
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    opt.tab = *t;
                    opt.msg.clear();
                    opt.msg_is_err = false;
                    opt.confirm_delete_account = None;
                    opt.confirm_delete_preset = None;
                }
            }

            // Footer bar
            let foot_h = 48.0;
            let foot_r = Rect::from_min_size(
                pos2(rect.min.x + 1.0, rect.max.y - foot_h - 1.0),
                vec2(rect.width() - 2.0, foot_h),
            );
            ui.painter().rect_filled(
                foot_r,
                CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: mc.radius.sw,
                    se: mc.radius.se,
                },
                mc.tabs_bg,
            );
            ui.painter().line_segment(
                [pos2(foot_r.min.x, foot_r.min.y), pos2(foot_r.max.x, foot_r.min.y)],
                Stroke::new(1.0_f32, mc.line_soft),
            );

            // Body ScrollArea
            let body_r = Rect::from_min_max(
                pos2(rect.min.x + 1.0, tabs_r.max.y + 1.0),
                pos2(rect.max.x - 1.0, foot_r.min.y - 1.0),
            )
            .shrink2(vec2(18.0, 12.0));

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(body_r), |ui| {
                mc.apply_visuals(ui);
                let scroll = &mut ui.style_mut().spacing.scroll;
                *scroll = egui::style::ScrollStyle::solid();
                scroll.bar_width = 6.0;
                scroll.bar_inner_margin = 6.0;
                scroll.bar_outer_margin = 2.0;
                scroll.floating = false;
                let handle_idle = if mc.is_light {
                    Color32::from_rgb(0xb8, 0xc4, 0xd4)
                } else {
                    Color32::from_rgb(0x3a, 0x42, 0x52)
                };
                let vis = &mut ui.style_mut().visuals;
                vis.extreme_bg_color = Color32::TRANSPARENT;
                vis.widgets.inactive.fg_stroke.color = handle_idle;
                vis.widgets.hovered.fg_stroke.color = mc.accent;
                vis.widgets.active.fg_stroke.color = mc.accent;
                egui::ScrollArea::vertical()
                    .id_salt(("opt_body_scroll", opt.tab as usize))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        mc.apply_visuals(ui);
                        match opt.tab {
                        OptTab::Video => draw_video_tab(ui, opt, &mc),
                        OptTab::Audio => draw_audio_tab(ui, opt, &mc),
                        OptTab::Language => {
                            let opts: Vec<(&str, &str)> =
                                LANGUAGES.iter().map(|&l| (l, l)).collect();
                            combo_row(ui, opt, &mc, "Locate", "Language", &opts);
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(
                                    "Switching language saves res/Account.ini to res/Account_<old>.ini and loads res/Account_<new>.ini.",
                                )
                                .size(11.5)
                                .color(mc.muted),
                            );
                        }
                        OptTab::Accounts => {
                            draw_accounts_tab(ui, opt, &mc, current_locate, profiles, &mut actions);
                        }
                        OptTab::Game => {
                            draw_game_tab(
                                ui,
                                opt,
                                &mc,
                                game_dir,
                                game_dir_source,
                                detected_client,
                                renderer_info,
                                launcher_prefs,
                                compact_summary,
                                compact_has_work,
                                busy,
                                &mut actions,
                            );
                        }
                        OptTab::Tweaks => {
                            draw_tweaks_tab(
                                ui,
                                opt,
                                &mc,
                                game_dir.is_some(),
                                launcher_prefs,
                                busy,
                                &mut actions,
                            );
                        }
                        OptTab::Themes => {
                            draw_themes_tab(ui, assets, theme_id, &mc, &mut actions);
                        }
                        OptTab::About => {
                            draw_about_tab(ui, &mc, updater, &mut actions);
                        }
                    }
                    });
            });

            // Footer buttons
            let has_draft = !opt.draft.is_empty();
            let is_cfg = opt.tab.is_cfg();
            let foot_inner = foot_r.shrink2(vec2(16.0, 8.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(foot_inner), |ui| {
                mc.apply_visuals(ui);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if is_cfg {
                        let def_btn = egui::Button::new(
                            egui::RichText::new("Restore Default").size(12.0).color(mc.btn_text),
                        )
                        .fill(mc.btn_fill)
                        .stroke(Stroke::new(1.0_f32, mc.btn_border))
                        .min_size(vec2(114.0, 29.0));
                        if ui.add(def_btn).clicked() {
                            match opt.tab {
                                OptTab::Video => {
                                    if let Some(p) = ini::video_preset("Default") {
                                        for (k, v) in p {
                                            opt.draft.insert((*k).to_string(), (*v).to_string());
                                        }
                                    }
                                }
                                OptTab::Audio => {
                                    for (k, v) in AUDIO_DEFAULT {
                                        opt.draft.insert((*k).to_string(), (*v).to_string());
                                    }
                                }
                                OptTab::Language => {
                                    opt.draft.insert("Locate".to_string(), "US".to_string());
                                }
                                _ => {}
                            }
                            opt.msg = "Defaults staged — click Apply or Confirm.".to_string();
                            opt.msg_is_err = false;
                        }
                    }

                    if !opt.msg.is_empty() {
                        ui.add_space(8.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&opt.msg)
                                    .size(11.5)
                                    .color(if opt.msg_is_err { mc.err } else { mc.ok }),
                            )
                            .truncate(),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let cancel_lbl = if !is_cfg && !has_draft { "Close" } else { "Cancel" };
                        let cancel_btn = egui::Button::new(
                            egui::RichText::new(cancel_lbl).size(12.0).color(mc.btn_text),
                        )
                        .fill(mc.btn_fill)
                        .stroke(Stroke::new(1.0_f32, mc.btn_border))
                        .min_size(vec2(72.0, 29.0));
                        if ui.add(cancel_btn).clicked() {
                            opt.draft.clear();
                            actions.close = true;
                        }
                        if is_cfg || has_draft {
                            let ok_btn = egui::Button::new(
                                egui::RichText::new("Confirm")
                                    .font(sb_font(12.0))
                                    .color(mc.accent_btn_text),
                            )
                            .fill(mc.accent_btn_fill)
                            .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
                            .min_size(vec2(76.0, 29.0));
                            if ui.add(ok_btn).clicked() {
                                if has_draft {
                                    actions.save_ini = Some(opt.draft.clone());
                                }
                                actions.close = true;
                            }
                            let app_btn = egui::Button::new(
                                egui::RichText::new("Apply").size(12.0).color(mc.btn_text),
                            )
                            .fill(mc.btn_fill)
                            .stroke(Stroke::new(1.0_f32, mc.btn_border))
                            .min_size(vec2(68.0, 29.0));
                            if ui.add(app_btn).clicked() {
                                if has_draft {
                                    actions.save_ini = Some(opt.draft.clone());
                                } else {
                                    opt.msg = "No changes.".to_string();
                                    opt.msg_is_err = false;
                                }
                            }
                        }
                    });
                });
            });
        });

    actions
}

fn draw_video_tab(ui: &mut Ui, opt: &mut OptionsModalState, mc: &ModalColors) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Presets:").size(12.0).color(mc.muted));
        for name in ["Low", "Med", "High", "Max", "Default"] {
            let btn = egui::Button::new(egui::RichText::new(name).size(11.5).color(mc.btn_text))
                .fill(mc.btn_fill)
                .stroke(Stroke::new(1.0_f32, mc.btn_border))
                .min_size(vec2(48.0, 24.0));
            if ui.add(btn).clicked() {
                if let Some(p) = ini::video_preset(name) {
                    for (k, v) in p {
                        opt.draft.insert((*k).to_string(), (*v).to_string());
                    }
                    opt.msg.clear();
                    opt.msg_is_err = false;
                }
            }
        }
    });
    ui.add_space(6.0);
    let (sep_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(sep_r.min.x, sep_r.center().y), pos2(sep_r.max.x, sep_r.center().y)],
        Stroke::new(1.0_f32, mc.line_soft),
    );
    ui.add_space(4.0);

    let onoff = &[("0", "Off"), ("1", "On")];
    combo_row(ui, opt, mc, "FullScreenMode", "Window mode", &[("0", "Windowed"), ("1", "Fullscreen")]);

    let row_w = ui.available_width();
    let (row_r, _) = ui.allocate_exact_size(vec2(row_w, 30.0), Sense::hover());
    ui.painter().text(
        pos2(row_r.min.x, row_r.center().y),
        Align2::LEFT_CENTER,
        "Resolution",
        FontId::proportional(12.5),
        mc.text_soft,
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row_r), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cur_res = format!("{}x{}", cur_val(opt, "ScreenWidth"), cur_val(opt, "ScreenHeight"));
            let disp = if RESOLUTIONS.contains(&cur_res.as_str()) {
                cur_res.clone()
            } else {
                format!("{cur_res} (current)")
            };
            egui::ComboBox::from_id_salt("opt_cb_res")
                .selected_text(egui::RichText::new(disp).size(12.0).color(mc.text))
                .width(200.0)
                .show_ui(ui, |ui| {
                    for r in RESOLUTIONS {
                        if ui.selectable_label(cur_res == *r, *r).clicked() {
                            if let Some((w, h)) = r.split_once('x') {
                                opt.draft.insert("ScreenWidth".to_string(), w.to_string());
                                opt.draft.insert("ScreenHeight".to_string(), h.to_string());
                            }
                        }
                    }
                });
        });
    });

    combo_row_with_tooltip(
        ui, opt, mc, "ScreenFrequency", "Refresh rate (Hz)",
        &[("30","30"),("60","60"),("75","75"),("120","120"),("144","144"),("165","165"),("240","240")],
        Some("Note: game.bin clamps ScreenFrequency in client.ini to 60/70/75 Hz. Refresh rates above 75 Hz require Windowed mode (non-native resolution) or the optional Client Fix DLL (Options → Tweaks → Keep monitor refresh rate)."),
    );
    combo_row(ui, opt, mc, "FXAA", "Anti-aliasing", &[("0","Off"),("1","Low"),("2","High")]);
    combo_row(
        ui,
        opt,
        mc,
        "FpsForegroundValue",
        "FPS limit (game window active)",
        &[("30","30"),("60","60"),("120","120"),("144","144"),("165","165"),("240","240")],
    );
    combo_row(ui, opt, mc, "FpsBackgroundValue", "FPS limit (in background)", &[("10","10"),("15","15"),("30","30"),("60","60")]);
    slider_row(ui, opt, mc, "ViewCharacterRange", "Characters shown (1–40)", 1.0, 40.0, 1.0);
    slider_row(ui, opt, mc, "ViewRange", "Scenery view distance (1–5)", 1.0, 5.0, 1.0);
    slider_row(ui, opt, mc, "CharacterEffectNum", "Players with effects (1–25)", 1.0, 25.0, 1.0);
    slider_row(ui, opt, mc, "WeedRange", "Ground weeds (1–4)", 1.0, 4.0, 1.0);
    combo_row(ui, opt, mc, "CharacterTexture", "Character texture", &[("0","Low"),("1","High")]);
    combo_row(ui, opt, mc, "SceneTexture", "Scene texture", &[("0","Low"),("1","Normal"),("2","High")]);
    combo_row(ui, opt, mc, "WaterReflectType", "Water reflection", &[("0","Off"),("1","Normal"),("2","High")]);
    slider_row(ui, opt, mc, "ShadowType", "Character shadows (0 = none, 4 = finest)", 0.0, 4.0, 1.0);
    slider_row(ui, opt, mc, "SceneShadow", "Scenery shadows (0–2)", 0.0, 2.0, 1.0);
    combo_row(ui, opt, mc, "TerrainShadowShow", "Terrain shadows", onoff);
    combo_row(ui, opt, mc, "BloomShader", "Glow", &[("0","Off"),("1","Normal"),("2","Maximum")]);
    combo_row(ui, opt, mc, "HitShake", "Hit vibration", &[("0","Off"),("1","Old"),("2","New")]);
    combo_row(ui, opt, mc, "PPMonochrome", "Black and white effect", onoff);
    combo_row(ui, opt, mc, "PPSepia", "Photo effect", onoff);
    combo_row(ui, opt, mc, "PPDepthOfField", "Depth of field", onoff);
    combo_row(ui, opt, mc, "PPGodRay", "Glare (god rays)", onoff);
    combo_row(ui, opt, mc, "PPRealTimeShadow", "Real-time shadows", onoff);
    combo_row(ui, opt, mc, "OutlineShader", "Model outline", onoff);
    combo_row(ui, opt, mc, "PPSSAO", "Ambient occlusion (SSAO)", onoff);
    combo_row(ui, opt, mc, "BackLight", "Backlighting", onoff);
    combo_row(ui, opt, mc, "UITextureCaching", "UI texture cache", onoff);
}

fn draw_audio_tab(ui: &mut Ui, opt: &mut OptionsModalState, mc: &ModalColors) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Preset:").size(12.0).color(mc.muted));
        let btn = egui::Button::new(egui::RichText::new("Default").size(11.5).color(mc.btn_text))
            .fill(mc.btn_fill)
            .stroke(Stroke::new(1.0_f32, mc.btn_border))
            .min_size(vec2(60.0, 24.0));
        if ui.add(btn).clicked() {
            for (k, v) in AUDIO_DEFAULT {
                opt.draft.insert((*k).to_string(), (*v).to_string());
            }
            opt.msg.clear();
            opt.msg_is_err = false;
        }
    });
    ui.add_space(6.0);
    let (sep_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(sep_r.min.x, sep_r.center().y), pos2(sep_r.max.x, sep_r.center().y)],
        Stroke::new(1.0_f32, mc.line_soft),
    );
    ui.add_space(4.0);

    let onoff = &[("0", "Off"), ("1", "On")];
    combo_row(ui, opt, mc, "SoundMute", "Mute all", onoff);
    slider_row(ui, opt, mc, "BGMVolume", "Music volume", 0.0, 1.0, 0.1);
    combo_row(ui, opt, mc, "BGMMute", "Mute music", onoff);
    slider_row(ui, opt, mc, "SoundVolume", "Effects volume", 0.0, 1.0, 0.1);
    combo_row(ui, opt, mc, "SFXMute", "Mute effects", onoff);
}

fn draw_pill(ui: &mut Ui, text: &str, fill: Color32, border: Color32, fg: Color32) {
    egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(egui::Margin::symmetric(8, 1))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).font(sb_font(10.0)).color(fg));
        });
}

fn draw_active_pill(ui: &mut Ui, text: &str, mc: &ModalColors) {
    if mc.is_official {
        draw_pill(ui, text, mc.accent_btn_fill, mc.accent_btn_fill, mc.accent_btn_text);
    } else {
        draw_pill(ui, text, mc.accent_bg, mc.border, mc.accent);
    }
}

fn draw_square_checkbox(ui: &mut Ui, checked: &mut bool, label: &str, mc: &ModalColors) {
    draw_square_checkbox_with_tooltip(ui, checked, label, None, mc);
}

fn draw_square_checkbox_with_tooltip(
    ui: &mut Ui,
    checked: &mut bool,
    label: &str,
    tooltip: Option<&str>,
    mc: &ModalColors,
) {
    ui.horizontal(|ui| {
        let (box_r, resp) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::click());
        let fill = if *checked { mc.accent } else { if mc.is_light { Color32::WHITE } else { mc.tabs_bg } };
        let border = if *checked || resp.hovered() { mc.accent } else { mc.btn_border };
        ui.painter().rect_filled(box_r, CornerRadius::same(2), fill);
        ui.painter().rect_stroke(box_r, CornerRadius::same(2), Stroke::new(1.0_f32, border), StrokeKind::Inside);
        if *checked {
            let fg = if mc.is_official { Color32::WHITE } else { mc.accent_btn_text };
            let pts = [
                pos2(box_r.min.x + 3.5, box_r.center().y + 0.5),
                pos2(box_r.center().x - 1.0, box_r.max.y - 3.5),
                pos2(box_r.max.x - 3.0, box_r.min.y + 3.5),
            ];
            ui.painter().line_segment([pts[0], pts[1]], Stroke::new(1.8_f32, fg));
            ui.painter().line_segment([pts[1], pts[2]], Stroke::new(1.8_f32, fg));
        }
        let lbl_resp = ui.add(
            egui::Label::new(egui::RichText::new(label).size(12.0).color(mc.muted))
                .sense(Sense::click()),
        );
        if resp.hovered() || lbl_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let clicked = resp.clicked() || lbl_resp.clicked();
        if let Some(tip) = tooltip {
            resp.on_hover_text(tip);
            lbl_resp.on_hover_text(tip);
        }
        if clicked {
            *checked = !*checked;
        }
    });
}

fn draw_accounts_tab(
    ui: &mut Ui,
    opt: &mut OptionsModalState,
    mc: &ModalColors,
    current_locate: &str,
    profiles: &[ProfileInfo],
    actions: &mut OptionsActions,
) {
    let active = profiles
        .iter()
        .find(|p| p.is_active)
        .map(|p| p.name.as_str())
        .unwrap_or("Unsaved / Custom");
    ui.label(
        egui::RichText::new(format!(
            "Current Locale: {}  |  Active: {}",
            if current_locate.is_empty() { "Unknown" } else { current_locate },
            active
        ))
        .size(12.0)
        .color(mc.text_soft),
    );
    ui.add_space(6.0);
    let avail = ui.available_width();
    let save_w = 104.0;
    ui.horizontal(|ui| {
        ui.add_sized(
            vec2((avail - save_w - 8.0).max(160.0), 30.0),
            egui::TextEdit::singleline(&mut opt.new_profile_name)
                .vertical_align(Align::Center)
                .margin(egui::Margin::symmetric(10, 6))
                .hint_text("Profile name (e.g. Main, Alt1)"),
        );
        let save_btn = egui::Button::new(
            egui::RichText::new("Save Current")
                .size(12.0)
                .color(mc.btn_text),
        )
        .fill(mc.btn_fill)
        .stroke(Stroke::new(1.0_f32, mc.btn_border))
        .min_size(vec2(save_w, 30.0));
        if ui.add(save_btn).clicked() {
            actions.save_account = Some(opt.new_profile_name.clone());
        }
    });
    ui.add_space(6.0);
    draw_square_checkbox(
        ui,
        &mut opt.auto_close_shortcut,
        "Auto-close shortcut console after game launches",
        mc,
    );
    if !opt.acct_err.is_empty() {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(&opt.acct_err).size(11.5).color(mc.err));
    }
    ui.add_space(8.0);

    if profiles.is_empty() {
        ui.label(
            egui::RichText::new(
                "No saved profiles yet. Log in with \"Remember Account\" in game, then save it above.",
            )
            .size(12.0)
            .color(mc.muted),
        );
    } else {
        let (del_fill, del_hover, del_border, del_fg) = if mc.is_light {
            (
                Color32::from_rgb(0xfd, 0xec, 0xec),
                Color32::from_rgb(0xf9, 0xd4, 0xd4),
                Color32::from_rgb(0xf1, 0xb8, 0xb8),
                Color32::from_rgb(0xa3, 0x26, 0x26),
            )
        } else {
            (
                Color32::from_rgb(0x24, 0x12, 0x14),
                Color32::from_rgb(0x36, 0x19, 0x1c),
                Color32::from_rgb(0x52, 0x25, 0x28),
                Color32::from_rgb(0xf8, 0x71, 0x71),
            )
        };
        for p in profiles {
            egui::Frame::NONE
                .fill(if p.is_active { mc.accent_bg } else { mc.card })
                .stroke(Stroke::new(
                    1.0_f32,
                    if p.is_active { mc.accent } else { mc.line_soft },
                ))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 26.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.label(
                                egui::RichText::new(&p.name)
                                    .font(sb_font(12.5))
                                    .color(mc.text),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let is_confirm_del =
                                opt.confirm_delete_account.as_deref() == Some(p.name.as_str());
                            let del_btn = egui::Button::new(
                                egui::RichText::new(if is_confirm_del {
                                    "Confirm?"
                                } else {
                                    "Delete"
                                })
                                .size(11.5)
                                .color(del_fg),
                            )
                            .fill(if is_confirm_del { del_hover } else { del_fill })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_confirm_del { del_fg } else { del_border },
                            ))
                            .min_size(vec2(if is_confirm_del { 68.0 } else { 58.0 }, 26.0));
                            let dr = ui.add(del_btn);
                            if dr.hovered() {
                                ui.painter().rect_stroke(
                                    dr.rect,
                                    CornerRadius::same(6),
                                    Stroke::new(1.0_f32, del_fg),
                                    StrokeKind::Inside,
                                );
                            }
                            if dr.clicked() {
                                if is_confirm_del {
                                    opt.confirm_delete_account = None;
                                    actions.delete_account = Some(p.name.clone());
                                } else {
                                    opt.confirm_delete_account = Some(p.name.clone());
                                    opt.confirm_delete_preset = None;
                                }
                            }
                            let ren_btn = egui::Button::new(
                                egui::RichText::new("Rename").size(11.5).color(mc.btn_text),
                            )
                            .fill(mc.btn_fill)
                            .stroke(Stroke::new(1.0_f32, mc.btn_border))
                            .min_size(vec2(64.0, 26.0));
                            if ui.add(ren_btn).clicked() {
                                opt.rename_target = Some(p.name.clone());
                                opt.rename_input = p.name.clone();
                            }
                            let sc_btn = egui::Button::new(
                                egui::RichText::new("Shortcut").size(11.5).color(mc.btn_text),
                            )
                            .fill(mc.btn_fill)
                            .stroke(Stroke::new(1.0_f32, mc.btn_border))
                            .min_size(vec2(68.0, 26.0));
                            if ui.add(sc_btn).clicked() {
                                actions.create_shortcut =
                                    Some((p.name.clone(), opt.auto_close_shortcut));
                            }
                            let sel_btn = egui::Button::new(
                                egui::RichText::new("Select").size(11.5).color(mc.btn_text),
                            )
                            .fill(mc.btn_fill)
                            .stroke(Stroke::new(1.0_f32, mc.btn_border))
                            .min_size(vec2(56.0, 26.0));
                            if ui.add_enabled(!p.is_active, sel_btn).clicked() {
                                actions.select_account = Some(p.name.clone());
                            }
                            if !opt.presets.is_empty()
                                || p.assigned_preset.is_some()
                                || p.has_client_ini
                            {
                                let cur_label = p
                                    .assigned_preset
                                    .as_deref()
                                    .unwrap_or(if p.has_client_ini {
                                        "Legacy INI"
                                    } else {
                                        "None"
                                    });
                                egui::ComboBox::from_id_salt(("acct_preset_cb", &p.name))
                                    .selected_text(
                                        egui::RichText::new(cur_label).size(11.0).color(mc.text),
                                    )
                                    .width(102.0)
                                    .show_ui(ui, |ui| {
                                        let none_lbl = if p.has_client_ini {
                                            "Legacy INI"
                                        } else {
                                            "None"
                                        };
                                        if ui
                                            .selectable_label(p.assigned_preset.is_none(), none_lbl)
                                            .clicked()
                                            && p.assigned_preset.is_some()
                                        {
                                            actions.assign_account_preset =
                                                Some((p.name.clone(), None));
                                        }
                                        for preset_name in &opt.presets {
                                            let is_sel = p
                                                .assigned_preset
                                                .as_deref()
                                                .is_some_and(|a| {
                                                    a.eq_ignore_ascii_case(preset_name)
                                                });
                                            if ui.selectable_label(is_sel, preset_name).clicked()
                                                && !is_sel
                                            {
                                                actions.assign_account_preset = Some((
                                                    p.name.clone(),
                                                    Some(preset_name.clone()),
                                                ));
                                            }
                                        }
                                    });
                            }
                            if let Some(loc) = &p.last_used_locate {
                                let diff = !current_locate.is_empty() && loc != current_locate;
                                draw_pill(
                                    ui,
                                    loc,
                                    if diff {
                                        Color32::from_rgba_unmultiplied(0xfb, 0xbf, 0x24, 0x2e)
                                    } else {
                                        mc.btn_fill
                                    },
                                    if diff {
                                        Color32::from_rgb(0xfb, 0xbf, 0x24)
                                    } else {
                                        mc.line_soft
                                    },
                                    if diff { mc.err } else { mc.text_soft },
                                );
                            }
                            if p.is_active {
                                draw_active_pill(ui, "Active", mc);
                            }
                            });
                        },
                    );
                    if opt.rename_target.as_deref() == Some(p.name.as_str()) {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut opt.rename_input)
                                    .desired_width(220.0),
                            );
                            if ui.button("Save name").clicked() {
                                actions.rename_account =
                                    Some((p.name.clone(), opt.rename_input.clone()));
                            }
                            if ui.button("Cancel").clicked() {
                                opt.rename_target = None;
                            }
                        });
                    }
                });
            ui.add_space(6.0);
        }
    }

    // Named Client Settings Presets section
    ui.add_space(10.0);
    let (sep_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(sep_r.min.x, sep_r.center().y), pos2(sep_r.max.x, sep_r.center().y)],
        Stroke::new(1.0_f32, mc.line_soft),
    );
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new("Client Settings Presets")
            .font(sb_font(12.5))
            .color(mc.text),
    );
    ui.label(
        egui::RichText::new(
            "Save reusable client.ini profiles (e.g. Main Client, Sub Client) and assign them to any account above. Global Tweaks are automatically overlaid on top.",
        )
        .size(11.0)
        .color(mc.muted),
    );
    ui.add_space(6.0);
    let save_w = 122.0;
    let avail = ui.available_width();
    ui.horizontal(|ui| {
        ui.add_sized(
            vec2((avail - save_w - 8.0).max(160.0), 28.0),
            egui::TextEdit::singleline(&mut opt.new_preset_name)
                .vertical_align(Align::Center)
                .margin(egui::Margin::symmetric(10, 4))
                .hint_text("Preset name (e.g. Main Client, Sub Client)"),
        );
        let save_btn = egui::Button::new(
            egui::RichText::new("Save Current INI")
                .size(11.5)
                .color(mc.btn_text),
        )
        .fill(mc.btn_fill)
        .stroke(Stroke::new(1.0_f32, mc.btn_border))
        .min_size(vec2(save_w, 28.0));
        if ui.add(save_btn).clicked() {
            actions.save_preset = Some(opt.new_preset_name.clone());
        }
    });
    if !opt.presets.is_empty() {
        ui.add_space(6.0);
        for preset_name in &opt.presets {
            egui::Frame::NONE
                .fill(mc.card)
                .stroke(Stroke::new(1.0_f32, mc.line_soft))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(preset_name)
                                .size(11.5)
                                .color(mc.text_soft),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let is_confirm_del =
                                opt.confirm_delete_preset.as_deref() == Some(preset_name.as_str());
                            let del_btn = egui::Button::new(
                                egui::RichText::new(if is_confirm_del {
                                    "Confirm?"
                                } else {
                                    "Delete"
                                })
                                .size(11.0)
                                .color(mc.err),
                            )
                            .fill(mc.btn_fill)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_confirm_del { mc.err } else { mc.btn_border },
                            ))
                            .min_size(vec2(if is_confirm_del { 64.0 } else { 54.0 }, 22.0));
                            if ui.add(del_btn).clicked() {
                                if is_confirm_del {
                                    opt.confirm_delete_preset = None;
                                    actions.delete_preset = Some(preset_name.clone());
                                } else {
                                    opt.confirm_delete_preset = Some(preset_name.clone());
                                    opt.confirm_delete_account = None;
                                }
                            }
                            let app_btn = egui::Button::new(
                                egui::RichText::new("Apply").size(11.0).color(mc.btn_text),
                            )
                            .fill(mc.btn_fill)
                            .stroke(Stroke::new(1.0_f32, mc.btn_border))
                            .min_size(vec2(52.0, 22.0));
                            if ui.add(app_btn).clicked() {
                                actions.apply_preset = Some(preset_name.clone());
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
    }
}

fn draw_game_tab(
    ui: &mut Ui,
    opt: &mut OptionsModalState,
    mc: &ModalColors,
    game_dir: Option<&str>,
    game_dir_source: &str,
    detected_client: Option<ClientKind>,
    renderer_info: &RendererUiInfo,
    launcher_prefs: &LauncherPrefs,
    compact_summary: &str,
    compact_has_work: bool,
    busy: bool,
    actions: &mut OptionsActions,
) {
    let src_label = match game_dir_source {
        "saved" => "Saved",
        "exe" => "Exe",
        "env" => "Env",
        _ => "None",
    };
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Current Game Directory:")
                .font(sb_font(12.5))
                .color(mc.text),
        );
        draw_active_pill(ui, src_label, mc);
        if let Some(kind) = detected_client {
            draw_pill(ui, kind.display_name(), mc.btn_fill, mc.line_soft, mc.text_soft);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let open_btn = egui::Button::new(
                egui::RichText::new("Open Folder")
                    .size(11.5)
                    .color(mc.btn_text),
            )
            .fill(mc.btn_fill)
            .stroke(Stroke::new(1.0_f32, mc.btn_border))
            .min_size(vec2(92.0, 24.0));
            if ui.add_enabled(game_dir.is_some(), open_btn).clicked() {
                actions.open_game_dir = true;
            }
        });
    });
    if let Some(d) = game_dir {
        if d.trim() != opt.dir_draft.trim() {
            ui.label(egui::RichText::new(d).size(11.5).color(mc.muted));
        }
    }
    ui.add_space(8.0);
    let avail = ui.available_width();
    let browse_w = 82.0;
    let save_w = 158.0;
    ui.horizontal(|ui| {
        ui.add_sized(
            vec2((avail - browse_w - save_w - 16.0).max(160.0), 32.0),
            egui::TextEdit::singleline(&mut opt.dir_draft)
                .vertical_align(Align::Center)
                .margin(egui::Margin::symmetric(10, 6))
                .hint_text(r"C:\Games\X-Legend\AKOnlineEN\AKOnlineEN"),
        );
        let br_btn = egui::Button::new(egui::RichText::new("Browse…").size(12.0).color(mc.btn_text))
            .fill(mc.btn_fill)
            .stroke(Stroke::new(1.0_f32, mc.btn_border))
            .min_size(vec2(browse_w, 32.0));
        if ui.add(br_btn).clicked() {
            actions.browse_game_dir = true;
        }
        let save_btn = egui::Button::new(
            egui::RichText::new("Change Game Directory")
                .font(sb_font(12.0))
                .color(mc.accent_btn_text),
        )
        .fill(mc.accent_btn_fill)
        .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
        .min_size(vec2(save_w, 32.0));
        if ui.add(save_btn).clicked() {
            actions.save_game_dir = Some(opt.dir_draft.clone());
        }
    });
    if !opt.dir_err.is_empty() {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(&opt.dir_err).size(11.5).color(mc.err));
    }
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new(
            "Validates game.bin, pkg/pkg.idx, and pkg/pkg.sp, then clears stale scan state and re-checks for updates.",
        )
        .size(11.5)
        .color(mc.muted),
    );

    ui.add_space(16.0);
    let (sep_g, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(sep_g.min.x, sep_g.center().y), pos2(sep_g.max.x, sep_g.center().y)],
        Stroke::new(1.0_f32, mc.line_soft),
    );
    ui.add_space(14.0);

    ui.label(
        egui::RichText::new("Game Updates & PKG Maintenance")
            .font(sb_font(12.5))
            .color(mc.text),
    );
    ui.add_space(6.0);
    let mut prefs_next = *launcher_prefs;
    let mut prefs_changed = false;
    if ui
        .checkbox(
            &mut prefs_next.auto_update_game,
            egui::RichText::new("Auto-update game on launch (when game client is closed)")
                .size(12.0)
                .color(mc.text_soft),
        )
        .changed()
    {
        prefs_changed = true;
    }
    if ui
        .checkbox(
            &mut prefs_next.compact_before_scan,
            egui::RichText::new("Compact dirty PKGs before Full Scan (reclaim dead space)")
                .size(12.0)
                .color(mc.text_soft),
        )
        .changed()
    {
        prefs_changed = true;
    }
    if prefs_changed {
        actions.set_launcher_prefs = Some(prefs_next);
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let can_check = game_dir.is_some() && !busy;
        let chk_btn = egui::Button::new(
            egui::RichText::new("Check Dead Space")
                .size(12.0)
                .color(mc.btn_text),
        )
        .fill(mc.btn_fill)
        .stroke(Stroke::new(1.0_f32, mc.btn_border))
        .min_size(vec2(126.0, 28.0));
        if ui.add_enabled(can_check, chk_btn).clicked() {
            actions.check_compact = true;
        }
        let can_compact = game_dir.is_some() && compact_has_work && !busy;
        let cmp_btn = egui::Button::new(
            egui::RichText::new("Compact PKGs")
                .font(sb_font(12.0))
                .color(mc.accent_btn_text),
        )
        .fill(mc.accent_btn_fill)
        .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
        .min_size(vec2(116.0, 28.0));
        if ui.add_enabled(can_compact, cmp_btn).clicked() {
            actions.apply_compact = true;
        }
        if !compact_summary.is_empty() {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(compact_summary)
                    .size(11.5)
                    .color(mc.muted),
            );
        }
    });

    ui.add_space(16.0);
    let (sep_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(sep_r.min.x, sep_r.center().y), pos2(sep_r.max.x, sep_r.center().y)],
        Stroke::new(1.0_f32, mc.line_soft),
    );
    ui.add_space(14.0);

    let active_pill = if renderer_info.cli_override {
        format!("{} (CLI)", renderer_info.active.short_label())
    } else {
        renderer_info.active.short_label().to_string()
    };
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Launcher UI Renderer:")
                .font(sb_font(12.5))
                .color(mc.text),
        );
        draw_active_pill(ui, &active_pill, mc);
    });
    ui.add_space(8.0);
    let needs_restart = renderer_info.saved != renderer_info.active || renderer_info.cli_override;
    ui.horizontal(|ui| {
        let mut selected = renderer_info.saved;
        egui::ComboBox::from_id_salt("opt_renderer_combo")
            .width(250.0)
            .selected_text(egui::RichText::new(selected.label()).size(12.0).color(mc.text))
            .show_ui(ui, |ui| {
                for choice in RendererChoice::ALL {
                    if ui
                        .selectable_value(&mut selected, choice, choice.label())
                        .clicked()
                        && choice != renderer_info.saved
                    {
                        actions.set_renderer = Some(choice);
                    }
                }
            });
        if needs_restart {
            ui.add_space(8.0);
            let restart_btn = egui::Button::new(
                egui::RichText::new("Restart Launcher")
                    .font(sb_font(12.0))
                    .color(mc.accent_btn_text),
            )
            .fill(mc.accent_btn_fill)
            .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
            .min_size(vec2(128.0, 28.0));
            if ui.add(restart_btn).clicked() {
                actions.restart_launcher = true;
            }
        }
    });
    ui.add_space(6.0);
    if needs_restart {
        ui.label(
            egui::RichText::new("Restart required to apply.")
                .size(11.5)
                .color(mc.accent),
        );
    } else {
        ui.label(
            egui::RichText::new(
                "Applies to this launcher UI only (does not affect in-game graphics). OpenGL uses the lowest RAM; wgpu uses DirectX 12 / Vulkan with WARP software fallback. Override per launch with --renderer glow|wgpu.",
            )
            .size(11.5)
            .color(mc.muted),
        );
    }
    if let Some(notice) = &renderer_info.fallback_notice {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(notice).size(11.5).color(mc.accent));
    }
}

fn tweak_combo_row(
    ui: &mut Ui,
    mc: &ModalColors,
    id: &str,
    label: &str,
    subtitle: &str,
    tooltip: &str,
    current: &str,
    options: &[(&str, &str)],
    enabled: bool,
) -> Option<String> {
    let mut picked: Option<String> = None;
    let row_w = ui.available_width();
    let (row_r, row_resp) = ui.allocate_exact_size(vec2(row_w, 42.0), Sense::hover());
    row_resp.on_hover_text(tooltip);
    ui.painter().text(
        pos2(row_r.min.x, row_r.min.y + 12.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if enabled { mc.text_soft } else { mc.muted },
    );
    ui.painter().text(
        pos2(row_r.min.x, row_r.min.y + 29.0),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(10.5),
        mc.muted,
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row_r), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let disp = options
                .iter()
                .find(|(v, _)| *v == current)
                .map(|(_, l)| *l)
                .unwrap_or(if current.is_empty() { "Not set" } else { current });
            ui.add_enabled_ui(enabled, |ui| {
                egui::ComboBox::from_id_salt(id)
                    .selected_text(egui::RichText::new(disp).size(11.5).color(mc.text))
                    .width(210.0)
                    .show_ui(ui, |ui| {
                        for (val, text) in options {
                            if ui.selectable_label(current == *val, *text).clicked() {
                                picked = Some((*val).to_string());
                            }
                        }
                    });
            });
        });
    });
    picked
}

fn draw_tweaks_tab(
    ui: &mut Ui,
    opt: &mut OptionsModalState,
    mc: &ModalColors,
    has_game_dir: bool,
    launcher_prefs: &LauncherPrefs,
    busy: bool,
    actions: &mut OptionsActions,
) {
    ui.label(
        egui::RichText::new("Built-In Stutter & Performance Tweaks")
            .font(sb_font(12.5))
            .color(mc.text),
    );
    ui.add_space(2.0);
    ui.label(
        egui::RichText::new("Non-invasive fixes with zero DLLs or game.bin modifications. Saved globally and automatically re-applied whenever you switch accounts or settings presets.")
            .size(11.5)
            .color(mc.muted),
    );
    ui.add_space(8.0);

    // 1. Read-only log micro-stutter toggle
    let handled_by_dll = opt.client_fix_installed && opt.ak_fix_cfg.block_error_logs;
    let mut ro = if handled_by_dll {
        true
    } else {
        launcher_prefs.read_only_logs
    };
    ui.horizontal(|ui| {
        ui.add_enabled_ui(has_game_dir && !handled_by_dll, |ui| {
            draw_square_checkbox(
                ui,
                &mut ro,
                "Prevent log micro-stutters (read-only)",
                mc,
            );
        });
        if handled_by_dll {
            draw_pill(ui, "Handled by DLL", mc.btn_fill, mc.line_soft, mc.muted);
        }
    });
    if !handled_by_dll && ro != launcher_prefs.read_only_logs {
        actions.toggle_readonly_logs = Some(ro);
    }
    ui.add_space(1.0);
    ui.label(
        egui::RichText::new(
            "Stops (Not Responding) freezes from synchronous error.log, UI.log, and LoadFail.log writes.",
        )
        .size(10.5)
        .color(mc.muted),
    );

    ui.add_space(10.0);
    let (sep_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(sep_r.min.x, sep_r.center().y), pos2(sep_r.max.x, sep_r.center().y)],
        Stroke::new(1.0_f32, mc.line_soft),
    );
    ui.add_space(8.0);

    // 2. Non-destructive client.ini performance keys
    let get_cfg = |k: &str| opt.cfg.get(k).map(String::as_str).unwrap_or("");
    if let Some(v) = tweak_combo_row(
        ui,
        mc,
        "tw_cpw",
        "Keep map data in RAM after loading",
        "Stops stutters right after loading into a new map.",
        "client.ini → [Other] ClearProcessWorking (0 = On, 1 = Off)\nPrevents SetProcessWorkingSetSize(-1, -1) from evicting newly loaded map pages.",
        get_cfg("ClearProcessWorking"),
        &[("0", "On (Recommended)"), ("1", "Off (Default)")],
        has_game_dir,
    ) {
        actions.apply_tweak_key = Some(("Other".to_string(), "ClearProcessWorking".to_string(), v));
    }
    if let Some(v) = tweak_combo_row(
        ui,
        mc,
        "tw_part",
        "Optimize skill & particle effects",
        "Improves FPS in crowded towns and raids by batching particle effects on the GPU.",
        "client.ini → [Option] ParticlesInstancing (1 = On, 0 = Off)\nEnables hardware particle instancing.",
        get_cfg("ParticlesInstancing"),
        &[("1", "On (Recommended)"), ("0", "Off (Default)")],
        has_game_dir,
    ) {
        actions.apply_tweak_key = Some(("Option".to_string(), "ParticlesInstancing".to_string(), v));
    }
    if let Some(v) = tweak_combo_row(
        ui,
        mc,
        "tw_d3d",
        "Graphics mode",
        "Modern mode avoids Alt-Tab crashes and uses memory more efficiently.",
        "client.ini → [Option] Direct3D (1 = Direct3D9Ex, 0 = Legacy D3D9)\nAvoids D3DERR_DEVICELOST on Alt-Tab and eliminates D3DPOOL_MANAGED memory duplication.",
        get_cfg("Direct3D"),
        &[("1", "Direct3D 9Ex (Recommended)"), ("0", "Legacy Direct3D 9")],
        has_game_dir,
    ) {
        actions.apply_tweak_key = Some(("Option".to_string(), "Direct3D".to_string(), v));
    }
    if let Some(v) = tweak_combo_row(
        ui,
        mc,
        "tw_preload",
        "Faster map loading (stream textures later)",
        "Speeds up loading screens; textures may briefly pop in as you move around.",
        "client.ini → [Option] NoSceneTexPreLoad (0 = Off, 1 = On)\nSkips synchronous scene-texture preloading during map transitions.",
        get_cfg("NoSceneTexPreLoad"),
        &[("0", "Off (Default)"), ("1", "On (Faster loads, pop-in)")],
        has_game_dir,
    ) {
        actions.apply_tweak_key = Some(("Option".to_string(), "NoSceneTexPreLoad".to_string(), v));
    }

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let rec_btn = egui::Button::new(
            egui::RichText::new("Apply Recommended Tweaks")
                .font(sb_font(11.5))
                .color(mc.accent_btn_text),
        )
        .fill(mc.accent_btn_fill)
        .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
        .min_size(vec2(174.0, 28.0));
        if ui.add_enabled(has_game_dir, rec_btn).clicked() {
            actions.apply_recommended_tweaks = true;
        }
        let bak_btn = egui::Button::new(
            egui::RichText::new("Restore Backup")
                .size(11.5)
                .color(mc.btn_text),
        )
        .fill(mc.btn_fill)
        .stroke(Stroke::new(1.0_f32, mc.btn_border))
        .min_size(vec2(116.0, 28.0));
        if ui
            .add_enabled(has_game_dir && opt.has_tweaks_backup, bak_btn)
            .clicked()
        {
            actions.restore_tweaks_backup = true;
        }
    });

    ui.add_space(12.0);
    let (sep2_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
    ui.painter().line_segment(
        [pos2(sep2_r.min.x, sep2_r.center().y), pos2(sep2_r.max.x, sep2_r.center().y)],
        Stroke::new(1.0_f32, mc.line_soft),
    );
    ui.add_space(10.0);

    // 3. Optional Companion DLL (collapsed unless opted in or installed)
    let expanded = launcher_prefs.show_client_fix_section || opt.client_fix_installed;
    let mut opt_in = expanded;
    ui.horizontal(|ui| {
        draw_square_checkbox(
            ui,
            &mut opt_in,
            "Enable optional Client Fix DLL (version.dll)",
            mc,
        );
    });
    if opt_in != expanded && !opt.client_fix_installed {
        actions.toggle_client_fix_opt_in = Some(opt_in);
    }

    if !expanded {
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(
                "Optional open-source proxy DLL for native-Hz borderless fullscreen, Per-Monitor DPI v2, and user-space hooks.",
            )
            .size(11.5)
            .color(mc.muted),
        );
        return;
    }

    ui.add_space(6.0);
    egui::Frame::NONE
        .fill(mc.card)
        .stroke(Stroke::new(1.0_f32, mc.line_soft))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Better-Aura-Kingdom-Client-Fix")
                        .font(sb_font(12.0))
                        .color(mc.text),
                );
                if opt.client_fix_installed {
                    let pill_lbl = match &opt.client_fix_installed_version {
                        Some(v) => format!("Installed · {v}"),
                        None => "Installed".to_string(),
                    };
                    draw_active_pill(ui, &pill_lbl, mc);
                } else {
                    draw_pill(ui, "Not Installed", mc.btn_fill, mc.line_soft, mc.muted);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let gh_btn = egui::Button::new(
                        egui::RichText::new("GitHub").size(11.5).color(mc.btn_text),
                    )
                    .fill(mc.btn_fill)
                    .stroke(Stroke::new(1.0_f32, mc.btn_border))
                    .min_size(vec2(64.0, 26.0));
                    if ui.add(gh_btn).clicked() {
                        actions.open_url = Some(tweaks::CLIENT_FIX_REPO_URL.to_string());
                    }
                    if opt.client_fix_installed {
                        let rm_btn = egui::Button::new(
                            egui::RichText::new("Uninstall").size(11.5).color(mc.btn_text),
                        )
                        .fill(mc.btn_fill)
                        .stroke(Stroke::new(1.0_f32, mc.btn_border))
                        .min_size(vec2(72.0, 26.0));
                        if ui
                            .add_enabled(has_game_dir && !busy && !opt.client_fix_busy, rm_btn)
                            .clicked()
                        {
                            actions.uninstall_client_fix = true;
                        }
                    }
                    let (inst_lbl, is_check, tip, btn_w) = if opt.client_fix_busy {
                        ("Working…".to_string(), false, "Checking GitHub Releases…", 96.0)
                    } else if opt.client_fix_installed {
                        if let Some(ref tag) = opt.client_fix_update_available {
                            (
                                format!("Update to {tag}"),
                                false,
                                "Downloads from GitHub Releases and verifies SHA-256 against SHA256SUMS.txt.",
                                124.0,
                            )
                        } else {
                            (
                                "Check for Updates".to_string(),
                                true,
                                "Checks GitHub Releases and compares SHA-256 without redownloading if up to date.",
                                128.0,
                            )
                        }
                    } else {
                        (
                            "Install".to_string(),
                            false,
                            "Downloads from GitHub Releases and verifies SHA-256 against SHA256SUMS.txt.",
                            84.0,
                        )
                    };
                    let inst_btn = egui::Button::new(
                        egui::RichText::new(inst_lbl)
                            .font(sb_font(11.5))
                            .color(mc.accent_btn_text),
                    )
                    .fill(mc.accent_btn_fill)
                    .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
                    .min_size(vec2(btn_w, 26.0));
                    if ui
                        .add_enabled(has_game_dir && !busy && !opt.client_fix_busy, inst_btn)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        if is_check {
                            actions.check_client_fix_update = true;
                        } else {
                            actions.install_client_fix = true;
                        }
                    }
                });
            });

            if !opt.client_fix_status.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(&opt.client_fix_status)
                        .size(11.5)
                        .color(if opt.client_fix_is_err { mc.err } else { mc.muted }),
                );
            }

            if opt.client_fix_installed {
                ui.add_space(8.0);
                let prev = opt.ak_fix_cfg;
                draw_square_checkbox_with_tooltip(
                    ui,
                    &mut opt.ak_fix_cfg.preserve_refresh_rate,
                    "Keep monitor refresh rate — Stops fullscreen from dropping your monitor to 60 Hz or flickering on launch.",
                    Some("[AKFix] PreserveRefreshRate\nHooks USER32!ChangeDisplaySettingsA to preserve native monitor Hz."),
                    mc,
                );
                draw_square_checkbox_with_tooltip(
                    ui,
                    &mut opt.ak_fix_cfg.block_working_set_trim,
                    "Stop post-load stutters — Prevents the game from flushing newly loaded map data out of RAM.",
                    Some("[AKFix] BlockWorkingSetTrim\nHooks KERNEL32!SetProcessWorkingSetSize(-1, -1) trims."),
                    mc,
                );
                draw_square_checkbox_with_tooltip(
                    ui,
                    &mut opt.ak_fix_cfg.block_error_logs,
                    "Block log freezes & stutters — Stops (Not Responding) freezes caused by hidden error log spam.",
                    Some("[AKFix] BlockErrorLogs\nShort-circuits synchronous CreateFileA/W writes to error.log, UI.log, and LoadFail.log."),
                    mc,
                );
                draw_square_checkbox_with_tooltip(
                    ui,
                    &mut opt.ak_fix_cfg.per_monitor_dpi_aware,
                    "Sharp 1440p / 4K display scaling — Fixes blurry or cut-off fullscreen on scaled screens (UI will look smaller on 4K).",
                    Some("[AKFix] PerMonitorDpiAware\nEnables Per-Monitor DPI Awareness v2."),
                    mc,
                );
                draw_square_checkbox_with_tooltip(
                    ui,
                    &mut opt.ak_fix_cfg.debug_log,
                    "Diagnostic log — Writes ak-fix.log for troubleshooting (leave off for normal play).",
                    Some("[AKFix] DebugLog\nLogs installed hooks, blocked calls, and exit summary to ak-fix.log."),
                    mc,
                );
                if opt.ak_fix_cfg != prev {
                    actions.save_ak_fix_ini = Some(opt.ak_fix_cfg);
                }
                ui.add_space(6.0);
                let mut chk_launch = launcher_prefs.check_client_fix_on_launch;
                draw_square_checkbox(
                    ui,
                    &mut chk_launch,
                    "Check for Client Fix updates on launch",
                    mc,
                );
                if chk_launch != launcher_prefs.check_client_fix_on_launch {
                    actions.toggle_check_client_fix_on_launch = Some(chk_launch);
                }
            }
        });
}

fn theme_banner_bg(id: &str) -> Color32 {
    match id {
        "official-sorcerer" => Color32::from_rgb(0x2d, 0x4b, 0x67),
        "official-astraea" => Color32::from_rgb(0x4a, 0x35, 0x5c),
        "official-serena" => Color32::from_rgb(0x6e, 0x4a, 0x5e),
        "official-dante" => Color32::from_rgb(0x4f, 0x26, 0x2f),
        "official-tyr" => Color32::from_rgb(0x22, 0x3f, 0x60),
        "official-whipmaster" => Color32::from_rgb(0x4a, 0x30, 0x5c),
        "official-chibi" => Color32::from_rgb(0x7c, 0x4b, 0x70),
        "celestial-oled" => Color32::BLACK,
        "celestial-light" => Color32::from_rgb(0xf8, 0xfa, 0xfc),
        _ => Color32::from_rgb(0x0c, 0x11, 0x1d),
    }
}

fn draw_themes_tab(
    ui: &mut Ui,
    assets: &mut AssetCache,
    active_theme: &str,
    mc: &ModalColors,
    actions: &mut OptionsActions,
) {
    let cols = 3;
    let gap = 10.0;
    let total_w = ui.available_width() - 8.0;
    let card_w = ((total_w - gap * (cols - 1) as f32) / cols as f32).floor();
    let img_w = card_w - 20.0;
    let img_h = 74.0;

    ui.label(
        egui::RichText::new("OFFICIAL LAUNCHER (2014–2021)")
            .size(11.0)
            .strong()
            .color(mc.muted),
    );
    ui.add_space(6.0);

    let official: Vec<_> = THEMES.iter().filter(|m| m.is_official).collect();
    for chunk in official.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for meta in chunk {
                let is_active = active_theme == meta.id;
                let card_id = egui::Id::new(("theme_card_off", meta.id));
                let is_hovered = !is_active
                    && ui
                        .ctx()
                        .read_response(card_id)
                        .is_some_and(|r| r.hovered());
                let resp = egui::Frame::NONE
                    .fill(if is_hovered { mc.btn_hover } else { mc.card })
                    .stroke(Stroke::new(
                        if is_active { 1.5_f32 } else { 1.0_f32 },
                        if is_active || is_hovered {
                            mc.accent
                        } else {
                            mc.line_soft
                        },
                    ))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(img_w);
                            let (thumb_r, _) =
                                ui.allocate_exact_size(vec2(img_w, img_h), Sense::hover());
                            let tex = assets.theme_thumb(ui.ctx(), meta.id);
                            ui.painter().image(
                                tex.id(),
                                thumb_r,
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            ui.painter().rect_stroke(
                                thumb_r,
                                CornerRadius::same(6),
                                Stroke::new(1.0_f32, mc.line_soft),
                                StrokeKind::Inside,
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(meta.name)
                                        .font(sb_font(12.0))
                                        .color(mc.text),
                                );
                                if is_active {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        draw_active_pill(ui, "Active", mc);
                                    });
                                }
                            });
                            ui.label(
                                egui::RichText::new(meta.subtitle)
                                    .size(10.5)
                                    .color(mc.muted),
                            );
                        });
                    })
                    .response;
                let resp = ui.interact(resp.rect, card_id, Sense::click());
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.clicked() && !is_active {
                    actions.set_theme = Some(meta.id.to_string());
                }
            }
        });
        ui.add_space(8.0);
    }

    ui.add_space(8.0);
    ui.label(
        egui::RichText::new("CELESTIAL AETHER")
            .size(11.0)
            .strong()
            .color(mc.muted),
    );
    ui.add_space(6.0);
    let glow_tex = assets.glow_tex(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for meta in THEMES.iter().filter(|m| !m.is_official) {
            let is_active = active_theme == meta.id;
            let card_id = egui::Id::new(("theme_card_cel", meta.id));
            let is_hovered = !is_active
                && ui
                    .ctx()
                    .read_response(card_id)
                    .is_some_and(|r| r.hovered());
            let resp = egui::Frame::NONE
                .fill(if is_hovered { mc.btn_hover } else { mc.card })
                .stroke(Stroke::new(
                    if is_active { 1.5_f32 } else { 1.0_f32 },
                    if is_active || is_hovered {
                        mc.accent
                    } else {
                        mc.line_soft
                    },
                ))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(img_w);
                        let (sw, _) = ui.allocate_exact_size(vec2(img_w, img_h), Sense::hover());
                        ui.painter()
                            .rect_filled(sw, CornerRadius::same(6), theme_banner_bg(meta.id));
                        let clipped = ui.painter().with_clip_rect(sw.shrink(1.0));
                        let glow_r = Rect::from_center_size(
                            pos2(sw.max.x - 16.0, sw.max.y - 12.0),
                            vec2(img_w * 1.15, img_w * 1.15),
                        );
                        clipped.image(
                            glow_tex.id(),
                            glow_r,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::from_rgba_unmultiplied(0xe2, 0xbe, 0x76, 120),
                        );
                        ui.painter().rect_stroke(
                            sw,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, mc.line_soft),
                            StrokeKind::Inside,
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(meta.name)
                                    .font(sb_font(12.5))
                                    .color(mc.text),
                            );
                            if is_active {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    draw_active_pill(ui, "Active", mc);
                                });
                            }
                        });
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(meta.subtitle)
                                    .size(10.5)
                                    .color(mc.muted),
                            )
                            .wrap(),
                        );
                    });
                })
                .response;
            let resp = ui.interact(resp.rect, card_id, Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() && !is_active {
                actions.set_theme = Some(meta.id.to_string());
            }
        }
    });
}

fn draw_about_tab(
    ui: &mut Ui,
    mc: &ModalColors,
    updater: &UpdaterUiState,
    actions: &mut OptionsActions,
) {
    // Version card
    egui::Frame::NONE
        .fill(mc.card)
        .stroke(Stroke::new(1.0_f32, mc.line_soft))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new(concat!("Better Aura Kingdom Launcher — v", env!("CARGO_PKG_VERSION")))
                    .font(sb_font(13.0))
                    .color(mc.accent),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "A fast, online-verified replacement launcher for Aura Kingdom (Global), built with native Rust and egui (zero WebView2).",
                )
                .size(12.0)
                .color(mc.text_soft),
            );
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("Author: sadi9166   |   License: GPL-3.0-only")
                    .size(11.5)
                    .color(mc.muted),
            );
        });
    ui.add_space(8.0);

    // Feedback & Links
    egui::Frame::NONE
        .fill(mc.card)
        .stroke(Stroke::new(1.0_f32, mc.line_soft))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new("Feedback & Links")
                    .font(sb_font(12.5))
                    .color(mc.accent),
            );
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Found a bug or have a suggestion? Send a DM on Discord, visit GitHub, or support development on Ko-fi.",
                    )
                    .size(11.5)
                    .color(mc.text_soft),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let dm = egui::Button::new(
                    egui::RichText::new("DM on Discord (sadi9166)")
                        .font(sb_font(11.5))
                        .color(mc.accent_btn_text),
                )
                .fill(mc.accent_btn_fill)
                .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
                .min_size(vec2(160.0, 28.0));
                if ui.add(dm).clicked() {
                    actions.open_url = Some(DISCORD_URL.to_string());
                }
                if ui
                    .add(egui::Button::new("GitHub Repository").min_size(vec2(126.0, 28.0)))
                    .clicked()
                {
                    actions.open_url = Some(GITHUB_URL.to_string());
                }
                if ui
                    .add(egui::Button::new("Support on Ko-fi").min_size(vec2(118.0, 28.0)))
                    .clicked()
                {
                    actions.open_url = Some(KOFI_URL.to_string());
                }
            });
        });
    ui.add_space(8.0);

    // Launcher Updates (GitHub)
    egui::Frame::NONE
        .fill(mc.card)
        .stroke(Stroke::new(1.0_f32, mc.line_soft))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new("Launcher Updates (GitHub)")
                    .font(sb_font(12.5))
                    .color(mc.accent),
            );
            ui.add_space(4.0);
            let (um_r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            ui.painter().text(
                pos2(um_r.min.x, um_r.center().y),
                Align2::LEFT_CENTER,
                "Update mode",
                FontId::proportional(12.0),
                mc.text_soft,
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(um_r), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cur_mode = updater.prefs.mode;
                    let mode_lbl = match cur_mode {
                        UpdateMode::Notify => "Notify on launch",
                        UpdateMode::AutoDownload => "Auto-download & prompt to restart",
                        UpdateMode::Manual => "Manual only",
                    };
                    egui::ComboBox::from_id_salt("opt_upd_mode")
                        .selected_text(mode_lbl)
                        .width(230.0)
                        .show_ui(ui, |ui| {
                            for (m, lbl) in [
                                (UpdateMode::Notify, "Notify on launch"),
                                (UpdateMode::AutoDownload, "Auto-download & prompt to restart"),
                                (UpdateMode::Manual, "Manual only"),
                            ] {
                                if ui.selectable_label(cur_mode == m, lbl).clicked()
                                    && cur_mode != m
                                {
                                    actions.set_update_prefs =
                                        Some((m, updater.prefs.skipped_version.clone()));
                                }
                            }
                        });
                });
            });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "Current version: v{}. {}",
                    env!("CARGO_PKG_VERSION"),
                    updater.status_text
                ))
                .size(11.5)
                .color(if updater.is_err {
                    mc.err
                } else if updater.staged_version.is_some()
                    || updater
                        .check
                        .as_ref()
                        .map(|c| c.update_available)
                        .unwrap_or(false)
                {
                    mc.accent
                } else {
                    mc.text_soft
                }),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let chk_lbl = if updater.checking {
                    "Checking…"
                } else {
                    "Check for Updates"
                };
                if ui
                    .add_enabled(
                        !updater.checking && !updater.downloading,
                        egui::Button::new(chk_lbl).min_size(vec2(126.0, 28.0)),
                    )
                    .clicked()
                {
                    actions.check_update = true;
                }

                if let Some(latest) = updater.check.as_ref().and_then(|c| c.latest.as_ref()) {
                    let avail = updater
                        .check
                        .as_ref()
                        .map(|c| c.update_available)
                        .unwrap_or(false);
                    let staged = updater.staged_version.as_deref() == Some(latest.version.as_str());
                    if staged {
                        let rb = egui::Button::new(
                            egui::RichText::new(format!("Restart to Update to v{}", latest.version))
                                .font(sb_font(12.0))
                                .color(mc.accent_btn_text),
                        )
                        .fill(mc.accent_btn_fill)
                        .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
                        .min_size(vec2(160.0, 28.0));
                        if ui.add(rb).clicked() {
                            actions.apply_update = Some(latest.version.clone());
                        }
                    } else if avail {
                        let dl_lbl = if updater.downloading {
                            "Downloading & verifying…".to_string()
                        } else {
                            format!("Update Now (v{})", latest.version)
                        };
                        let can_dl = !updater.downloading
                            && latest.launcher_url.is_some()
                            && latest.checksums_url.is_some();
                        let db = egui::Button::new(
                            egui::RichText::new(dl_lbl)
                                .font(sb_font(12.0))
                                .color(mc.accent_btn_text),
                        )
                        .fill(mc.accent_btn_fill)
                        .stroke(Stroke::new(1.0_f32, mc.accent_btn_border))
                        .min_size(vec2(140.0, 28.0));
                        if ui.add_enabled(can_dl, db).clicked() {
                            actions.download_update = Some(latest.clone());
                        }
                        let skipped = updater
                            .check
                            .as_ref()
                            .map(|c| c.skipped)
                            .unwrap_or(false);
                        if !skipped
                            && ui
                                .add_enabled(
                                    !updater.downloading,
                                    egui::Button::new(format!("Skip v{}", latest.version))
                                        .min_size(vec2(84.0, 28.0)),
                                )
                                .clicked()
                        {
                            actions.set_update_prefs =
                                Some((updater.prefs.mode, Some(latest.version.clone())));
                        }
                    }
                    if (avail || staged)
                        && !latest.html_url.is_empty()
                        && ui
                            .add(egui::Button::new("View Release Notes").min_size(vec2(126.0, 28.0)))
                            .clicked()
                    {
                        actions.open_url = Some(latest.html_url.clone());
                    }
                }
                if let Some(skip_v) = &updater.prefs.skipped_version {
                    if ui
                        .add(
                            egui::Button::new(format!("Clear skipped (v{skip_v})"))
                                .min_size(vec2(126.0, 28.0)),
                        )
                        .clicked()
                    {
                        actions.set_update_prefs = Some((updater.prefs.mode, None));
                    }
                }
            });
        });
    ui.add_space(8.0);

    // Credits & Notes
    egui::Frame::NONE
        .fill(mc.card)
        .stroke(Stroke::new(1.0_f32, mc.line_soft))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                egui::RichText::new("Credits & Notes")
                    .font(sb_font(12.5))
                    .color(mc.accent),
            );
            ui.add_space(4.0);
            for line in [
                "• Built with pure Rust, egui/eframe, Rayon, and ureq by sadi9166 (zero WebView2).",
                "• Features: online-verified PKG & loose-file Full Scan, atomic updates/rollback, sequential PKG compaction, drive-aware SSD/HDD I/O, Account Profile Switcher, Desktop direct-launch shortcuts, and native News Reader.",
                "• Themes: 7 historical Official Launcher skins (2014–2021) & Celestial Aether (Midnight / OLED / Light).",
                "• Fan-made non-commercial project. Aura Kingdom and all official game assets/news feeds belong to X-Legend Entertainment.",
            ] {
                ui.add(egui::Label::new(egui::RichText::new(line).size(11.5).color(mc.text_soft)).wrap());
            }
        });
}

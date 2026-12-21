//! Pixel-exact Official Launcher skin renderer (2014–2021) using Sprite Set A & B.

use crate::assets::{AssetCache, SpriteTextures};
use crate::news_view::{self, NewsState, NewsThemeStyle};
use akos_core::accounts::ProfileInfo;
use akos_core::theme::SpriteSet;
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Layout, Rect,
    Response, Sense, Stroke, StrokeKind, TextureHandle, Ui, ViewportCommand,
};

pub const CANVAS_W: f32 = 1013.0;
pub const CANVAS_H: f32 = 636.0;

pub struct OfficialFrameState<'a> {
    pub theme_id: &'a str,
    pub sprite_set: SpriteSet,
    pub status: &'a str,
    pub status_alert: bool,
    pub b1: f32,
    pub b2: f32,
    pub busy: bool,
    pub stale: bool,
    pub needs_dir: bool,
    pub launch_cooldown: bool,
    pub update_armed: bool,
    pub current_locate: &'a str,
    pub profiles: &'a [ProfileInfo],
    pub acct_hint: &'a str,
    pub show_update_btn: bool,
    pub upd_pill: Option<&'a (String, bool)>,
}

#[derive(Default)]
pub struct OfficialActions {
    pub scan: bool,
    pub options: bool,
    pub fb: bool,
    pub start: bool,
    pub minimize: bool,
    pub close: bool,
    pub update: bool,
    pub open_about_update: bool,
    pub select_profile: Option<String>,
    pub manage_accounts: bool,
}

fn sprite_button(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    tex: &TextureHandle,
    enabled: bool,
    tooltip: &str,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, egui::Id::new(id), sense);
    let q = if !enabled {
        3
    } else if resp.is_pointer_button_down_on() {
        2
    } else if resp.hovered() {
        1
    } else {
        0
    };
    let u0 = q as f32 * 0.25;
    let u1 = (q + 1) as f32 * 0.25;
    let uv = Rect::from_min_max(pos2(u0, 0.0), pos2(u1, 1.0));
    ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

fn sprite_bar(
    ui: &mut Ui,
    rect: Rect,
    track: &TextureHandle,
    fill: &TextureHandle,
    fraction: f32,
    busy: bool,
    time: f64,
) {
    let full_uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(track.id(), rect, full_uv, Color32::WHITE);
    if busy {
        let wave = ((time * 2.85).sin() * 0.5 + 0.5) as f32;
        let alpha = (0.25 + 0.75 * wave).clamp(0.0, 1.0);
        let tint = Color32::from_white_alpha((alpha * 255.0) as u8);
        ui.painter().image(fill.id(), rect, full_uv, tint);
        ui.ctx().request_repaint();
    } else {
        let f = fraction.clamp(0.0, 1.0);
        if f > 0.0 {
            let clip_rect = Rect::from_min_size(rect.min, vec2(rect.width() * f, rect.height()));
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(f, 1.0));
            ui.painter().image(fill.id(), clip_rect, uv, Color32::WHITE);
        }
    }
}

pub fn render_official(
    ui: &mut Ui,
    assets: &mut AssetCache,
    state: &OfficialFrameState<'_>,
    news: &mut NewsState,
) -> (OfficialActions, Option<String>) {
    let mut actions = OfficialActions::default();
    let time = ui.ctx().input(|i| i.time);

    let bg = assets.background(ui.ctx(), state.theme_id);
    let sprites: SpriteTextures = assets.sprites(ui.ctx(), state.sprite_set);

    let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(CANVAS_W, CANVAS_H));
    let full_uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

    // Background image + drag-to-move on non-interactive areas.
    ui.painter().image(bg.id(), canvas, full_uv, Color32::WHITE);
    let drag_resp = ui.interact(canvas, egui::Id::new("official_drag_bg"), Sense::drag());
    if drag_resp.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }

    // News pane (native News Reader styled to match Official Launcher.exe)
    let news_rect = Rect::from_min_size(pos2(68.0, 177.0), vec2(661.0, 362.0));
    let open_url = news_view::render_news_pane(ui, news_rect, NewsThemeStyle::Official, news);

    // Status text (Arial matching Launcher.exe and v1)
    let arial_115 = FontId::new(11.5, FontFamily::Name("arial".into()));
    let arial_11 = FontId::new(11.0, FontFamily::Name("arial".into()));
    let status_w = if state.show_update_btn { 460.0 } else { 565.0 };
    let status_rect = Rect::from_min_size(pos2(94.0, 541.0), vec2(status_w, 18.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(status_rect), |ui| {
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(state.status)
                        .font(arial_115.clone())
                        .color(if state.status_alert {
                            Color32::from_rgb(0xc0, 0x26, 0x26)
                        } else {
                            Color32::from_rgb(0x22, 0x22, 0x22)
                        }),
                )
                .truncate(),
            );
        });
    });

    // Conditional Game Update button, flush right-aligned to the progress bars (right = 671)
    // and styled to match Sprite Set A vs. Set B.
    if state.show_update_btn {
        let upd_rect = Rect::from_min_size(pos2(561.0, 540.0), vec2(110.0, 20.0));
        let label = if state.update_armed {
            "Click to confirm"
        } else {
            "Update"
        };
        let (fill, border) = match state.sprite_set {
            SpriteSet::SetA => (
                Color32::from_rgb(0x8f, 0x6b, 0x29),
                Color32::from_rgb(0x6b, 0x4f, 0x1b),
            ),
            _ => (
                Color32::from_rgb(0x48, 0x5d, 0x8a),
                Color32::from_rgb(0x37, 0x48, 0x6d),
            ),
        };
        let enabled = !state.busy && !state.needs_dir;
        let btn = egui::Button::new(
            egui::RichText::new(label)
                .font(arial_11.clone())
                .color(Color32::WHITE),
        )
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(4));
        let resp = ui
            .allocate_new_ui(egui::UiBuilder::new().max_rect(upd_rect), |ui| {
                ui.add_enabled_ui(enabled, |ui| ui.add_sized(upd_rect.size(), btn)).inner
            })
            .inner;
        if resp.hovered() && enabled {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() && enabled {
            actions.update = true;
        }
    }

    // Progress bars
    let b1_rect = Rect::from_min_size(pos2(84.0, 560.0), vec2(587.0, 23.0));
    let b2_rect = Rect::from_min_size(pos2(84.0, 582.0), vec2(587.0, 23.0));
    sprite_bar(ui, b1_rect, &sprites.track, &sprites.blue, state.b1, false, time);
    sprite_bar(ui, b2_rect, &sprites.track, &sprites.purple, state.b2, state.busy, time);

    // Quick Account bar matched to Sprite Set A vs. Set B
    let acct_rect = Rect::from_min_size(pos2(84.0, 606.0), vec2(587.0, 26.0));
    let (bar_fill, bar_border, btn_fill) = match state.sprite_set {
        SpriteSet::SetA => (
            Color32::from_rgb(0xf4, 0xec, 0xdb),
            Color32::from_rgb(0xb5, 0x9a, 0x62),
            Color32::from_rgb(0x7a, 0x63, 0x38),
        ),
        _ => (
            Color32::from_rgb(0xea, 0xee, 0xf6),
            Color32::from_rgb(0x8c, 0x95, 0xae),
            Color32::from_rgb(0x5f, 0x67, 0x82),
        ),
    };
    ui.painter()
        .rect_filled(acct_rect, CornerRadius::same(5), bar_fill);
    ui.painter().rect_stroke(
        acct_rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, bar_border),
        StrokeKind::Inside,
    );

    let active_name = state
        .profiles
        .iter()
        .find(|p| p.is_active)
        .map(|p| p.name.clone());
    let combo_label = active_name.clone().unwrap_or_else(|| {
        if state.profiles.is_empty() {
            "-- No saved profiles --".to_string()
        } else {
            "-- Unsaved / Custom --".to_string()
        }
    });

    let inner_acct = acct_rect.shrink2(vec2(8.0, 2.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(inner_acct), |ui| {
        // Ensure crisp light-mode white dropdown matching Official v1 regardless of outer theme.
        let mut visuals = egui::Visuals::light();
        visuals.widgets.inactive.bg_fill = Color32::WHITE;
        visuals.widgets.inactive.weak_bg_fill = Color32::WHITE;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, bar_border);
        visuals.widgets.inactive.fg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0x33, 0x41, 0x55));
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0xf8, 0xfa, 0xfc);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xf8, 0xfa, 0xfc);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, bar_border);
        visuals.widgets.hovered.fg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0x11, 0x18, 0x27));
        visuals.widgets.active.bg_fill = Color32::WHITE;
        visuals.widgets.active.weak_bg_fill = Color32::WHITE;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, bar_border);
        visuals.widgets.active.fg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(0x11, 0x18, 0x27));
        visuals.popup_shadow = egui::epaint::Shadow::NONE;
        ui.style_mut().visuals = visuals;

        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let can_switch = !state.busy
                && !state.needs_dir
                && !state.launch_cooldown
                && !state.profiles.is_empty();
            ui.add_enabled_ui(can_switch, |ui| {
                egui::ComboBox::from_id_salt("official_acct_combo")
                    .selected_text(
                        egui::RichText::new(combo_label)
                            .font(arial_11.clone())
                            .color(Color32::from_rgb(0x33, 0x41, 0x55)),
                    )
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        for p in state.profiles {
                            let label = if let Some(loc) = &p.last_used_locate {
                                if !state.current_locate.is_empty()
                                    && loc != state.current_locate
                                {
                                    format!("{} [{}]", p.name, loc)
                                } else {
                                    p.name.clone()
                                }
                            } else {
                                p.name.clone()
                            };
                            if ui
                                .selectable_label(
                                    p.is_active,
                                    egui::RichText::new(label).font(arial_11.clone()),
                                )
                                .clicked()
                                && !p.is_active
                            {
                                actions.select_profile = Some(p.name.clone());
                            }
                        }
                    });
            });

            let manage_btn = egui::Button::new(
                egui::RichText::new("Manage")
                    .font(arial_11.clone())
                    .color(Color32::WHITE),
            )
            .fill(btn_fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4));
            if ui
                .add_enabled(!state.busy && !state.needs_dir, manage_btn)
                .clicked()
            {
                actions.manage_accounts = true;
            }

            if !state.acct_hint.is_empty() {
                ui.label(
                    egui::RichText::new(state.acct_hint)
                        .font(arial_11.clone())
                        .color(Color32::from_rgb(0x8a, 0x5a, 0x00)),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !state.current_locate.is_empty() {
                    ui.label(
                        egui::RichText::new(state.current_locate)
                            .font(FontId::new(10.5, FontFamily::Name("arial".into())))
                            .color(Color32::from_rgb(0x47, 0x55, 0x69)),
                    );
                }
                if let Some((pill_text, is_ready)) = state.upd_pill {
                    if !state.current_locate.is_empty() {
                        ui.add_space(6.0);
                    }
                    let (fill, border, tc) = match (state.sprite_set, *is_ready) {
                        (SpriteSet::SetA, true) => (
                            Color32::from_rgb(0x8f, 0x6b, 0x29),
                            Color32::from_rgb(0x6b, 0x4f, 0x1b),
                            Color32::WHITE,
                        ),
                        (SpriteSet::SetA, false) => (
                            Color32::from_rgb(0xe8, 0xd8, 0xb5),
                            Color32::from_rgb(0xb5, 0x9a, 0x62),
                            Color32::from_rgb(0x5c, 0x45, 0x16),
                        ),
                        (_, true) => (
                            Color32::from_rgb(0x4f, 0x59, 0x78),
                            Color32::from_rgb(0x3f, 0x48, 0x64),
                            Color32::WHITE,
                        ),
                        (_, false) => (
                            Color32::from_rgb(0xd8, 0xdf, 0xee),
                            Color32::from_rgb(0x8c, 0x95, 0xae),
                            Color32::from_rgb(0x2c, 0x36, 0x50),
                        ),
                    };
                    let upd_btn = egui::Button::new(
                        egui::RichText::new(pill_text)
                            .font(arial_11.clone())
                            .color(tc),
                    )
                    .fill(fill)
                    .stroke(Stroke::new(1.0_f32, border))
                    .corner_radius(CornerRadius::same(4))
                    .min_size(vec2(0.0, 19.0));
                    let resp = ui.add(upd_btn);
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        actions.open_about_update = true;
                    }
                }
            });
        });
    });

    // 4-state sprite buttons (exact Official coordinates)
    let enabled_basic = !state.busy && !state.needs_dir;
    let enabled_start = enabled_basic && !state.stale && !state.launch_cooldown;

    if sprite_button(
        ui,
        "btn_scan",
        Rect::from_min_size(pos2(806.0, 448.0), vec2(66.0, 72.0)),
        &sprites.scan,
        enabled_basic,
        "Full Scan",
    )
    .clicked()
    {
        actions.scan = true;
    }
    if sprite_button(
        ui,
        "btn_options",
        Rect::from_min_size(pos2(695.0, 543.0), vec2(66.0, 72.0)),
        &sprites.options,
        enabled_basic,
        "Options / Themes",
    )
    .clicked()
    {
        actions.options = true;
    }
    if sprite_button(
        ui,
        "btn_fb",
        Rect::from_min_size(pos2(874.0, 486.0), vec2(66.0, 72.0)),
        &sprites.fb,
        enabled_basic,
        "Facebook",
    )
    .clicked()
    {
        actions.fb = true;
    }
    if sprite_button(
        ui,
        "btn_start",
        Rect::from_min_size(pos2(760.0, 508.0), vec2(123.0, 124.0)),
        &sprites.start,
        enabled_start,
        "Start Game",
    )
    .clicked()
    {
        actions.start = true;
    }
    if sprite_button(
        ui,
        "btn_close",
        Rect::from_min_size(pos2(656.0, 130.0), vec2(22.0, 22.0)),
        &sprites.close,
        !state.busy,
        "Close",
    )
    .clicked()
    {
        actions.close = true;
    }

    (actions, open_url)
}

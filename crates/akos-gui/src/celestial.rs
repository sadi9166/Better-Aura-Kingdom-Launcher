//! Native Celestial Aether theme renderer (Midnight, OLED, Light).

use crate::assets::AssetCache;
use crate::news_view::{self, NewsState, NewsThemeStyle};
use crate::official::{OfficialActions, CANVAS_H, CANVAS_W};
use akos_core::accounts::ProfileInfo;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId,
    Layout, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, ViewportCommand,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CelestialVariant {
    Midnight,
    Oled,
    Light,
}

impl CelestialVariant {
    pub fn from_theme_id(id: &str) -> Self {
        match id {
            "celestial-oled" => Self::Oled,
            "celestial-light" => Self::Light,
            _ => Self::Midnight,
        }
    }

    pub fn is_light(self) -> bool {
        matches!(self, Self::Light)
    }
}

#[allow(dead_code)]
pub struct Palette {
    pub bg: Color32,
    pub header_bg: Color32,
    pub footer_bg: Color32,
    pub card: Color32,
    pub banner_bg: Color32,
    pub emblem_bg: Color32,
    pub input_bg: Color32,
    pub surface_soft: Color32,
    pub surface_hover: Color32,
    pub line: Color32,
    pub line_soft: Color32,
    pub gold: Color32,
    pub gold_glow: Color32,
    pub cool_glow: Color32,
    pub gold_bg: Color32,
    pub gold_line: Color32,
    pub text: Color32,
    pub text_soft: Color32,
    pub muted: Color32,
    pub gold_btn_bg: Color32,
    pub gold_btn_border: Color32,
    pub gold_btn_text: Color32,
    pub is_light: bool,
}

impl Palette {
    pub fn for_variant(v: CelestialVariant) -> Self {
        match v {
            CelestialVariant::Midnight => Self {
                bg: Color32::from_rgb(0x0c, 0x11, 0x1d),
                header_bg: Color32::from_rgb(0x0c, 0x11, 0x1d),
                footer_bg: Color32::from_rgb(0x0a, 0x0f, 0x1a),
                card: Color32::from_rgb(0x12, 0x1a, 0x2c),
                banner_bg: Color32::from_rgb(0x14, 0x1e, 0x34),
                emblem_bg: Color32::from_rgb(0x20, 0x2e, 0x4d),
                input_bg: Color32::from_rgb(0x0c, 0x13, 0x22),
                surface_soft: Color32::from_rgba_unmultiplied(255, 255, 255, 11),
                surface_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                line: Color32::from_rgba_unmultiplied(0xda, 0xb2, 0x66, 0x52),
                line_soft: Color32::from_rgba_unmultiplied(0x94, 0xa3, 0xb8, 0x32),
                gold: Color32::from_rgb(0xe2, 0xbe, 0x76),
                gold_glow: Color32::from_rgb(0xe2, 0xbe, 0x76),
                cool_glow: Color32::from_rgb(0x38, 0xbd, 0xf8),
                gold_bg: Color32::from_rgb(0x20, 0x24, 0x2f),
                gold_line: Color32::from_rgb(0x4b, 0x45, 0x3b),
                text: Color32::from_rgb(0xe8, 0xed, 0xf6),
                text_soft: Color32::from_rgb(0xdb, 0xe4, 0xf0),
                muted: Color32::from_rgb(0x94, 0xa3, 0xb8),
                gold_btn_bg: Color32::from_rgb(0xdc, 0xb6, 0x68),
                gold_btn_border: Color32::from_rgb(0xf0, 0xd8, 0x9d),
                gold_btn_text: Color32::from_rgb(0x11, 0x18, 0x27),
                is_light: false,
            },
            CelestialVariant::Oled => Self {
                bg: Color32::BLACK,
                header_bg: Color32::from_rgb(0x05, 0x05, 0x05),
                footer_bg: Color32::from_rgb(0x05, 0x05, 0x05),
                card: Color32::from_rgb(0x06, 0x06, 0x06),
                banner_bg: Color32::from_rgb(0x08, 0x08, 0x0a),
                emblem_bg: Color32::from_rgb(0x15, 0x15, 0x18),
                input_bg: Color32::BLACK,
                surface_soft: Color32::from_rgb(0x0e, 0x0e, 0x10),
                surface_hover: Color32::from_rgb(0x1a, 0x1a, 0x1f),
                line: Color32::from_rgba_unmultiplied(0xe2, 0xbe, 0x76, 0x5c),
                line_soft: Color32::from_rgb(0x22, 0x22, 0x26),
                gold: Color32::from_rgb(0xf0, 0xcb, 0x7e),
                gold_glow: Color32::from_rgb(0xe2, 0xbe, 0x76),
                cool_glow: Color32::from_rgb(0x38, 0xbd, 0xf8),
                gold_bg: Color32::from_rgb(0x1b, 0x17, 0x0e),
                gold_line: Color32::from_rgb(0x4d, 0x41, 0x28),
                text: Color32::from_rgb(0xf8, 0xfa, 0xfc),
                text_soft: Color32::from_rgb(0xe2, 0xe8, 0xf0),
                muted: Color32::from_rgb(0xa1, 0xa1, 0xaa),
                gold_btn_bg: Color32::from_rgb(0xdc, 0xb6, 0x68),
                gold_btn_border: Color32::from_rgb(0xf0, 0xd8, 0x9d),
                gold_btn_text: Color32::from_rgb(0x11, 0x18, 0x27),
                is_light: false,
            },
            CelestialVariant::Light => Self {
                bg: Color32::from_rgb(0xee, 0xf2, 0xf7),
                header_bg: Color32::WHITE,
                footer_bg: Color32::from_rgb(0xf8, 0xfa, 0xfc),
                card: Color32::WHITE,
                banner_bg: Color32::from_rgb(0xf8, 0xfa, 0xfc),
                emblem_bg: Color32::from_rgb(0xff, 0xf8, 0xeb),
                input_bg: Color32::WHITE,
                surface_soft: Color32::from_rgb(0xf1, 0xf5, 0xf9),
                surface_hover: Color32::from_rgb(0xe2, 0xe8, 0xf0),
                line: Color32::from_rgba_unmultiplied(0xb4, 0x84, 0x2b, 0x57),
                line_soft: Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 0x21),
                gold: Color32::from_rgb(0x9a, 0x6b, 0x16),
                gold_glow: Color32::from_rgb(0xd9, 0xa8, 0x4e),
                cool_glow: Color32::from_rgb(0x0e, 0xa5, 0xe9),
                gold_bg: Color32::from_rgb(0xf6, 0xef, 0xe0),
                gold_line: Color32::from_rgb(0xd8, 0xc3, 0x99),
                text: Color32::from_rgb(0x0f, 0x17, 0x2a),
                text_soft: Color32::from_rgb(0x1e, 0x29, 0x3b),
                muted: Color32::from_rgb(0x47, 0x55, 0x69),
                gold_btn_bg: Color32::from_rgb(0xd4, 0xa8, 0x53),
                gold_btn_border: Color32::from_rgb(0xc9, 0x9b, 0x44),
                gold_btn_text: Color32::from_rgb(0x11, 0x18, 0x27),
                is_light: true,
            },
        }
    }
}

pub struct CelestialFrameState<'a> {
    pub variant: CelestialVariant,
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

fn segoe_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("segoe_bold".into()))
}

fn draw_four_point_star(painter: &egui::Painter, center: egui::Pos2, r: f32, color: Color32) {
    let inner = r * 0.28;
    let pts = vec![
        pos2(center.x, center.y - r),
        pos2(center.x + inner, center.y - inner),
        pos2(center.x + r, center.y),
        pos2(center.x + inner, center.y + inner),
        pos2(center.x, center.y + r),
        pos2(center.x - inner, center.y + inner),
        pos2(center.x - r, center.y),
        pos2(center.x - inner, center.y - inner),
    ];
    // Draw two convex triangles/diamonds for exact crisp fill.
    let v = vec![
        pos2(center.x, center.y - r),
        pos2(center.x + inner, center.y),
        pos2(center.x, center.y + r),
        pos2(center.x - inner, center.y),
    ];
    let h = vec![
        pos2(center.x - r, center.y),
        pos2(center.x, center.y - inner),
        pos2(center.x + r, center.y),
        pos2(center.x, center.y + inner),
    ];
    let _ = pts;
    painter.add(Shape::convex_polygon(v, color, Stroke::NONE));
    painter.add(Shape::convex_polygon(h, color, Stroke::NONE));
}

fn draw_soft_glow(
    painter: &egui::Painter,
    glow_tex: &egui::TextureHandle,
    center: egui::Pos2,
    radius: f32,
    color: Color32,
    alpha: u8,
) {
    let rect = Rect::from_center_size(center, vec2(radius * 2.0, radius * 2.0));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let tint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
    painter.image(glow_tex.id(), rect, uv, tint);
}

fn draw_pill_badge(
    painter: &egui::Painter,
    pos_right: Option<egui::Pos2>,
    pos_left: Option<egui::Pos2>,
    text: &str,
    font: FontId,
    fill: Color32,
    border: Color32,
    text_color: Color32,
    pad_x: f32,
    height: f32,
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), font, text_color);
    let w = (galley.size().x + pad_x * 2.0).ceil();
    let min = if let Some(pl) = pos_left {
        pos2(pl.x, pl.y - height * 0.5)
    } else if let Some(pr) = pos_right {
        pos2(pr.x - w, pr.y - height * 0.5)
    } else {
        pos2(0.0, 0.0)
    };
    let rect = Rect::from_min_size(min, vec2(w, height));
    let rad = CornerRadius::same((height * 0.5) as u8);
    painter.rect_filled(rect, rad, fill);
    painter.rect_stroke(rect, rad, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    painter.galley(rect.center() - galley.size() * 0.5, galley, text_color);
    rect
}

fn custom_btn(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    text: &str,
    font: FontId,
    fill: Color32,
    hover_fill: Color32,
    border: Color32,
    hover_border: Color32,
    text_color: Color32,
    radius: CornerRadius,
    enabled: bool,
) -> Response {
    let resp = ui.interact(
        rect,
        egui::Id::new(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && resp.hovered();
    let alpha_mul = if enabled { 1.0 } else { 0.45 };
    let mut bg = if hovered { hover_fill } else { fill };
    let mut fg = text_color;
    let mut bd = if hovered { hover_border } else { border };
    if !enabled {
        bg = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), (bg.a() as f32 * alpha_mul) as u8);
        fg = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), (fg.a() as f32 * alpha_mul) as u8);
        bd = Color32::from_rgba_unmultiplied(bd.r(), bd.g(), bd.b(), (bd.a() as f32 * alpha_mul) as u8);
    }
    ui.painter().rect_filled(rect, radius, bg);
    if bd.a() > 0 {
        ui.painter()
            .rect_stroke(rect, radius, Stroke::new(1.0_f32, bd), StrokeKind::Inside);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, font, fg);
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t) as u8,
    )
}

fn gradient_pill_bar(
    ui: &mut Ui,
    rect: Rect,
    track_fill: Color32,
    track_border: Color32,
    c0: Color32,
    c1: Color32,
    c2: Color32,
    fraction: f32,
    busy: bool,
    time: f64,
) {
    let radius = CornerRadius::same(5);
    ui.painter().rect_filled(rect, radius, track_fill);
    let alpha = if busy {
        let wave = ((time * 2.85).sin() * 0.5 + 0.5) as f32;
        ui.ctx().request_repaint();
        (0.25 + 0.75 * wave).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let f = if busy { 1.0 } else { fraction.clamp(0.0, 1.0) };
    if f > 0.0 {
        let fill_w = rect.width() * f;
        let fill_rect = Rect::from_min_size(rect.min, vec2(fill_w, rect.height()));
        let clipped = ui.painter().with_clip_rect(fill_rect);
        // Pre-blend against the track background so slices are 100% opaque with zero seam artifacts.
        let segs = 32;
        let step_x = fill_w / segs as f32;
        for i in 0..segs {
            let t = i as f32 / segs as f32;
            let raw = if t < 0.5 {
                lerp_color(c0, c1, t * 2.0)
            } else {
                lerp_color(c1, c2, (t - 0.5) * 2.0)
            };
            let col = lerp_color(track_fill, raw, alpha);
            let x0 = rect.min.x + i as f32 * step_x;
            let x1 = if i == segs - 1 {
                rect.min.x + fill_w
            } else {
                rect.min.x + (i + 1) as f32 * step_x
            };
            let slice_rad = if i == 0 {
                CornerRadius { nw: 5, ne: 0, sw: 5, se: 0 }
            } else if i == segs - 1 {
                CornerRadius { nw: 0, ne: 5, sw: 0, se: 5 }
            } else {
                CornerRadius::ZERO
            };
            clipped.rect_filled(Rect::from_min_max(pos2(x0, rect.min.y), pos2(x1, rect.max.y)), slice_rad, col);
        }
    }
    ui.painter()
        .rect_stroke(rect, radius, Stroke::new(1.0_f32, track_border), StrokeKind::Inside);
}

pub fn render_celestial(
    ui: &mut Ui,
    assets: &mut AssetCache,
    state: &CelestialFrameState<'_>,
    news: &mut NewsState,
) -> (OfficialActions, Option<String>) {
    let mut actions = OfficialActions::default();
    let p = Palette::for_variant(state.variant);
    let time = ui.ctx().input(|i| i.time);

    let shell = Rect::from_min_size(pos2(0.0, 0.0), vec2(CANVAS_W, CANVAS_H));
    let shell_radius = CornerRadius::same(14);
    ui.painter().rect_filled(shell, shell_radius, p.bg);
    ui.painter().rect_stroke(
        shell,
        shell_radius,
        Stroke::new(1.0_f32, p.line),
        StrokeKind::Inside,
    );

    // Header (54px)
    let hdr_rect = Rect::from_min_size(pos2(1.0, 1.0), vec2(CANVAS_W - 2.0, 54.0));
    let hdr_radius = CornerRadius {
        nw: 13,
        ne: 13,
        sw: 0,
        se: 0,
    };
    ui.painter().rect_filled(hdr_rect, hdr_radius, p.header_bg);
    ui.painter().line_segment(
        [
            pos2(hdr_rect.min.x, hdr_rect.max.y),
            pos2(hdr_rect.max.x, hdr_rect.max.y),
        ],
        Stroke::new(1.0_f32, p.line_soft),
    );
    let drag_resp = ui.interact(hdr_rect, egui::Id::new("celestial_hdr_drag"), Sense::drag());
    if drag_resp.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }

    // Header left: vector star emblem + title + compact version pill
    let emblem_rect = Rect::from_min_size(pos2(18.0, hdr_rect.center().y - 14.0), vec2(28.0, 28.0));
    ui.painter()
        .rect_filled(emblem_rect, CornerRadius::same(8), p.emblem_bg);
    ui.painter().rect_stroke(
        emblem_rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, p.line),
        StrokeKind::Inside,
    );
    draw_four_point_star(ui.painter(), emblem_rect.center(), 7.5, p.gold);

    let title_galley = ui.painter().layout_no_wrap(
        "Better Aura Kingdom Launcher".to_string(),
        segoe_bold(14.5),
        p.text,
    );
    let title_pos = pos2(emblem_rect.max.x + 10.0, hdr_rect.center().y - title_galley.size().y * 0.5);
    let title_w = title_galley.size().x;
    ui.painter().galley(title_pos, title_galley, p.text);

    draw_pill_badge(
        ui.painter(),
        None,
        Some(pos2(title_pos.x + title_w + 10.0, hdr_rect.center().y)),
        concat!("v", env!("CARGO_PKG_VERSION")),
        segoe_bold(10.5),
        p.gold_bg,
        p.gold_line,
        p.gold,
        8.0,
        20.0,
    );

    // Header right: Facebook, −, ×
    let cy = hdr_rect.center().y;
    let close_r = Rect::from_min_size(pos2(CANVAS_W - 18.0 - 30.0, cy - 14.0), vec2(30.0, 28.0));
    let min_r = Rect::from_min_size(pos2(close_r.min.x - 8.0 - 30.0, cy - 14.0), vec2(30.0, 28.0));
    let fb_r = Rect::from_min_size(pos2(min_r.min.x - 8.0 - 78.0, cy - 14.0), vec2(78.0, 28.0));

    if custom_btn(
        ui,
        "cel_fb",
        fb_r,
        "Facebook",
        segoe_bold(11.5),
        p.surface_soft,
        p.surface_hover,
        p.line_soft,
        p.gold_line,
        p.text,
        CornerRadius::same(7),
        !state.busy && !state.needs_dir,
    )
    .clicked()
    {
        actions.fb = true;
    }
    if custom_btn(
        ui,
        "cel_min",
        min_r,
        "−",
        FontId::proportional(14.0),
        p.surface_soft,
        p.surface_hover,
        p.line_soft,
        p.gold_line,
        p.text,
        CornerRadius::same(7),
        true,
    )
    .clicked()
    {
        actions.minimize = true;
    }
    if custom_btn(
        ui,
        "cel_close",
        close_r,
        "×",
        FontId::proportional(15.0),
        p.surface_soft,
        p.surface_hover,
        p.line_soft,
        p.gold_line,
        p.text,
        CornerRadius::same(7),
        !state.busy,
    )
    .clicked()
    {
        actions.close = true;
    }

    // Main area
    let main_top = 55.0 + 16.0;
    let main_h = CANVAS_H - 55.0 - 68.0 - 32.0; // 481px
    let rail_w = 300.0;
    let gap = 16.0;
    let news_x = 17.0;
    let news_w = CANVAS_W - 34.0 - rail_w - gap; // 663px

    // Left: Native News Reader
    let news_rect = Rect::from_min_size(pos2(news_x, main_top), vec2(news_w, main_h));
    let open_url = news_view::render_news_pane(
        ui,
        news_rect,
        NewsThemeStyle::Celestial(state.variant),
        news,
    );

    // Right rail: Account Profile Card
    let rail_x = news_x + news_w + gap;
    let acct_h = 98.0;
    let acct_rect = Rect::from_min_size(pos2(rail_x, main_top), vec2(rail_w, acct_h));
    ui.painter()
        .rect_filled(acct_rect, CornerRadius::same(12), p.card);
    ui.painter().rect_stroke(
        acct_rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, p.line_soft),
        StrokeKind::Inside,
    );

    ui.painter().text(
        pos2(acct_rect.min.x + 14.0, acct_rect.min.y + 22.0),
        Align2::LEFT_CENTER,
        "ACCOUNT PROFILE",
        segoe_bold(10.5),
        p.muted,
    );
    let loc = if state.current_locate.is_empty() {
        "--"
    } else {
        state.current_locate
    };
    draw_pill_badge(
        ui.painter(),
        Some(pos2(acct_rect.max.x - 14.0, acct_rect.min.y + 22.0)),
        None,
        loc,
        segoe_bold(10.0),
        p.gold_bg,
        p.gold_line,
        p.gold,
        7.0,
        19.0,
    );

    let manage_r = Rect::from_min_size(
        pos2(acct_rect.max.x - 14.0 - 68.0, acct_rect.min.y + 44.0),
        vec2(68.0, 28.0),
    );
    let combo_r = Rect::from_min_size(
        pos2(acct_rect.min.x + 14.0, acct_rect.min.y + 44.0),
        vec2(manage_r.min.x - 8.0 - (acct_rect.min.x + 14.0), 28.0),
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(combo_r), |ui| {
        let mut visuals = if p.is_light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        visuals.widgets.inactive.bg_fill = p.input_bg;
        visuals.widgets.inactive.weak_bg_fill = p.input_bg;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.line_soft);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
        visuals.widgets.hovered.bg_fill = p.surface_hover;
        visuals.widgets.hovered.weak_bg_fill = p.surface_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.gold_line);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
        visuals.widgets.active.bg_fill = p.input_bg;
        visuals.widgets.active.weak_bg_fill = p.input_bg;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.gold_line);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
        visuals.window_fill = p.input_bg;
        visuals.window_stroke = Stroke::new(1.0_f32, p.line_soft);
        visuals.selection.bg_fill = p.gold_bg;
        visuals.selection.stroke = Stroke::new(1.0_f32, p.gold);
        visuals.popup_shadow = egui::epaint::Shadow::NONE;
        ui.style_mut().visuals = visuals;
        ui.style_mut().spacing.interact_size.y = 28.0;
        ui.style_mut().spacing.button_padding = vec2(10.0, 5.0);

        let active_name = state
            .profiles
            .iter()
            .find(|pr| pr.is_active)
            .map(|pr| pr.name.clone());
        let combo_label = active_name.unwrap_or_else(|| {
            if state.profiles.is_empty() {
                "-- No saved profiles --".to_string()
            } else {
                "-- Unsaved / Custom --".to_string()
            }
        });
        let can_switch = !state.busy
            && !state.needs_dir
            && !state.launch_cooldown
            && !state.profiles.is_empty();
        ui.add_enabled_ui(can_switch, |ui| {
            egui::ComboBox::from_id_salt("celestial_acct_combo")
                .selected_text(egui::RichText::new(combo_label).size(12.0).color(p.text))
                .width(combo_r.width())
                .height(200.0)
                .show_ui(ui, |ui| {
                    for pr in state.profiles {
                        let label = if let Some(l) = &pr.last_used_locate {
                            if !state.current_locate.is_empty() && l != state.current_locate {
                                format!("{} [{}]", pr.name, l)
                            } else {
                                pr.name.clone()
                            }
                        } else {
                            pr.name.clone()
                        };
                        if ui.selectable_label(pr.is_active, label).clicked() && !pr.is_active {
                            actions.select_profile = Some(pr.name.clone());
                        }
                    }
                });
        });
    });

    if custom_btn(
        ui,
        "cel_manage",
        manage_r,
        "Manage",
        segoe_bold(11.5),
        p.surface_soft,
        p.surface_hover,
        p.line_soft,
        p.gold_line,
        p.text,
        CornerRadius::same(7),
        !state.busy && !state.needs_dir,
    )
    .clicked()
    {
        actions.manage_accounts = true;
    }

    if !state.acct_hint.is_empty() {
        ui.painter().text(
            pos2(acct_rect.min.x + 14.0, acct_rect.max.y - 12.0),
            Align2::LEFT_CENTER,
            state.acct_hint,
            FontId::proportional(11.0),
            p.gold,
        );
    }

    // Right rail: Actions Card
    let actions_y = main_top + acct_h + gap;
    let actions_h = main_h - acct_h - gap;
    let actions_rect = Rect::from_min_size(pos2(rail_x, actions_y), vec2(rail_w, actions_h));
    ui.painter()
        .rect_filled(actions_rect, CornerRadius::same(12), p.card);
    ui.painter().rect_stroke(
        actions_rect,
        CornerRadius::same(12),
        Stroke::new(1.0_f32, p.line_soft),
        StrokeKind::Inside,
    );

    let pad = 14.0;
    let inner_w = rail_w - pad * 2.0;
    let bottom_y = actions_rect.max.y - pad;
    let sub_h = 34.0;
    let start_h = 44.0;
    let upd_h = 34.0;

    let sub_y = bottom_y - sub_h;
    let half_w = (inner_w - 8.0) * 0.5;
    let scan_r = Rect::from_min_size(pos2(rail_x + pad, sub_y), vec2(half_w, sub_h));
    let opt_r = Rect::from_min_size(pos2(scan_r.max.x + 8.0, sub_y), vec2(half_w, sub_h));
    let start_r = Rect::from_min_size(pos2(rail_x + pad, sub_y - 8.0 - start_h), vec2(inner_w, start_h));

    let banner_bottom = if state.show_update_btn {
        let upd_r = Rect::from_min_size(pos2(rail_x + pad, start_r.min.y - 8.0 - upd_h), vec2(inner_w, upd_h));
        let lbl = if state.update_armed {
            "Click to confirm"
        } else {
            "Update"
        };
        if custom_btn(
            ui,
            "cel_upd",
            upd_r,
            lbl,
            segoe_bold(12.5),
            Color32::from_rgb(0x7a, 0x3f, 0x86),
            Color32::from_rgb(0x90, 0x4d, 0x9e),
            Color32::from_rgb(0xa3, 0x5c, 0xb2),
            Color32::from_rgb(0xc0, 0x74, 0xd0),
            Color32::WHITE,
            CornerRadius::same(8),
            !state.busy && !state.needs_dir,
        )
        .clicked()
        {
            actions.update = true;
        }
        upd_r.min.y - 10.0
    } else {
        start_r.min.y - 10.0
    };

    // Tagline banner with smooth radial glow texture
    let banner_rect = Rect::from_min_max(
        pos2(rail_x + pad, actions_y + pad),
        pos2(rail_x + pad + inner_w, banner_bottom),
    );
    ui.painter()
        .rect_filled(banner_rect, CornerRadius::same(10), p.banner_bg);
    let glow_tex = assets.glow_tex(ui.ctx());
    let glow_painter = ui.painter().with_clip_rect(banner_rect.shrink(1.0));
    draw_soft_glow(
        &glow_painter,
        &glow_tex,
        pos2(banner_rect.max.x - 36.0, banner_rect.min.y + 42.0),
        190.0,
        p.gold_glow,
        match state.variant {
            CelestialVariant::Oled => 36,
            CelestialVariant::Midnight => 54,
            CelestialVariant::Light => 42,
        },
    );
    if !matches!(state.variant, CelestialVariant::Oled) {
        draw_soft_glow(
            &glow_painter,
            &glow_tex,
            pos2(banner_rect.min.x + 36.0, banner_rect.max.y - 30.0),
            165.0,
            p.cool_glow,
            38,
        );
    }
    ui.painter().rect_stroke(
        banner_rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, p.line_soft),
        StrokeKind::Inside,
    );

    let b_inner = banner_rect.shrink2(vec2(16.0, 14.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(b_inner), |ui| {
        ui.label(
            egui::RichText::new("CELESTIAL AETHER")
                .font(segoe_bold(10.0))
                .color(p.gold),
        );
        let top_pad = ((b_inner.height() - 104.0) * 0.5).max(12.0);
        ui.add_space(top_pad);
        ui.add(
            egui::Label::new(
                egui::RichText::new(
                    "Fast PKG verification, safe atomic updates, and multi-account switching.",
                )
                .font(segoe_bold(14.0))
                .color(p.text),
            )
            .wrap(),
        );
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.label(
                egui::RichText::new("Online-verified against official patch servers.")
                    .size(11.0)
                    .color(p.muted),
            );
        });
    });

    let start_enabled = !state.busy && !state.needs_dir && !state.stale && !state.launch_cooldown;
    let start_resp = ui.interact(
        start_r,
        egui::Id::new("cel_start"),
        if start_enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let start_alpha = if start_enabled { 1.0 } else { 0.45 };
    let (sc0, sc1) = if start_enabled && start_resp.hovered() {
        (
            Color32::from_rgb(0xed, 0xd1, 0x90),
            Color32::from_rgb(0xd4, 0xaa, 0x58),
        )
    } else {
        (
            Color32::from_rgb(0xe5, 0xc5, 0x7f),
            Color32::from_rgb(0xc8, 0x9c, 0x4a),
        )
    };
    let s_clip = ui.painter().with_clip_rect(start_r);
    let segs = 32;
    let step_x = start_r.width() / segs as f32;
    for i in 0..segs {
        let t = i as f32 / segs as f32;
        let raw = lerp_color(sc0, sc1, t);
        let col = lerp_color(p.card, raw, start_alpha);
        let x0 = start_r.min.x + i as f32 * step_x;
        let x1 = if i == segs - 1 {
            start_r.max.x
        } else {
            start_r.min.x + (i + 1) as f32 * step_x
        };
        let slice_rad = if i == 0 {
            CornerRadius { nw: 9, ne: 0, sw: 9, se: 0 }
        } else if i == segs - 1 {
            CornerRadius { nw: 0, ne: 9, sw: 0, se: 9 }
        } else {
            CornerRadius::ZERO
        };
        s_clip.rect_filled(Rect::from_min_max(pos2(x0, start_r.min.y), pos2(x1, start_r.max.y)), slice_rad, col);
    }
    let sb = Color32::from_rgba_unmultiplied(
        p.gold_btn_border.r(),
        p.gold_btn_border.g(),
        p.gold_btn_border.b(),
        (255.0 * start_alpha) as u8,
    );
    ui.painter().rect_stroke(
        start_r,
        CornerRadius::same(9),
        Stroke::new(1.0_f32, sb),
        StrokeKind::Inside,
    );
    let st = Color32::from_rgba_unmultiplied(
        p.gold_btn_text.r(),
        p.gold_btn_text.g(),
        p.gold_btn_text.b(),
        (255.0 * start_alpha) as u8,
    );
    ui.painter().text(
        start_r.center(),
        Align2::CENTER_CENTER,
        "Start Game",
        segoe_bold(14.5),
        st,
    );
    if start_enabled && start_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if start_resp.clicked() {
        actions.start = true;
    }

    if custom_btn(
        ui,
        "cel_scan",
        scan_r,
        "Full Scan",
        segoe_bold(12.0),
        p.surface_soft,
        p.surface_hover,
        p.line_soft,
        p.gold_line,
        p.text,
        CornerRadius::same(8),
        !state.busy && !state.needs_dir,
    )
    .clicked()
    {
        actions.scan = true;
    }

    if custom_btn(
        ui,
        "cel_opt",
        opt_r,
        "Options",
        segoe_bold(12.0),
        p.surface_soft,
        p.surface_hover,
        p.line_soft,
        p.gold_line,
        p.text,
        CornerRadius::same(8),
        !state.busy && !state.needs_dir,
    )
    .clicked()
    {
        actions.options = true;
    }

    // Footer (68px)
    let ftr_rect = Rect::from_min_size(pos2(1.0, CANVAS_H - 68.0), vec2(CANVAS_W - 2.0, 67.0));
    let ftr_radius = CornerRadius {
        nw: 0,
        ne: 0,
        sw: 13,
        se: 13,
    };
    ui.painter().rect_filled(ftr_rect, ftr_radius, p.footer_bg);
    ui.painter().line_segment(
        [
            pos2(ftr_rect.min.x, ftr_rect.min.y),
            pos2(ftr_rect.max.x, ftr_rect.min.y),
        ],
        Stroke::new(1.0_f32, p.line_soft),
    );

    let pill_w = if let Some((pill_text, _)) = state.upd_pill {
        let g = ui
            .painter()
            .layout_no_wrap(pill_text.clone(), segoe_bold(10.5), p.gold);
        g.size().x + 20.0
    } else {
        0.0
    };
    let status_w = (CANVAS_W - 36.0 - if pill_w > 0.0 { pill_w + 10.0 } else { 0.0 }).max(120.0);
    let status_rect = Rect::from_min_size(pos2(18.0, ftr_rect.min.y + 10.0), vec2(status_w, 18.0));
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(status_rect), |ui| {
        ui.add(
            egui::Label::new(
                egui::RichText::new(state.status)
                    .size(12.0)
                    .color(if state.status_alert {
                        if p.is_light {
                            Color32::from_rgb(0xdc, 0x26, 0x26)
                        } else {
                            Color32::from_rgb(0xf8, 0x71, 0x71)
                        }
                    } else {
                        p.text
                    }),
            )
            .truncate(),
        );
    });
    if let Some((pill_text, is_ready)) = state.upd_pill {
        let pr = Rect::from_min_size(
            pos2(CANVAS_W - 18.0 - pill_w, ftr_rect.min.y + 8.0),
            vec2(pill_w, 22.0),
        );
        let (fill, border, tc) = if *is_ready {
            (p.gold_btn_bg, p.gold_btn_border, p.gold_btn_text)
        } else {
            (p.gold_bg, p.gold_line, p.gold)
        };
        if custom_btn(
            ui,
            "cel_upd_pill",
            pr,
            pill_text,
            segoe_bold(10.5),
            fill,
            if *is_ready {
                Color32::from_rgb(0xe8, 0xc9, 0x84)
            } else {
                p.surface_hover
            },
            border,
            if *is_ready { border } else { p.gold },
            tc,
            CornerRadius::same(11),
            true,
        )
        .clicked()
        {
            actions.open_about_update = true;
        }
    }

    let b1_rect = Rect::from_min_size(pos2(18.0, ftr_rect.min.y + 34.0), vec2(CANVAS_W - 36.0, 9.0));
    let b2_rect = Rect::from_min_size(pos2(18.0, ftr_rect.min.y + 48.0), vec2(CANVAS_W - 36.0, 9.0));
    gradient_pill_bar(
        ui,
        b1_rect,
        p.surface_soft,
        p.line_soft,
        Color32::from_rgb(0x0e, 0xa5, 0xe9),
        Color32::from_rgb(0x38, 0xbd, 0xf8),
        Color32::from_rgb(0x7d, 0xd3, 0xfc),
        state.b1,
        false,
        time,
    );
    gradient_pill_bar(
        ui,
        b2_rect,
        p.surface_soft,
        p.line_soft,
        Color32::from_rgb(0x63, 0x66, 0xf1),
        Color32::from_rgb(0xa8, 0x55, 0xf7),
        Color32::from_rgb(0xc0, 0x84, 0xfc),
        state.b2,
        state.busy,
        time,
    );

    (actions, open_url)
}

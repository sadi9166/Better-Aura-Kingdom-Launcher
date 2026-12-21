//! Native X-Legend News Reader (zero WebView2).
//! Supports Official classic styling and Celestial Aether (Midnight, OLED, Light).

use crate::celestial::CelestialVariant;
use akos_core::news::{self, ArticleBlock, NewsArticle, NewsCategory, NewsItem, TextSpan};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId,
    Layout, Rect, Sense, Stroke, StrokeKind, Ui,
};
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewsThemeStyle {
    Official,
    Celestial(CelestialVariant),
}

struct NewsColors {
    bg: Color32,
    bar: Color32,
    bar_foot: Color32,
    line: Color32,
    text: Color32,
    text_strong: Color32,
    item_text: Color32,
    muted: Color32,
    accent: Color32,
    accent_bg: Color32,
    accent_hover: Color32,
    accent_line: Color32,
    row_hover: Color32,
    btn_bg: Color32,
    btn_line: Color32,
    link: Color32,
    t1100: Color32,
    t1200: Color32,
    t1300: Color32,
    is_official: bool,
    row_h: f32,
}

impl NewsColors {
    fn for_style(style: NewsThemeStyle) -> Self {
        match style {
            NewsThemeStyle::Official => Self {
                bg: Color32::WHITE,
                bar: Color32::from_rgb(0xd8, 0xe5, 0xe9),
                bar_foot: Color32::WHITE,
                line: Color32::from_rgb(0x65, 0x6f, 0x7e),
                text: Color32::from_rgb(0x66, 0x66, 0x66),
                text_strong: Color32::from_rgb(0x22, 0x22, 0x22),
                item_text: Color32::from_rgb(0x44, 0x44, 0x44),
                muted: Color32::from_rgb(0x66, 0x66, 0x66),
                accent: Color32::WHITE,
                accent_bg: Color32::from_rgb(0x65, 0x6f, 0x7e),
                accent_hover: Color32::from_rgb(0x3d, 0x49, 0x64),
                accent_line: Color32::from_rgb(0x55, 0x61, 0x7a),
                row_hover: Color32::from_rgb(0xe9, 0xf0, 0xf3),
                btn_bg: Color32::from_rgb(0x55, 0x61, 0x7a),
                btn_line: Color32::from_rgb(0x55, 0x61, 0x7a),
                link: Color32::from_rgb(0x3a, 0x64, 0xa0),
                t1100: Color32::from_rgb(0x7f, 0x88, 0x9c),
                t1200: Color32::from_rgb(0xa8, 0xb4, 0x92),
                t1300: Color32::from_rgb(0xbd, 0x83, 0x9c),
                is_official: true,
                row_h: 35.0,
            },
            NewsThemeStyle::Celestial(CelestialVariant::Midnight) => Self {
                bg: Color32::from_rgb(0x12, 0x1a, 0x2c),
                bar: Color32::from_rgb(0x0f, 0x17, 0x2a),
                bar_foot: Color32::from_rgb(0x0f, 0x17, 0x2a),
                line: Color32::from_rgba_unmultiplied(0x94, 0xa3, 0xb8, 0x2e),
                text: Color32::from_rgb(0xcb, 0xd5, 0xe1),
                text_strong: Color32::from_rgb(0xf1, 0xf5, 0xf9),
                item_text: Color32::from_rgb(0xe2, 0xe8, 0xf0),
                muted: Color32::from_rgb(0x94, 0xa3, 0xb8),
                accent: Color32::from_rgb(0xe2, 0xbe, 0x76),
                accent_bg: Color32::from_rgb(0x20, 0x24, 0x2f),
                accent_hover: Color32::from_rgb(0x2b, 0x30, 0x3d),
                accent_line: Color32::from_rgb(0x52, 0x4b, 0x3d),
                row_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 13),
                btn_bg: Color32::from_rgba_unmultiplied(255, 255, 255, 15),
                btn_line: Color32::from_rgba_unmultiplied(0x94, 0xa3, 0xb8, 0x33),
                link: Color32::from_rgb(0x7d, 0xd3, 0xfc),
                t1100: Color32::from_rgb(0x03, 0x74, 0xb0),
                t1200: Color32::from_rgb(0x04, 0x83, 0x5b),
                t1300: Color32::from_rgb(0xb1, 0x12, 0x38),
                is_official: false,
                row_h: 46.0,
            },
            NewsThemeStyle::Celestial(CelestialVariant::Oled) => Self {
                bg: Color32::BLACK,
                bar: Color32::from_rgb(0x05, 0x05, 0x05),
                bar_foot: Color32::from_rgb(0x05, 0x05, 0x05),
                line: Color32::from_rgb(0x22, 0x22, 0x26),
                text: Color32::from_rgb(0xe4, 0xe4, 0xe7),
                text_strong: Color32::WHITE,
                item_text: Color32::from_rgb(0xf4, 0xf4, 0xf5),
                muted: Color32::from_rgb(0xa1, 0xa1, 0xaa),
                accent: Color32::from_rgb(0xf0, 0xcb, 0x7e),
                accent_bg: Color32::from_rgb(0x1b, 0x17, 0x0e),
                accent_hover: Color32::from_rgb(0x2a, 0x23, 0x16),
                accent_line: Color32::from_rgb(0x4d, 0x41, 0x28),
                row_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                btn_bg: Color32::from_rgb(0x0c, 0x0c, 0x0e),
                btn_line: Color32::from_rgba_unmultiplied(255, 255, 255, 0x29),
                link: Color32::from_rgb(0x7d, 0xd3, 0xfc),
                t1100: Color32::from_rgb(0x03, 0x74, 0xb0),
                t1200: Color32::from_rgb(0x04, 0x83, 0x5b),
                t1300: Color32::from_rgb(0xb1, 0x12, 0x38),
                is_official: false,
                row_h: 46.0,
            },
            NewsThemeStyle::Celestial(CelestialVariant::Light) => Self {
                bg: Color32::WHITE,
                bar: Color32::from_rgb(0xf1, 0xf5, 0xf9),
                bar_foot: Color32::from_rgb(0xf8, 0xfa, 0xfc),
                line: Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 0x1f),
                text: Color32::from_rgb(0x33, 0x41, 0x55),
                text_strong: Color32::from_rgb(0x0f, 0x17, 0x2a),
                item_text: Color32::from_rgb(0x1e, 0x29, 0x3b),
                muted: Color32::from_rgb(0x64, 0x74, 0x8b),
                accent: Color32::from_rgb(0x9a, 0x6b, 0x16),
                accent_bg: Color32::from_rgb(0xf6, 0xef, 0xe0),
                accent_hover: Color32::from_rgb(0xed, 0xe1, 0xc7),
                accent_line: Color32::from_rgb(0xd8, 0xc3, 0x99),
                row_hover: Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 10),
                btn_bg: Color32::WHITE,
                btn_line: Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 0x29),
                link: Color32::from_rgb(0x03, 0x69, 0xa1),
                t1100: Color32::from_rgb(0x03, 0x74, 0xb0),
                t1200: Color32::from_rgb(0x04, 0x83, 0x5b),
                t1300: Color32::from_rgb(0xb1, 0x12, 0x38),
                is_official: false,
                row_h: 46.0,
            },
        }
    }

    fn tag_color(&self, cat: &str) -> Color32 {
        match cat {
            "1200" => self.t1200,
            "1300" => self.t1300,
            _ => self.t1100,
        }
    }
}

enum NewsMsg {
    ListLoaded {
        serial: u64,
        category: NewsCategory,
        page: news::NewsPage,
    },
    ListError {
        serial: u64,
        err: String,
    },
    DetailLoaded {
        serial: u64,
        article: NewsArticle,
        blocks: Vec<ArticleBlock>,
    },
    DetailError {
        serial: u64,
        err: String,
    },
}

pub struct NewsState {
    pub category: NewsCategory,
    pub page: u32,
    pub page_max: u32,
    pub items: Vec<NewsItem>,
    pub loading_list: bool,
    pub list_error: Option<String>,

    pub detail_open: bool,
    pub loading_detail: bool,
    pub active_item: Option<NewsItem>,
    pub article: Option<NewsArticle>,
    pub article_blocks: Vec<ArticleBlock>,
    pub detail_error: Option<String>,

    list_serial: u64,
    detail_serial: u64,
    tx: Sender<NewsMsg>,
    rx: Receiver<NewsMsg>,
}

impl Default for NewsState {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            category: NewsCategory::Latest,
            page: 1,
            page_max: 1,
            items: Vec::new(),
            loading_list: false,
            list_error: None,

            detail_open: false,
            loading_detail: false,
            active_item: None,
            article: None,
            article_blocks: Vec::new(),
            detail_error: None,

            list_serial: 0,
            detail_serial: 0,
            tx,
            rx,
        }
    }
}

impl NewsState {
    pub fn load_list(&mut self, category: NewsCategory, page: u32, ctx: &egui::Context) {
        self.category = category;
        self.page = page.max(1);
        self.detail_open = false;
        self.loading_list = true;
        self.list_error = None;
        self.list_serial += 1;
        let serial = self.list_serial;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        let target_page = self.page;
        std::thread::spawn(move || {
            match news::fetch_news_list(category, target_page) {
                Ok(p) => {
                    let _ = tx.send(NewsMsg::ListLoaded {
                        serial,
                        category,
                        page: p,
                    });
                }
                Err(e) => {
                    let _ = tx.send(NewsMsg::ListError {
                        serial,
                        err: format!("{e:#}"),
                    });
                }
            }
            ctx_c.request_repaint();
        });
    }

    pub fn open_article(&mut self, item: NewsItem, ctx: &egui::Context) {
        self.detail_open = true;
        self.loading_detail = true;
        self.detail_error = None;
        self.article = None;
        self.article_blocks.clear();
        self.active_item = Some(item.clone());
        self.detail_serial += 1;
        let serial = self.detail_serial;
        let tx = self.tx.clone();
        let ctx_c = ctx.clone();
        std::thread::spawn(move || {
            match news::fetch_news_detail(&item.idx) {
                Ok(article) => {
                    let blocks = news::parse_article_html(&article.html);
                    let _ = tx.send(NewsMsg::DetailLoaded {
                        serial,
                        article,
                        blocks,
                    });
                }
                Err(e) => {
                    let _ = tx.send(NewsMsg::DetailError {
                        serial,
                        err: format!("{e:#}"),
                    });
                }
            }
            ctx_c.request_repaint();
        });
    }

    pub fn close_detail(&mut self) {
        self.detail_serial += 1;
        self.detail_open = false;
        self.loading_detail = false;
    }

    pub fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                NewsMsg::ListLoaded {
                    serial,
                    category,
                    page,
                } if serial == self.list_serial => {
                    self.category = category;
                    self.page = page.page;
                    self.page_max = page.page_max;
                    self.items = page.items;
                    self.loading_list = false;
                    self.list_error = None;
                }
                NewsMsg::ListError { serial, err } if serial == self.list_serial => {
                    self.loading_list = false;
                    self.list_error = Some(err);
                }
                NewsMsg::DetailLoaded {
                    serial,
                    article,
                    blocks,
                } if serial == self.detail_serial => {
                    self.loading_detail = false;
                    self.article = Some(article);
                    self.article_blocks = blocks;
                    self.detail_error = None;
                }
                NewsMsg::DetailError { serial, err } if serial == self.detail_serial => {
                    self.loading_detail = false;
                    if let Some(fb) = self
                        .active_item
                        .as_ref()
                        .and_then(|i| i.fallback_content.clone())
                    {
                        self.article_blocks = news::parse_article_html(&fb);
                        self.detail_error = None;
                    } else {
                        self.detail_error = Some(err);
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn normalize_news_text(s: &str) -> String {
    s.replace('【', "[").replace('】', "]")
}

fn ui_font(is_official: bool, size: f32, bold: bool) -> FontId {
    if is_official {
        let fam = if bold { "arial_bold" } else { "arial" };
        FontId::new(size, FontFamily::Name(fam.into()))
    } else if bold {
        FontId::new(size, FontFamily::Name("segoe_bold".into()))
    } else {
        FontId::proportional(size)
    }
}

fn render_spans(
    ui: &mut Ui,
    spans: &[TextSpan],
    c: &NewsColors,
    prefix: Option<String>,
    open_url: &mut Option<String>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
        if let Some(pfx) = prefix {
            ui.label(
                egui::RichText::new(pfx)
                    .font(ui_font(c.is_official, 13.0, true))
                    .line_height(Some(21.0))
                    .color(c.text_strong),
            );
        }
        for sp in spans {
            if sp.text == "\n" {
                ui.end_row();
                continue;
            }
            let display = normalize_news_text(&sp.text);
            if let Some(url) = &sp.link {
                let txt = egui::RichText::new(display)
                    .font(ui_font(c.is_official, 13.0, sp.bold))
                    .line_height(Some(21.0))
                    .color(c.link)
                    .underline();
                let resp = ui.add(egui::Label::new(txt).sense(Sense::click()));
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    *open_url = Some(url.clone());
                }
            } else {
                let mut rt = egui::RichText::new(display)
                    .font(ui_font(c.is_official, 13.0, sp.bold))
                    .line_height(Some(21.0))
                    .color(if sp.bold {
                        c.text_strong
                    } else {
                        c.item_text
                    });
                if sp.italic {
                    rt = rt.italics();
                }
                ui.label(rt);
            }
        }
    });
}

fn small_btn(
    ui: &mut Ui,
    id: &str,
    rect: Rect,
    text: &str,
    fill: Color32,
    hover_fill: Color32,
    border: Color32,
    text_color: Color32,
    hover_text: Color32,
    radius: CornerRadius,
    font: FontId,
) -> egui::Response {
    let resp = ui.interact(rect, egui::Id::new(id), Sense::click());
    let hovered = resp.hovered();
    ui.painter()
        .rect_filled(rect, radius, if hovered { hover_fill } else { fill });
    ui.painter()
        .rect_stroke(rect, radius, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        font,
        if hovered { hover_text } else { text_color },
    );
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

pub fn render_news_pane(
    ui: &mut Ui,
    rect: Rect,
    style: NewsThemeStyle,
    state: &mut NewsState,
) -> Option<String> {
    let c = NewsColors::for_style(style);
    let corner = if c.is_official {
        CornerRadius::ZERO
    } else {
        CornerRadius::same(12)
    };
    let top_corner = if c.is_official {
        CornerRadius::ZERO
    } else {
        CornerRadius {
            nw: 11,
            ne: 11,
            sw: 0,
            se: 0,
        }
    };
    let bot_corner = if c.is_official {
        CornerRadius::ZERO
    } else {
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: 11,
            se: 11,
        }
    };

    ui.painter().rect_filled(rect, corner, c.bg);
    if !c.is_official {
        ui.painter()
            .rect_stroke(rect, corner, Stroke::new(1.0_f32, c.line), StrokeKind::Inside);
    }

    let inner = if c.is_official {
        rect
    } else {
        rect.shrink(1.0)
    };

    let mut open_url: Option<String> = None;

    if state.detail_open {
        let bar_h = 44.0;
        let bar_rect = Rect::from_min_size(inner.min, vec2(inner.width(), bar_h));
        ui.painter().rect_filled(bar_rect, top_corner, c.bar);
        ui.painter().line_segment(
            [
                pos2(bar_rect.min.x, bar_rect.max.y),
                pos2(bar_rect.max.x, bar_rect.max.y),
            ],
            Stroke::new(1.0_f32, c.line),
        );

        let btn_radius = if c.is_official {
            CornerRadius::ZERO
        } else {
            CornerRadius::same(6)
        };
        let back_rect = Rect::from_min_size(pos2(bar_rect.min.x + 12.0, bar_rect.center().y - 13.0), vec2(66.0, 26.0));
        if small_btn(
            ui,
            "news_back",
            back_rect,
            "← Back",
            c.btn_bg,
            c.accent_hover,
            c.btn_line,
            if c.is_official { Color32::WHITE } else { c.item_text },
            if c.is_official { Color32::WHITE } else { c.accent },
            btn_radius,
            ui_font(c.is_official, 11.5, true),
        )
        .clicked()
        {
            state.close_detail();
            return None;
        }

        let open_post_rect = Rect::from_min_size(
            pos2(bar_rect.max.x - 86.0, bar_rect.center().y - 13.0),
            vec2(74.0, 26.0),
        );
        if small_btn(
            ui,
            "news_open_post",
            open_post_rect,
            "Open Post",
            c.btn_bg,
            c.accent_hover,
            c.btn_line,
            if c.is_official { Color32::WHITE } else { c.item_text },
            if c.is_official { Color32::WHITE } else { c.accent },
            btn_radius,
            ui_font(c.is_official, 11.5, true),
        )
        .clicked()
        {
            let url = state
                .article
                .as_ref()
                .map(|a| a.url.clone())
                .or_else(|| state.active_item.as_ref().map(|i| news::post_url(&i.idx)))
                .unwrap_or_else(|| news::NEWS_SITE_URL.to_string());
            open_url = Some(url);
        }

        if let Some(item) = &state.active_item {
            let tag_rect = Rect::from_min_size(
                pos2(back_rect.max.x + 8.0, bar_rect.center().y - 10.0),
                vec2(68.0, 20.0),
            );
            ui.painter().rect_filled(
                tag_rect,
                if c.is_official {
                    CornerRadius::ZERO
                } else {
                    CornerRadius::same(99)
                },
                c.tag_color(&item.category),
            );
            ui.painter().text(
                tag_rect.center(),
                Align2::CENTER_CENTER,
                &item.tag_label,
                ui_font(c.is_official, 9.5, true),
                Color32::WHITE,
            );

            let date_str = if item.opendate.len() >= 10 {
                &item.opendate[..10]
            } else {
                &item.opendate
            };
            let date_w = 72.0;
            let date_pos = pos2(open_post_rect.min.x - 10.0, bar_rect.center().y);
            ui.painter().text(
                date_pos,
                Align2::RIGHT_CENTER,
                date_str,
                ui_font(c.is_official, 11.0, false),
                c.muted,
            );

            let title = normalize_news_text(
                state
                    .article
                    .as_ref()
                    .filter(|a| !a.title.trim().is_empty())
                    .map(|a| a.title.as_str())
                    .unwrap_or(&item.title),
            );
            let title_rect = Rect::from_min_max(
                pos2(tag_rect.max.x + 8.0, bar_rect.min.y),
                pos2(open_post_rect.min.x - date_w - 14.0, bar_rect.max.y),
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(title_rect), |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(title)
                                .font(ui_font(c.is_official, 13.0, true))
                                .color(c.text_strong),
                        )
                        .truncate(),
                    );
                });
            });
        }

        let body_rect = Rect::from_min_max(pos2(inner.min.x, bar_rect.max.y + 1.0), inner.max)
            .shrink2(vec2(20.0, 16.0));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(body_rect), |ui| {
            if state.loading_detail {
                ui.label(
                    egui::RichText::new("Loading article…")
                        .font(ui_font(c.is_official, 12.5, false))
                        .color(c.muted),
                );
            } else if let Some(err) = &state.detail_error {
                ui.label(
                    egui::RichText::new(format!("Could not load this article: {err}"))
                        .font(ui_font(c.is_official, 12.5, false))
                        .color(c.muted),
                );
            } else if state.article_blocks.is_empty() {
                ui.label(
                    egui::RichText::new("No content available for this post.")
                        .font(ui_font(c.is_official, 12.5, false))
                        .color(c.muted),
                );
            } else {
                let hr_color = if c.is_official {
                    Color32::from_rgb(0xd8, 0xdf, 0xe5)
                } else {
                    c.line
                };
                egui::ScrollArea::vertical()
                    .id_salt("news_detail_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for block in &state.article_blocks {
                            match block {
                                ArticleBlock::Paragraph(spans) => {
                                    render_spans(ui, spans, &c, None, &mut open_url);
                                    ui.add_space(12.0);
                                }
                                ArticleBlock::ListItem {
                                    ordered,
                                    index,
                                    spans,
                                } => {
                                    let pfx = if *ordered {
                                        format!("{index}. ")
                                    } else {
                                        "• ".to_string()
                                    };
                                    ui.horizontal(|ui| {
                                        ui.add_space(12.0);
                                        render_spans(ui, spans, &c, Some(pfx), &mut open_url);
                                    });
                                    ui.add_space(6.0);
                                }
                                ArticleBlock::HorizontalRule => {
                                    ui.add_space(14.0);
                                    let (hr_r, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 2.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().line_segment(
                                        [
                                            pos2(hr_r.min.x, hr_r.center().y),
                                            pos2(hr_r.max.x, hr_r.center().y),
                                        ],
                                        Stroke::new(1.0_f32, hr_color),
                                    );
                                    ui.add_space(14.0);
                                }
                            }
                        }
                    });
            }
        });

        return open_url;
    }

    // ---- List View ----
    let tab_h = 42.0;
    let tab_bar = Rect::from_min_size(inner.min, vec2(inner.width(), tab_h));
    ui.painter().rect_filled(tab_bar, top_corner, c.bar);
    ui.painter().line_segment(
        [
            pos2(tab_bar.min.x, tab_bar.max.y),
            pos2(tab_bar.max.x, tab_bar.max.y),
        ],
        Stroke::new(1.0_f32, c.line),
    );

    let cats = [
        NewsCategory::Latest,
        NewsCategory::Event,
        NewsCategory::Update,
        NewsCategory::Important,
    ];
    let tab_w = tab_bar.width() / 4.0;
    let mut clicked_tab = None;
    for (i, cat) in cats.iter().enumerate() {
        let tr = Rect::from_min_size(pos2(tab_bar.min.x + i as f32 * tab_w, tab_bar.min.y), vec2(tab_w, tab_h));
        let active = state.category == *cat;
        let resp = ui.interact(tr, egui::Id::new(("news_tab", i)), Sense::click());
        let hovered = resp.hovered();

        if c.is_official {
            let fill = if active {
                c.accent_bg
            } else if hovered {
                Color32::from_rgb(0xc9, 0xdb, 0xe0)
            } else {
                c.bar
            };
            ui.painter().rect_filled(tr, CornerRadius::ZERO, fill);
            if i > 0 {
                ui.painter().line_segment(
                    [pos2(tr.min.x, tr.min.y), pos2(tr.min.x, tr.max.y)],
                    Stroke::new(1.0_f32, Color32::WHITE),
                );
            }
            let tc = if active {
                Color32::WHITE
            } else if hovered {
                Color32::from_rgb(0x22, 0x22, 0x22)
            } else {
                Color32::from_rgb(0x55, 0x55, 0x55)
            };
            ui.painter().text(
                tr.center(),
                Align2::CENTER_CENTER,
                cat.label(),
                ui_font(true, 11.5, true),
                tc,
            );
        } else {
            let tc = if active {
                c.accent
            } else if hovered {
                c.text_strong
            } else {
                c.muted
            };
            if active {
                let rad = if i == 0 {
                    CornerRadius { nw: 11, ne: 0, sw: 0, se: 0 }
                } else if i == 3 {
                    CornerRadius { nw: 0, ne: 11, sw: 0, se: 0 }
                } else {
                    CornerRadius::ZERO
                };
                ui.painter().rect_filled(tr, rad, c.accent_bg);
                ui.painter().line_segment(
                    [pos2(tr.min.x, tr.max.y - 1.0), pos2(tr.max.x, tr.max.y - 1.0)],
                    Stroke::new(2.0_f32, c.accent),
                );
            } else if hovered {
                ui.painter().rect_filled(tr, CornerRadius::ZERO, c.row_hover);
            }
            ui.painter().text(
                tr.center(),
                Align2::CENTER_CENTER,
                cat.label(),
                ui_font(false, 12.5, true),
                tc,
            );
        }
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() && !active {
            clicked_tab = Some(*cat);
        }
    }
    if let Some(cat) = clicked_tab {
        state.load_list(cat, 1, ui.ctx());
    }

    // Pagination footer
    let foot_h = 44.0;
    let foot_rect = Rect::from_min_size(pos2(inner.min.x, inner.max.y - foot_h), vec2(inner.width(), foot_h));
    ui.painter().rect_filled(foot_rect, bot_corner, c.bar_foot);
    if !c.is_official {
        ui.painter().line_segment(
            [
                pos2(foot_rect.min.x, foot_rect.min.y),
                pos2(foot_rect.max.x, foot_rect.min.y),
            ],
            Stroke::new(1.0_f32, c.line),
        );
    }

    // List rows
    let list_rect = Rect::from_min_max(
        pos2(inner.min.x + 10.0, tab_bar.max.y + 10.0),
        pos2(inner.max.x - 10.0, foot_rect.min.y - 6.0),
    );
    if state.loading_list && state.items.is_empty() {
        ui.painter().text(
            pos2(list_rect.center().x, list_rect.min.y + 36.0),
            Align2::CENTER_CENTER,
            "Loading news…",
            ui_font(c.is_official, 13.0, false),
            c.muted,
        );
    } else if state.list_error.is_some() && state.items.is_empty() {
        ui.painter().text(
            pos2(list_rect.center().x, list_rect.min.y + 36.0),
            Align2::CENTER_CENTER,
            "News is unavailable right now.",
            ui_font(c.is_official, 13.0, false),
            c.muted,
        );
    } else {
        let gap = if c.is_official { 2.0 } else { 4.0 };
        let mut clicked_item: Option<NewsItem> = None;
        for (i, item) in state.items.iter().take(7).enumerate() {
            let y = list_rect.min.y + i as f32 * (c.row_h + gap);
            if y + c.row_h > list_rect.max.y + 4.0 {
                break;
            }
            let rr = Rect::from_min_size(pos2(list_rect.min.x, y), vec2(list_rect.width(), c.row_h));
            let resp = ui.interact(rr, egui::Id::new(("news_row", i, &item.idx)), Sense::click());
            let hovered = ui.rect_contains_pointer(rr);
            let rr_rad = if c.is_official {
                CornerRadius::ZERO
            } else {
                CornerRadius::same(8)
            };
            if hovered {
                ui.painter().rect_filled(rr, rr_rad, c.row_hover);
                if !c.is_official {
                    ui.painter().rect_stroke(
                        rr,
                        rr_rad,
                        Stroke::new(1.0_f32, c.accent_line),
                        StrokeKind::Inside,
                    );
                }
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }

            let badge_w = if c.is_official { 96.0 } else { 86.0 };
            let badge_rect = Rect::from_min_size(pos2(rr.min.x + 10.0, rr.center().y - 11.0), vec2(badge_w, 22.0));
            ui.painter().rect_filled(
                badge_rect,
                if c.is_official {
                    CornerRadius::ZERO
                } else {
                    CornerRadius::same(99)
                },
                c.tag_color(&item.category),
            );
            ui.painter().text(
                badge_rect.center(),
                Align2::CENTER_CENTER,
                &item.tag_label,
                ui_font(c.is_official, 11.0, true),
                Color32::WHITE,
            );

            ui.painter().text(
                pos2(rr.max.x - 10.0, rr.center().y),
                Align2::RIGHT_CENTER,
                &item.short_date,
                ui_font(c.is_official, 11.5, false),
                c.muted,
            );

            let title_rect = Rect::from_min_max(
                pos2(badge_rect.max.x + 10.0, rr.min.y),
                pos2(rr.max.x - 56.0, rr.max.y),
            );
            let display_title = normalize_news_text(&item.title);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(title_rect), |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(display_title)
                                .font(ui_font(c.is_official, 13.5, false))
                                .color(if hovered { c.text_strong } else { c.item_text }),
                        )
                        .truncate()
                        .selectable(false),
                    );
                });
            });

            if resp.clicked() {
                clicked_item = Some(item.clone());
            }
        }
        if let Some(item) = clicked_item {
            state.open_article(item, ui.ctx());
        }
    }

    // Pagination buttons
    if state.page_max > 0 {
        let cur = state.page.max(1).min(state.page_max);
        let max = state.page_max;
        let mut near = BTreeSet::new();
        for n in [1, cur.saturating_sub(1), cur, cur + 1, max] {
            if n >= 1 && n <= max {
                near.insert(n);
            }
        }
        if cur == 1 && max >= 3 {
            near.insert(3);
        }

        enum PgTok {
            Btn(String, u32, bool),
            Ellipsis,
        }
        let mut toks = Vec::new();
        toks.push(PgTok::Btn("<".to_string(), cur.saturating_sub(1).max(1), false));
        let mut last = 0;
        for n in near {
            if last > 0 && n > last + 1 {
                toks.push(PgTok::Ellipsis);
            }
            toks.push(PgTok::Btn(n.to_string(), n, n == cur));
            last = n;
        }
        toks.push(PgTok::Btn(">".to_string(), (cur + 1).min(max), false));

        let gap = 6.0;
        let btn_h = 26.0;
        let btn_w = 26.0;
        let total_w = toks.len() as f32 * btn_w + (toks.len().saturating_sub(1)) as f32 * gap;
        let mut x = foot_rect.center().x - total_w * 0.5;
        let y = foot_rect.center().y - btn_h * 0.5;
        let pg_rad = if c.is_official {
            CornerRadius::ZERO
        } else {
            CornerRadius::same(6)
        };
        let mut goto_page: Option<u32> = None;
        for (i, tok) in toks.iter().enumerate() {
            let br = Rect::from_min_size(pos2(x, y), vec2(btn_w, btn_h));
            match tok {
                PgTok::Ellipsis => {
                    ui.painter().text(
                        br.center(),
                        Align2::CENTER_CENTER,
                        "…",
                        ui_font(c.is_official, 12.0, false),
                        c.muted,
                    );
                }
                PgTok::Btn(lbl, target, active) => {
                    let (fill, border, tc) = if c.is_official {
                        if *active {
                            (Color32::WHITE, c.btn_line, c.btn_line)
                        } else {
                            (c.btn_bg, c.btn_line, Color32::WHITE)
                        }
                    } else if *active {
                        (c.accent_bg, c.accent, c.accent)
                    } else {
                        (c.btn_bg, c.btn_line, c.text)
                    };
                    let resp = small_btn(
                        ui,
                        &format!("news_pg_{i}_{lbl}"),
                        br,
                        lbl,
                        fill,
                        c.accent_hover,
                        if *active && !c.is_official {
                            c.accent
                        } else {
                            border
                        },
                        tc,
                        if c.is_official { Color32::WHITE } else { c.accent },
                        pg_rad,
                        ui_font(c.is_official, 11.5, true),
                    );
                    if resp.clicked() && *target != cur {
                        goto_page = Some(*target);
                    }
                }
            }
            x += btn_w + gap;
        }
        if let Some(p) = goto_page {
            state.load_list(state.category, p, ui.ctx());
        }
    }

    open_url
}

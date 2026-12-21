//! Embedded PNG assets and lazy GPU texture cache for the native launcher UI.
//! Reuses the existing assets in `launcher/ui/` via `include_bytes!` (zero duplicate PNGs).

use akos_core::theme::SpriteSet;
use eframe::egui::{self, ColorImage, FontData, FontDefinitions, FontFamily, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::Arc;

const BG_SORCERER: &[u8] = include_bytes!("../assets/ui/skins/classic-sorcerer.png");
const BG_ASTRAEA: &[u8] = include_bytes!("../assets/ui/skins/eidolon-astraea.png");
const BG_SERENA: &[u8] = include_bytes!("../assets/ui/skins/eidolon-serena.png");
const BG_DANTE: &[u8] = include_bytes!("../assets/ui/skins/eidolon-dante.png");
const BG_TYR: &[u8] = include_bytes!("../assets/ui/skins/eidolon-tyr.png");
const BG_CHIBI: &[u8] = include_bytes!("../assets/ui/bg.png");
const BG_WHIPMASTER: &[u8] = include_bytes!("../assets/ui/skins/whipmaster.png");
const CLOSE_PNG: &[u8] = include_bytes!("../assets/ui/close.png");
const APP_ICON_ICO: &[u8] = include_bytes!("../assets/icon.ico");

// Pre-cropped 392x148 (2x HiDPI) rounded portrait thumbnails so Options -> Themes never decodes full skins.
const THUMB_SORCERER: &[u8] = include_bytes!("../assets/ui/thumbs/sorcerer.png");
const THUMB_ASTRAEA: &[u8] = include_bytes!("../assets/ui/thumbs/astraea.png");
const THUMB_SERENA: &[u8] = include_bytes!("../assets/ui/thumbs/serena.png");
const THUMB_DANTE: &[u8] = include_bytes!("../assets/ui/thumbs/dante.png");
const THUMB_TYR: &[u8] = include_bytes!("../assets/ui/thumbs/tyr.png");
const THUMB_WHIPMASTER: &[u8] = include_bytes!("../assets/ui/thumbs/whipmaster.png");
const THUMB_CHIBI: &[u8] = include_bytes!("../assets/ui/thumbs/chibi.png");

// Sprite Set B (silver-lavender buttons & bars — 2015 Astraea, 2018 Tyr, 2020 Chibi, 2021 Whipmaster)
const SET_B_TRACK: &[u8] = include_bytes!("../assets/ui/track.png");
const SET_B_BLUE: &[u8] = include_bytes!("../assets/ui/blue.png");
const SET_B_PURPLE: &[u8] = include_bytes!("../assets/ui/purple.png");
const SET_B_SCAN: &[u8] = include_bytes!("../assets/ui/scan.png");
const SET_B_OPTIONS: &[u8] = include_bytes!("../assets/ui/options.png");
const SET_B_FB: &[u8] = include_bytes!("../assets/ui/fb.png");
const SET_B_START: &[u8] = include_bytes!("../assets/ui/start.png");

// Sprite Set A (gold-rimmed classic buttons & bars — 2014 Sorcerer, 2016 Serena, 2018 Dante)
const SET_A_TRACK: &[u8] = include_bytes!("../assets/ui/skins/set-a/track.png");
const SET_A_BLUE: &[u8] = include_bytes!("../assets/ui/skins/set-a/blue.png");
const SET_A_PURPLE: &[u8] = include_bytes!("../assets/ui/skins/set-a/purple.png");
const SET_A_SCAN: &[u8] = include_bytes!("../assets/ui/skins/set-a/scan.png");
const SET_A_OPTIONS: &[u8] = include_bytes!("../assets/ui/skins/set-a/options.png");
const SET_A_FB: &[u8] = include_bytes!("../assets/ui/skins/set-a/fb.png");
const SET_A_START: &[u8] = include_bytes!("../assets/ui/skins/set-a/start.png");

pub fn bg_bytes(theme_id: &str) -> &'static [u8] {
    match theme_id {
        "official-sorcerer" => BG_SORCERER,
        "official-astraea" => BG_ASTRAEA,
        "official-serena" => BG_SERENA,
        "official-dante" => BG_DANTE,
        "official-tyr" => BG_TYR,
        "official-whipmaster" => BG_WHIPMASTER,
        _ => BG_CHIBI,
    }
}

/// Returns `(png_bytes, dst_x, dst_y, dst_w, dst_h)` for the 5 Official sprite buttons
/// so the `wgpu` Win32 region mask includes opaque button pixels outside the skin silhouette.
pub fn button_sprite_bytes(set: SpriteSet) -> [(&'static [u8], u32, u32, u32, u32); 5] {
    match set {
        SpriteSet::SetA => [
            (SET_A_SCAN, 806, 448, 66, 72),
            (SET_A_OPTIONS, 695, 543, 66, 72),
            (SET_A_FB, 874, 486, 66, 72),
            (SET_A_START, 760, 508, 123, 124),
            (CLOSE_PNG, 656, 130, 22, 22),
        ],
        SpriteSet::SetB | SpriteSet::None => [
            (SET_B_SCAN, 806, 448, 66, 72),
            (SET_B_OPTIONS, 695, 543, 66, 72),
            (SET_B_FB, 874, 486, 66, 72),
            (SET_B_START, 760, 508, 123, 124),
            (CLOSE_PNG, 656, 130, 22, 22),
        ],
    }
}

fn thumb_bytes(theme_id: &str) -> &'static [u8] {
    match theme_id {
        "official-sorcerer" => THUMB_SORCERER,
        "official-astraea" => THUMB_ASTRAEA,
        "official-serena" => THUMB_SERENA,
        "official-dante" => THUMB_DANTE,
        "official-tyr" => THUMB_TYR,
        "official-whipmaster" => THUMB_WHIPMASTER,
        _ => THUMB_CHIBI,
    }
}

fn decode_png(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .expect("embedded PNG should decode")
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    ctx.load_texture(name, color, TextureOptions::LINEAR)
}

#[derive(Clone)]
pub struct SpriteTextures {
    pub track: TextureHandle,
    pub blue: TextureHandle,
    pub purple: TextureHandle,
    pub scan: TextureHandle,
    pub options: TextureHandle,
    pub fb: TextureHandle,
    pub start: TextureHandle,
    pub close: TextureHandle,
}

pub struct AssetCache {
    active_bg: Option<(String, TextureHandle)>,
    thumbs: HashMap<String, TextureHandle>,
    close: Option<TextureHandle>,
    glow: Option<TextureHandle>,
    set_a: Option<SpriteTextures>,
    set_b: Option<SpriteTextures>,
}

impl Default for AssetCache {
    fn default() -> Self {
        Self {
            active_bg: None,
            thumbs: HashMap::new(),
            close: None,
            glow: None,
            set_a: None,
            set_b: None,
        }
    }
}

impl AssetCache {
    pub fn clear_thumbs(&mut self) {
        self.thumbs.clear();
    }

    pub fn clear_official_textures(&mut self) {
        self.active_bg = None;
        self.set_a = None;
        self.set_b = None;
        self.close = None;
    }

    /// Loads a pre-cropped 2x HiDPI character portrait thumbnail without decoding full skins.
    pub fn theme_thumb(&mut self, ctx: &egui::Context, theme_id: &str) -> TextureHandle {
        if let Some(tex) = self.thumbs.get(theme_id) {
            return tex.clone();
        }
        let tex = decode_png(ctx, &format!("thumb:{theme_id}"), thumb_bytes(theme_id));
        self.thumbs.insert(theme_id.to_string(), tex.clone());
        tex
    }
    pub fn glow_tex(&mut self, ctx: &egui::Context) -> TextureHandle {
        if let Some(tex) = &self.glow {
            return tex.clone();
        }
        let size = 128usize;
        let mut rgba = Vec::with_capacity(size * size * 4);
        let half = (size - 1) as f32 * 0.5;
        for y in 0..size {
            for x in 0..size {
                let dx = (x as f32 - half) / half;
                let dy = (y as f32 - half) / half;
                let d = (dx * dx + dy * dy).sqrt().min(1.0);
                let a = (1.0 - d).powf(2.2);
                rgba.push(255);
                rgba.push(255);
                rgba.push(255);
                rgba.push((a * 255.0).round() as u8);
            }
        }
        let img = ColorImage::from_rgba_unmultiplied([size, size], &rgba);
        let tex = ctx.load_texture("fx:radial_glow", img, TextureOptions::LINEAR);
        self.glow = Some(tex.clone());
        tex
    }
    pub fn background(&mut self, ctx: &egui::Context, theme_id: &str) -> TextureHandle {
        if let Some((id, tex)) = &self.active_bg {
            if id == theme_id {
                return tex.clone();
            }
        }
        // Evict the previous skin texture so switching skins doesn't grow GPU/RAM usage.
        let tex = decode_png(ctx, &format!("bg:{theme_id}"), bg_bytes(theme_id));
        self.active_bg = Some((theme_id.to_string(), tex.clone()));
        tex
    }

    pub fn close_tex(&mut self, ctx: &egui::Context) -> TextureHandle {
        if let Some(tex) = &self.close {
            return tex.clone();
        }
        let tex = decode_png(ctx, "btn:close", CLOSE_PNG);
        self.close = Some(tex.clone());
        tex
    }

    pub fn sprites(&mut self, ctx: &egui::Context, set: SpriteSet) -> SpriteTextures {
        let close = self.close_tex(ctx);
        match set {
            SpriteSet::SetA => {
                if let Some(s) = &self.set_a {
                    return s.clone();
                }
                let s = SpriteTextures {
                    track: decode_png(ctx, "seta:track", SET_A_TRACK),
                    blue: decode_png(ctx, "seta:blue", SET_A_BLUE),
                    purple: decode_png(ctx, "seta:purple", SET_A_PURPLE),
                    scan: decode_png(ctx, "seta:scan", SET_A_SCAN),
                    options: decode_png(ctx, "seta:options", SET_A_OPTIONS),
                    fb: decode_png(ctx, "seta:fb", SET_A_FB),
                    start: decode_png(ctx, "seta:start", SET_A_START),
                    close,
                };
                self.set_b = None;
                self.set_a = Some(s.clone());
                s
            }
            SpriteSet::SetB | SpriteSet::None => {
                if let Some(s) = &self.set_b {
                    return s.clone();
                }
                let s = SpriteTextures {
                    track: decode_png(ctx, "setb:track", SET_B_TRACK),
                    blue: decode_png(ctx, "setb:blue", SET_B_BLUE),
                    purple: decode_png(ctx, "setb:purple", SET_B_PURPLE),
                    scan: decode_png(ctx, "setb:scan", SET_B_SCAN),
                    options: decode_png(ctx, "setb:options", SET_B_OPTIONS),
                    fb: decode_png(ctx, "setb:fb", SET_B_FB),
                    start: decode_png(ctx, "setb:start", SET_B_START),
                    close,
                };
                self.set_a = None;
                self.set_b = Some(s.clone());
                s
            }
        }
    }
}

/// Loads `Segoe UI` (for Celestial Aether), `Arial` (for Official skins matching Launcher.exe),
/// and `Consolas` (monospace) using `FontDefinitions::empty()` so eframe's bundled default fonts
/// are neither compiled into the binary nor resident in RAM.
pub fn configure_windows_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();

    let prop_bytes = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\arial.ttf"))
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\tahoma.ttf"));
    if let Ok(bytes) = prop_bytes {
        fonts
            .font_data
            .insert("win_segoe".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("win_segoe".to_owned());
    }

    // Load Segoe UI Semibold (weight 600, matching CSS font-weight: 600 in v1) for Celestial
    // headings/buttons/tabs, falling back to Bold then Proportional.
    let semibold_bytes = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf"));
    if let Ok(bytes) = semibold_bytes {
        fonts
            .font_data
            .insert("win_segoe_sb".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Name("segoe_bold".into()))
            .or_default()
            .push("win_segoe_sb".to_owned());
    } else {
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .entry(FontFamily::Name("segoe_bold".into()))
            .or_default()
            .extend(prop);
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\arial.ttf") {
        fonts
            .font_data
            .insert("win_arial".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Name("arial".into()))
            .or_default()
            .push("win_arial".to_owned());
    } else {
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .entry(FontFamily::Name("arial".into()))
            .or_default()
            .extend(prop);
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\arialbd.ttf") {
        fonts
            .font_data
            .insert("win_arial_bold".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Name("arial_bold".into()))
            .or_default()
            .push("win_arial_bold".to_owned());
    } else {
        let fallback = fonts
            .families
            .get(&FontFamily::Name("arial".into()))
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .entry(FontFamily::Name("arial_bold".into()))
            .or_default()
            .extend(fallback);
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("win_consola".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("win_consola".to_owned());
    } else {
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .extend(prop);
    }

    ctx.set_fonts(fonts);
}

/// Decodes the embedded `icon.ico` for the runtime window/taskbar icon so `eframe`
/// does not override it with its built-in default `e` icon.
pub fn window_icon() -> Option<eframe::egui::IconData> {
    let img = image::load_from_memory_with_format(APP_ICON_ICO, image::ImageFormat::Ico)
        .ok()?
        .to_rgba8();
    let (width, height) = img.dimensions();
    Some(eframe::egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_decodes_rgba() {
        let icon = window_icon().expect("icon.ico should decode");
        assert!(icon.width > 0 && icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }
}

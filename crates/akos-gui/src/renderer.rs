//! Renderer selection, persistence, CLI override, and startup crash-guard fallback.

use std::path::Path;

const RENDERER_FILE: &str = "renderer.txt";
const STARTING_MARKER_FILE: &str = "renderer_starting.txt";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererChoice {
    Glow,
    Wgpu,
}

impl RendererChoice {
    pub const ALL: [Self; 2] = [Self::Glow, Self::Wgpu];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "glow" | "opengl" | "gl" => Some(Self::Glow),
            "wgpu" | "dx12" | "d3d12" | "vulkan" | "vk" => Some(Self::Wgpu),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Glow => "glow",
            Self::Wgpu => "wgpu",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Glow => "OpenGL (glow) — Recommended",
            Self::Wgpu => "DirectX 12 / Vulkan (wgpu)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Glow => "OpenGL",
            Self::Wgpu => "wgpu",
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Glow => Self::Wgpu,
            Self::Wgpu => Self::Glow,
        }
    }

    pub fn to_eframe(self) -> eframe::Renderer {
        match self {
            Self::Glow => eframe::Renderer::Glow,
            Self::Wgpu => eframe::Renderer::Wgpu,
        }
    }
}

pub fn load(state_dir: &Path) -> RendererChoice {
    std::fs::read_to_string(state_dir.join(RENDERER_FILE))
        .ok()
        .and_then(|s| RendererChoice::parse(&s))
        .unwrap_or(RendererChoice::Glow)
}

pub fn save(state_dir: &Path, choice: RendererChoice) -> std::io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    let tmp = state_dir.join(format!("{RENDERER_FILE}.tmp"));
    let dst = state_dir.join(RENDERER_FILE);
    std::fs::write(&tmp, format!("{}\n", choice.as_str()))?;
    std::fs::rename(tmp, dst)
}

pub fn read_pending_crash_marker(state_dir: &Path) -> Option<RendererChoice> {
    std::fs::read_to_string(state_dir.join(STARTING_MARKER_FILE))
        .ok()
        .and_then(|s| RendererChoice::parse(&s))
}

pub fn write_starting_marker(state_dir: &Path, choice: RendererChoice) {
    if std::fs::create_dir_all(state_dir).is_ok() {
        let _ = std::fs::write(
            state_dir.join(STARTING_MARKER_FILE),
            format!("{}\n", choice.as_str()),
        );
    }
}

pub fn clear_starting_marker(state_dir: &Path) {
    let _ = std::fs::remove_file(state_dir.join(STARTING_MARKER_FILE));
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CliArgs {
    pub renderer_override: Option<RendererChoice>,
    pub fallback_attempted: bool,
}

pub fn parse_cli_args<I, S>(args: I) -> CliArgs
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = CliArgs::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let s = arg.as_ref();
        if s == "--fallback-attempted" {
            out.fallback_attempted = true;
        } else if s == "--renderer" {
            if let Some(val) = iter.next() {
                if let Some(r) = RendererChoice::parse(val.as_ref()) {
                    out.renderer_override = Some(r);
                }
            }
        } else if let Some(val) = s.strip_prefix("--renderer=") {
            if let Some(r) = RendererChoice::parse(val) {
                out.renderer_override = Some(r);
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct StartupPlan {
    pub active: RendererChoice,
    pub saved: RendererChoice,
    pub cli_override: bool,
    pub fallback_attempted: bool,
    pub fallback_notice: Option<String>,
}

pub fn resolve_startup(state_dir: &Path, cli: &CliArgs) -> StartupPlan {
    let saved = load(state_dir);
    let crashed = read_pending_crash_marker(state_dir);

    if let Some(ovr) = cli.renderer_override {
        let notice = if cli.fallback_attempted {
            Some(format!(
                "Fell back to {} after {} failed to start.",
                ovr.short_label(),
                ovr.other().short_label()
            ))
        } else {
            None
        };
        return StartupPlan {
            active: ovr,
            saved,
            cli_override: !cli.fallback_attempted,
            fallback_attempted: cli.fallback_attempted,
            fallback_notice: notice,
        };
    }

    if let Some(prev) = crashed {
        clear_starting_marker(state_dir);
        let next = prev.other();
        return StartupPlan {
            active: next,
            saved,
            cli_override: false,
            fallback_attempted: true,
            fallback_notice: Some(format!(
                "Previous launch did not finish starting with {}; switched to {}.",
                prev.short_label(),
                next.short_label()
            )),
        };
    }

    StartupPlan {
        active: saved,
        saved,
        cli_override: false,
        fallback_attempted: cli.fallback_attempted,
        fallback_notice: None,
    }
}

#[cfg(windows)]
pub fn apply_wgpu_window_region(
    theme_id: &str,
    sprite_set: akos_core::theme::SpriteSet,
    is_official: bool,
    modal_open: bool,
    force_full: bool,
) -> Option<(i32, i32)> {
    use core::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WinRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct RgnDataHeader {
        dw_size: u32,
        i_type: u32,
        n_count: u32,
        n_rgn_size: u32,
        rc_bound: WinRect,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThreadId() -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn EnumThreadWindows(
            dw_thread_id: u32,
            lpfn: unsafe extern "system" fn(*mut c_void, isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn GetClientRect(hwnd: *mut c_void, lp_rect: *mut WinRect) -> i32;
        fn SetWindowRgn(hwnd: *mut c_void, hrgn: *mut c_void, b_redraw: i32) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateRoundRectRgn(
            x1: i32,
            y1: i32,
            x2: i32,
            y2: i32,
            w: i32,
            h: i32,
        ) -> *mut c_void;
        fn CreateRectRgn(x1: i32, y1: i32, x2: i32, y2: i32) -> *mut c_void;
        fn ExtCreateRegion(
            lpx: *const c_void,
            n_count: u32,
            lp_data: *const u8,
        ) -> *mut c_void;
        fn CombineRgn(
            hrgn_dst: *mut c_void,
            hrgn_src1: *mut c_void,
            hrgn_src2: *mut c_void,
            i_mode: i32,
        ) -> i32;
        fn DeleteObject(ho: *mut c_void) -> i32;
    }

    unsafe extern "system" fn find_visible_hwnd(hwnd: *mut c_void, lparam: isize) -> i32 {
        if IsWindowVisible(hwnd) != 0 {
            let out = lparam as *mut *mut c_void;
            *out = hwnd;
            0
        } else {
            1
        }
    }

    const RDH_RECTANGLES: u32 = 1;
    const RGN_OR: i32 = 2;

    unsafe {
        let mut hwnd: *mut c_void = core::ptr::null_mut();
        EnumThreadWindows(
            GetCurrentThreadId(),
            find_visible_hwnd,
            &mut hwnd as *mut *mut c_void as isize,
        );
        if hwnd.is_null() {
            return None;
        }

        let mut rc = WinRect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(hwnd, &mut rc) == 0 {
            return None;
        }
        let phys_w = rc.right - rc.left;
        let phys_h = rc.bottom - rc.top;
        if phys_w <= 0 || phys_h <= 0 {
            return None;
        }

        if force_full {
            SetWindowRgn(hwnd, core::ptr::null_mut(), 1);
            return Some((phys_w, phys_h));
        }

        let scale_x = phys_w as f32 / 1013.0;
        let scale_y = phys_h as f32 / 636.0;

        if !is_official {
            let rgn = CreateRoundRectRgn(
                0,
                0,
                phys_w + 1,
                phys_h + 1,
                (28.0 * scale_x).round() as i32,
                (28.0 * scale_y).round() as i32,
            );
            if rgn.is_null() {
                return None;
            }
            if SetWindowRgn(hwnd, rgn, 1) == 0 {
                DeleteObject(rgn);
                return None;
            }
            return Some((phys_w, phys_h));
        }

        let mut img = image::load_from_memory_with_format(
            crate::assets::bg_bytes(theme_id),
            image::ImageFormat::Png,
        )
        .ok()?
        .to_rgba8();
        let (iw, ih) = (img.width(), img.height());
        if iw == 0 || ih == 0 {
            return None;
        }

        // Stamp frame-0 opaque pixels from the 5 sprite buttons into the skin alpha mask.
        // Button rects are defined in 1013x636 logical canvas space, so scale into (iw, ih)
        // for 956x600 skins (e.g. official-chibi, official-whipmaster).
        let btn_sx = iw as f32 / 1013.0;
        let btn_sy = ih as f32 / 636.0;
        for (bytes, dx, dy, dw, dh) in crate::assets::button_sprite_bytes(sprite_set) {
            if let Ok(sprite) = image::load_from_memory_with_format(bytes, image::ImageFormat::Png) {
                let srgba = sprite.to_rgba8();
                let (sw, sh) = (srgba.width(), srgba.height());
                let frame_w = sw / 4;
                let dst_x0 = (dx as f32 * btn_sx).floor() as u32;
                let dst_y0 = (dy as f32 * btn_sy).floor() as u32;
                let dst_w = (dw as f32 * btn_sx).ceil() as u32;
                let dst_h = (dh as f32 * btn_sy).ceil() as u32;
                if frame_w == 0 || sh == 0 || dst_w == 0 || dst_h == 0 {
                    continue;
                }
                for ly in 0..dst_h {
                    let dst_y = dst_y0 + ly;
                    if dst_y >= ih {
                        break;
                    }
                    let src_y = (ly * sh / dst_h).min(sh - 1);
                    for lx in 0..dst_w {
                        let dst_x = dst_x0 + lx;
                        if dst_x >= iw {
                            break;
                        }
                        let src_x = (lx * frame_w / dst_w).min(frame_w - 1);
                        if srgba.get_pixel(src_x, src_y).0[3] >= 128 {
                            img.get_pixel_mut(dst_x, dst_y).0[3] = 255;
                        }
                    }
                }
            }
        }

        let mut rects: Vec<WinRect> = Vec::with_capacity(ih as usize);
        let sx = phys_w as f32 / iw as f32;
        let sy = phys_h as f32 / ih as f32;
        let mut bound = WinRect {
            left: phys_w,
            top: phys_h,
            right: 0,
            bottom: 0,
        };

        for y in 0..ih {
            let py0 = (y as f32 * sy).floor() as i32;
            let py1 = ((y + 1) as f32 * sy).ceil() as i32;
            if py1 <= py0 {
                continue;
            }
            let mut x = 0u32;
            while x < iw {
                if img.get_pixel(x, y).0[3] < 128 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < iw && img.get_pixel(x, y).0[3] >= 128 {
                    x += 1;
                }
                let px0 = (start as f32 * sx).floor() as i32;
                let px1 = (x as f32 * sx).ceil() as i32;
                if px1 <= px0 {
                    continue;
                }
                if px0 < bound.left {
                    bound.left = px0;
                }
                if py0 < bound.top {
                    bound.top = py0;
                }
                if px1 > bound.right {
                    bound.right = px1;
                }
                if py1 > bound.bottom {
                    bound.bottom = py1;
                }
                rects.push(WinRect {
                    left: px0,
                    top: py0,
                    right: px1,
                    bottom: py1,
                });
            }
        }

        if rects.is_empty() {
            return None;
        }

        let hdr_size = core::mem::size_of::<RgnDataHeader>();
        let rects_size = rects.len() * core::mem::size_of::<WinRect>();
        let mut buf = vec![0u8; hdr_size + rects_size];
        let hdr = RgnDataHeader {
            dw_size: hdr_size as u32,
            i_type: RDH_RECTANGLES,
            n_count: rects.len() as u32,
            n_rgn_size: rects_size as u32,
            rc_bound: bound,
        };
        core::ptr::copy_nonoverlapping(&hdr as *const RgnDataHeader as *const u8, buf.as_mut_ptr(), hdr_size);
        core::ptr::copy_nonoverlapping(
            rects.as_ptr() as *const u8,
            buf.as_mut_ptr().add(hdr_size),
            rects_size,
        );

        let rgn = ExtCreateRegion(core::ptr::null(), buf.len() as u32, buf.as_ptr());
        if rgn.is_null() {
            return None;
        }

        // Union Quick Account Bar (84..671, 606..632) so it is never clipped by the skin mask.
        let acct_rgn = CreateRectRgn(
            (84.0 * scale_x).floor() as i32,
            (606.0 * scale_y).floor() as i32,
            (671.0 * scale_x).ceil() as i32,
            (632.0 * scale_y).ceil() as i32,
        );
        if !acct_rgn.is_null() {
            CombineRgn(rgn, rgn, acct_rgn, RGN_OR);
            DeleteObject(acct_rgn);
        }

        // Union centered Options modal (136..877, 75..561) when open.
        if modal_open {
            let modal_rgn = CreateRectRgn(
                (136.0 * scale_x).floor() as i32,
                (75.0 * scale_y).floor() as i32,
                (877.0 * scale_x).ceil() as i32,
                (561.0 * scale_y).ceil() as i32,
            );
            if !modal_rgn.is_null() {
                CombineRgn(rgn, rgn, modal_rgn, RGN_OR);
                DeleteObject(modal_rgn);
            }
        }

        if SetWindowRgn(hwnd, rgn, 1) == 0 {
            DeleteObject(rgn);
            return None;
        }
        Some((phys_w, phys_h))
    }
}

#[cfg(not(windows))]
pub fn apply_wgpu_window_region(
    _theme_id: &str,
    _sprite_set: akos_core::theme::SpriteSet,
    _is_official: bool,
    _modal_open: bool,
    _force_full: bool,
) -> Option<(i32, i32)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "akos_renderer_test_{}_{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn parse_variants() {
        assert_eq!(RendererChoice::parse("glow"), Some(RendererChoice::Glow));
        assert_eq!(RendererChoice::parse("OpenGL"), Some(RendererChoice::Glow));
        assert_eq!(RendererChoice::parse("wgpu"), Some(RendererChoice::Wgpu));
        assert_eq!(RendererChoice::parse("DX12"), Some(RendererChoice::Wgpu));
        assert_eq!(RendererChoice::parse("vulkan"), Some(RendererChoice::Wgpu));
        assert_eq!(RendererChoice::parse("bogus"), None);
    }

    #[test]
    fn load_save_roundtrip_and_default() {
        let d = temp_dir("roundtrip");
        assert_eq!(load(&d), RendererChoice::Glow);
        save(&d, RendererChoice::Wgpu).unwrap();
        assert_eq!(load(&d), RendererChoice::Wgpu);
        save(&d, RendererChoice::Glow).unwrap();
        assert_eq!(load(&d), RendererChoice::Glow);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cli_arg_parsing() {
        let a = parse_cli_args(["--renderer", "wgpu"]);
        assert_eq!(a.renderer_override, Some(RendererChoice::Wgpu));
        assert!(!a.fallback_attempted);

        let b = parse_cli_args(["--renderer=glow", "--fallback-attempted"]);
        assert_eq!(b.renderer_override, Some(RendererChoice::Glow));
        assert!(b.fallback_attempted);
    }

    #[test]
    fn crash_marker_triggers_fallback_without_overwriting_saved() {
        let d = temp_dir("crash_fallback");
        save(&d, RendererChoice::Glow).unwrap();
        write_starting_marker(&d, RendererChoice::Glow);

        let plan = resolve_startup(&d, &CliArgs::default());
        assert_eq!(plan.active, RendererChoice::Wgpu);
        assert_eq!(plan.saved, RendererChoice::Glow);
        assert!(plan.fallback_attempted);
        assert!(plan.fallback_notice.is_some());
        assert_eq!(read_pending_crash_marker(&d), None);
        assert_eq!(load(&d), RendererChoice::Glow);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cli_override_takes_precedence() {
        let d = temp_dir("cli_precedence");
        save(&d, RendererChoice::Glow).unwrap();
        let cli = parse_cli_args(["--renderer", "wgpu"]);
        let plan = resolve_startup(&d, &cli);
        assert_eq!(plan.active, RendererChoice::Wgpu);
        assert_eq!(plan.saved, RendererChoice::Glow);
        assert!(plan.cli_override);
        assert!(!plan.fallback_attempted);
        let _ = std::fs::remove_dir_all(&d);
    }
}

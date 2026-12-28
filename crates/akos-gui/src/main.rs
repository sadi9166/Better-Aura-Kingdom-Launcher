#![windows_subsystem = "windows"]

mod assets;
mod celestial;
mod news_view;
mod official;
mod options_modal;
mod prefs;
mod renderer;

use akos_core::accounts::ProfileInfo;
use akos_core::news::NewsCategory;
use akos_core::self_update::{ReleaseInfo, UpdateCheckResult, UpdateMode, UpdatePrefs};
use akos_core::theme::{self, SpriteSet};
use akos_core::{
    accounts, compact, default_state_dir, ini, net, proc as game_proc, self_update, server,
    tweaks, update, validate_game_dir, verify, Event,
};
use assets::AssetCache;
use celestial::{CelestialFrameState, CelestialVariant};
use eframe::egui::{self, Color32, CornerRadius, Rgba, Stroke, ViewportBuilder, ViewportCommand};
use news_view::NewsState;
use options_modal::{OptTab, OptionsModalState, RendererUiInfo, UpdaterUiState};
use official::{OfficialFrameState, CANVAS_H, CANVAS_W};
use prefs::LauncherPrefs;
use renderer::StartupPlan;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

fn resolve_game_dir_with_source() -> Option<(PathBuf, &'static str)> {
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
    {
        if validate_game_dir(&exe_dir).is_ok() {
            return Some((exe_dir, "exe"));
        }
    }
    if let Some(env_dir) = std::env::var_os("AKOS_GAME_DIR").map(PathBuf::from) {
        if validate_game_dir(&env_dir).is_ok() {
            return Some((env_dir, "env"));
        }
    }
    let saved_file = default_state_dir().join("game_dir.txt");
    if let Ok(text) = std::fs::read_to_string(saved_file) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if validate_game_dir(&p).is_ok() {
                return Some((p, "saved"));
            }
        }
    }
    None
}

#[cfg(windows)]
fn create_account_shortcut(game_dir: &Path, name: &str, auto_close: bool) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .ok_or_else(|| "Cannot determine launcher directory.".to_string())?;
    let cli_path = if exe_dir.join("bakl.exe").is_file() {
        exe_dir.join("bakl.exe")
    } else {
        exe_dir.join("akos.exe")
    };
    if !cli_path.is_file() {
        return Err(
            "akos.exe (or bakl.exe) must be in the same folder as the launcher to create Desktop shortcuts."
                .into(),
        );
    }
    let icon_path = format!("{},0", game_dir.join("game.bin").display());
    let args = if auto_close {
        format!("launch --profile \"{name}\" --pause-on-error")
    } else {
        format!("launch --profile \"{name}\" --keep-open --pause-on-error")
    };
    let script = r#"
$ErrorActionPreference = 'Stop'
$desk = [Environment]::GetFolderPath('Desktop')
$lnkPath = Join-Path $desk ("Aura Kingdom (" + $env:AKOS_LNK_NAME + ").lnk")
$ws = New-Object -ComObject WScript.Shell
$sc = $ws.CreateShortcut($lnkPath)
$sc.TargetPath = $env:AKOS_LNK_TARGET
$sc.Arguments = $env:AKOS_LNK_ARGS
$sc.WorkingDirectory = $env:AKOS_LNK_WORKDIR
$sc.IconLocation = $env:AKOS_LNK_ICON
$sc.Description = "Launch Aura Kingdom (" + $env:AKOS_LNK_NAME + ")"
$sc.Save()
Write-Output $lnkPath
"#;
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .env("AKOS_LNK_NAME", name)
        .env("AKOS_LNK_TARGET", &cli_path)
        .env("AKOS_LNK_ARGS", &args)
        .env("AKOS_LNK_WORKDIR", &exe_dir)
        .env("AKOS_LNK_ICON", &icon_path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to create shortcut: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Failed to create shortcut: {}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(not(windows))]
fn create_account_shortcut(_game_dir: &Path, _name: &str, _auto_close: bool) -> Result<String, String> {
    Err("Desktop shortcuts are only supported on Windows.".into())
}

fn banner_url(game_dir: &Path, key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(&std::fs::read(game_dir.join("Banner.ini")).ok()?)
        .replace('\0', "");
    let line = text
        .lines()
        .find(|l| l.trim_start().to_lowercase().starts_with(&key.to_lowercase()))?;
    let url = line[line.find("http")?..]
        .split_whitespace()
        .next()?
        .to_string();
    Some(url)
}

fn open_url(url: &str) {
    let _ = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
}

#[cfg(windows)]
fn native_pick_folder(initial: Option<&str>) -> Option<String> {
    use windows::core::{w, HSTRING, PWSTR};
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
        FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    unsafe {
        let init_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let should_uninit = init_hr.is_ok();
        let res = (|| -> Option<String> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
            let opts = dialog.GetOptions().ok()?;
            dialog
                .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
                .ok()?;
            dialog
                .SetTitle(w!("Select Aura Kingdom Official Client Folder"))
                .ok()?;
            if let Some(init) = initial {
                let p = init.trim();
                if !p.is_empty() && Path::new(p).is_dir() {
                    let h = HSTRING::from(p);
                    if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&h, None) {
                        let _ = dialog.SetFolder(&folder);
                    }
                }
            }
            if let Err(e) = dialog.Show(None) {
                if e.code() == ERROR_CANCELLED.to_hresult() {
                    return None;
                }
                return None;
            }
            let item = dialog.GetResult().ok()?;
            let pwstr: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let picked = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
            picked
        })();
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

#[cfg(windows)]
fn trim_working_set() {
    extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn SetProcessWorkingSetSize(
            process: *mut core::ffi::c_void,
            minimum_working_set_size: usize,
            maximum_working_set_size: usize,
        ) -> i32;
    }
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(windows)]
fn show_error_box(title: &str, msg: &str) {
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            u_type: u32,
        ) -> i32;
    }
    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONERROR: u32 = 0x0000_0010;
    let wide_msg: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
    let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = MessageBoxW(
            core::ptr::null_mut(),
            wide_msg.as_ptr(),
            wide_title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_error_box(title: &str, msg: &str) {
    eprintln!("{title}: {msg}");
}

fn relaunch_self(args: &[&str]) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    Command::new(exe)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(not(windows))]
fn trim_working_set() {}

#[cfg(not(windows))]
fn native_pick_folder(_initial: Option<&str>) -> Option<String> {
    None
}

enum WorkerMsg {
    Stage(String),
    AlertStage(String),
    Progress { done: usize, total: usize },
    File(String),
    Done {
        status: String,
        stale: bool,
        show_update_btn: bool,
        auto_trigger_update: bool,
        alert: bool,
    },
    Error(String),
}

enum UpdaterMsg {
    Checked { manual: bool, res: Result<UpdateCheckResult, String> },
    Downloaded(Result<String, String>),
}

enum ServerCheckMsg {
    Done(server::ServerStatus),
}

enum ClientFixMsg {
    CheckDone {
        manual: bool,
        res: Result<tweaks::ClientFixCheckResult, String>,
    },
    InstallDone(Result<String, String>),
}

struct AkosGuiApp {
    assets: AssetCache,
    active_theme: String,
    game_dir: Option<PathBuf>,
    game_dir_source: &'static str,
    detected_client: Option<server::ClientKind>,
    dir_input: String,
    dir_err: String,
    options: OptionsModalState,
    updater: UpdaterUiState,
    upd_tx: Sender<UpdaterMsg>,
    upd_rx: Receiver<UpdaterMsg>,
    srv_tx: Sender<ServerCheckMsg>,
    srv_rx: Receiver<ServerCheckMsg>,
    cfix_tx: Sender<ClientFixMsg>,
    cfix_rx: Receiver<ClientFixMsg>,
    checking_server: bool,

    status: String,
    status_alert: bool,
    stage: String,
    cur_file: String,
    phase_base: f32,
    phase_span: f32,
    b1: f32,
    b2: f32,
    busy: bool,
    stale: bool,
    show_update_btn: bool,
    update_armed: bool,

    current_locate: String,
    profiles: Vec<ProfileInfo>,
    acct_hint: String,
    last_launched_profile: Option<String>,
    same_profile_armed: bool,
    launch_cooldown_until: Option<Instant>,

    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
    news: NewsState,

    renderer_info: RendererUiInfo,
    launcher_prefs: LauncherPrefs,
    compact_summary: String,
    compact_dirty_count: usize,
    compact_reclaimable_mb: f64,
    first_frame_cleared: bool,
    wgpu_region_key: Option<(String, bool, bool)>,
}

impl AkosGuiApp {
    fn new(cc: &eframe::CreationContext<'_>, plan: StartupPlan) -> Self {
        assets::configure_windows_fonts(&cc.egui_ctx);

        let active_theme = theme::load_theme(&default_state_dir()).to_string();

        let (tx, rx) = mpsc::channel();
        let (upd_tx, upd_rx) = mpsc::channel();
        let (srv_tx, srv_rx) = mpsc::channel();
        let (cfix_tx, cfix_rx) = mpsc::channel();
        let resolved = resolve_game_dir_with_source();
        let (game_dir, game_dir_source) = match resolved {
            Some((p, src)) => (Some(p), src),
            None => (None, ""),
        };
        let detected_client = game_dir.as_deref().and_then(server::detect_client);
        if detected_client == Some(server::ClientKind::Akos) {
            if let Some(ref dir) = game_dir {
                let _ = ini::ensure_default_client_ini(dir);
            }
        }
        let mut updater = UpdaterUiState::default();
        updater.prefs = self_update::load_prefs(&default_state_dir());
        let mut options = OptionsModalState::default();
        options.dir_draft = game_dir
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();

        let mut app = Self {
            assets: AssetCache::default(),
            active_theme,
            game_dir: game_dir.clone(),
            game_dir_source,
            detected_client,
            dir_input: game_dir
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            dir_err: String::new(),
            options,
            updater,
            upd_tx,
            upd_rx,
            srv_tx,
            srv_rx,
            cfix_tx,
            cfix_rx,
            checking_server: false,

            status: "Starting…".to_string(),
            status_alert: false,
            stage: String::new(),
            cur_file: String::new(),
            phase_base: 0.0,
            phase_span: 1.0,
            b1: 0.0,
            b2: 0.0,
            busy: false,
            stale: false,
            show_update_btn: false,
            update_armed: false,

            current_locate: String::new(),
            profiles: Vec::new(),
            acct_hint: String::new(),
            last_launched_profile: None,
            same_profile_armed: false,
            launch_cooldown_until: None,

            tx,
            rx,
            news: NewsState::default(),

            renderer_info: RendererUiInfo {
                active: plan.active,
                saved: plan.saved,
                cli_override: plan.cli_override,
                fallback_notice: plan.fallback_notice,
            },
            launcher_prefs: prefs::load(&default_state_dir()),
            compact_summary: String::new(),
            compact_dirty_count: 0,
            compact_reclaimable_mb: 0.0,
            first_frame_cleared: false,
            wgpu_region_key: None,
        };

        app.news.load_list(NewsCategory::Latest, 1, &cc.egui_ctx);
        if app.updater.prefs.mode != UpdateMode::Manual {
            app.spawn_update_check(false, cc.egui_ctx.clone());
        }

        if game_dir.is_some() {
            app.refresh_accounts();
            app.refresh_tweaks_state();
            app.spawn_check(cc.egui_ctx.clone());
            if app.launcher_prefs.check_client_fix_on_launch
                && app.detected_client == Some(server::ClientKind::Akos)
            {
                if let Some(dir) = app.game_dir.clone() {
                    if tweaks::is_client_fix_installed(&dir) {
                        let tx = app.cfix_tx.clone();
                        let state = default_state_dir();
                        let ctx_clone = cc.egui_ctx.clone();
                        std::thread::spawn(move || {
                            let res = tweaks::check_client_fix_update(&state, &dir);
                            let _ = tx.send(ClientFixMsg::CheckDone { manual: false, res });
                            ctx_clone.request_repaint();
                        });
                    }
                }
            }
        } else {
            app.status = "Select your Official Aura Kingdom Client folder to continue.".to_string();
        }
        app
    }

    fn sprite_set(&self) -> SpriteSet {
        theme::find_theme(&self.active_theme)
            .map(|m| m.sprite_set)
            .unwrap_or(SpriteSet::SetB)
    }

    fn active_profile_name(&self) -> Option<String> {
        self.profiles
            .iter()
            .find(|p| p.is_active)
            .map(|p| p.name.clone())
    }

    fn refresh_accounts(&mut self) {
        let state = default_state_dir();
        self.options.presets = accounts::list_presets(&state).unwrap_or_default();
        let Some(dir) = &self.game_dir else {
            self.profiles.clear();
            self.current_locate.clear();
            return;
        };
        self.current_locate = accounts::read_client_locate(dir).unwrap_or_default();
        self.profiles = accounts::list(&state, dir).unwrap_or_default();
    }

    fn make_cfg(&self) -> Option<update::Config> {
        Some(update::Config {
            game: self.game_dir.clone()?,
            state: default_state_dir(),
            threads: 6,
            check_running: true,
        })
    }

    fn begin_job(&mut self, text: &str, base: f32, span: f32) {
        self.busy = true;
        self.status_alert = false;
        self.stage = text.to_string();
        self.cur_file.clear();
        self.status = text.to_string();
        self.phase_base = base;
        self.phase_span = span;
        self.b1 = base;
        self.b2 = 0.0;
    }

    fn spawn_check(&mut self, ctx: egui::Context) {
        let Some(cfg) = self.make_cfg() else {
            return;
        };
        if self.busy {
            return;
        }
        let auto_update = self.launcher_prefs.auto_update_game;
        self.begin_job("Checking for updates…", 0.0, 1.0);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ev = |e: Event<'_>| {
                match e {
                    Event::Stage(s) => {
                        let _ = tx.send(WorkerMsg::Stage(s.to_string()));
                    }
                    Event::Progress { done, total } => {
                        let _ = tx.send(WorkerMsg::Progress { done, total });
                    }
                    Event::File(p) => {
                        let _ = tx.send(WorkerMsg::File(p.to_string()));
                    }
                    _ => {}
                }
                ctx.request_repaint();
            };

            if update::pending(&cfg) {
                let _ = tx.send(WorkerMsg::Done {
                    status: "Previous update interrupted. Press Update to restore.".to_string(),
                    stale: true,
                    show_update_btn: true,
                    auto_trigger_update: false,
                    alert: true,
                });
                ctx.request_repaint();
                return;
            }
            let src = net::Http::new(net::DEFAULT_HOST);
            match update::plan(&cfg, &src, &update::load_repair(&cfg.state), &ev) {
                Ok(p) => {
                    let count = p.items.len();
                    let stale = count > 0;
                    let extra = if p.launcher_update {
                        " (new Launcher.exe skipped)"
                    } else {
                        ""
                    };
                    let mut auto_trigger_update = false;
                    let mut alert = false;
                    let msg = if stale {
                        if auto_update && !game_proc::running() {
                            auto_trigger_update = true;
                            format!("{count} files need updating — starting update…")
                        } else if auto_update {
                            alert = true;
                            format!("{count} files need updating — close game to update.")
                        } else {
                            format!("{count} files need updating{extra}")
                        }
                    } else {
                        format!("Check for Updates Complete!{extra}")
                    };
                    let _ = tx.send(WorkerMsg::Done {
                        status: msg,
                        stale,
                        show_update_btn: stale && !auto_trigger_update,
                        auto_trigger_update,
                        alert,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_scan(&mut self, ctx: egui::Context) {
        let Some(cfg) = self.make_cfg() else {
            return;
        };
        if self.busy {
            return;
        }
        let compact_first = self.launcher_prefs.compact_before_scan;
        self.begin_job("Verifying game files…", 0.0, 0.85);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ev = |e: Event<'_>| {
                match e {
                    Event::Stage(s) => {
                        let _ = tx.send(WorkerMsg::Stage(s.to_string()));
                    }
                    Event::Progress { done, total } => {
                        let _ = tx.send(WorkerMsg::Progress { done, total });
                    }
                    Event::File(p) => {
                        let _ = tx.send(WorkerMsg::File(p.to_string()));
                    }
                    _ => {}
                }
                ctx.request_repaint();
            };

            if compact_first {
                if game_proc::running() {
                    for secs in [3, 2, 1] {
                        let _ = tx.send(WorkerMsg::AlertStage(format!(
                            "PKG compaction skipped (game running) — read-only scan in {secs}…"
                        )));
                        ctx.request_repaint();
                        std::thread::sleep(Duration::from_millis(800));
                    }
                    let _ = tx.send(WorkerMsg::Stage("Verifying game files…".to_string()));
                    ctx.request_repaint();
                } else if let Ok(cp) = compact::plan_with_threshold(&cfg.game, 1_048_576) {
                    if !cp.dirty_pkgs.is_empty() {
                        let _ = tx.send(WorkerMsg::AlertStage("Rebuilding dirty PKGs…".to_string()));
                        ctx.request_repaint();
                        if let Err(e) = compact::apply_with_threshold(&cfg, 1_048_576, &ev) {
                            let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                            ctx.request_repaint();
                            return;
                        }
                        let _ = tx.send(WorkerMsg::Stage("Verifying game files…".to_string()));
                        ctx.request_repaint();
                    }
                }
            }

            let r = match verify::verify(&cfg.game.join("pkg"), 0, &ev) {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                    ctx.request_repaint();
                    return;
                }
            };
            let paths: Vec<String> = r.failures.iter().map(|f| f.path.clone()).collect();
            if let Err(e) = update::save_repair(&cfg.state, &paths) {
                let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                ctx.request_repaint();
                return;
            }
            let src = net::Http::new(net::DEFAULT_HOST);
            let lr = match update::verify_loose_live(&cfg, &src, &ev) {
                Ok(lr) => lr,
                Err(e) => {
                    let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                    ctx.request_repaint();
                    return;
                }
            };
            let loose_damaged = lr.failures.len();
            if paths.is_empty() && loose_damaged == 0 {
                let _ = verify::clean_stray_pkgs(&cfg.game.join("pkg"));
            }

            let _ = tx.send(WorkerMsg::Stage("Checking for updates…".to_string()));
            ctx.request_repaint();
            if update::pending(&cfg) {
                let _ = tx.send(WorkerMsg::Done {
                    status: "Previous update interrupted. Press Update to restore.".to_string(),
                    stale: true,
                    show_update_btn: true,
                    auto_trigger_update: false,
                    alert: true,
                });
                ctx.request_repaint();
                return;
            }
            let plan_res = update::plan(&cfg, &src, &update::load_repair(&cfg.state), &ev);
            let total_bad = paths.len() + loose_damaged;
            match plan_res {
                Ok(p) => {
                    let count = p.items.len();
                    let stale = count > 0 || total_bad > 0;
                    let extra = if p.launcher_update {
                        " (new Launcher.exe skipped)"
                    } else {
                        ""
                    };
                    let msg = if count > 0 && total_bad > 0 {
                        format!(
                            "{count} files need updating ({} pkg, {loose_damaged} loose){extra}",
                            paths.len()
                        )
                    } else if count > 0 {
                        format!("Full scan passed. {count} files need updating{extra}")
                    } else {
                        format!("Full scan passed. Check for Updates Complete!{extra}")
                    };
                    let _ = tx.send(WorkerMsg::Done {
                        status: msg,
                        stale,
                        show_update_btn: stale,
                        auto_trigger_update: false,
                        alert: total_bad > 0,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                }
            }
            ctx.request_repaint();
        });
    }

    fn spawn_update(&mut self, ctx: egui::Context) {
        let Some(cfg) = self.make_cfg() else {
            return;
        };
        if self.busy {
            return;
        }
        if game_proc::running() {
            self.status = "Close the game and official launcher before updating.".to_string();
            self.status_alert = true;
            self.update_armed = false;
            return;
        }
        self.begin_job("Downloading updates…", 0.0, 0.9);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ev = |e: Event<'_>| {
                match e {
                    Event::Stage(s) => {
                        let _ = tx.send(WorkerMsg::Stage(s.to_string()));
                    }
                    Event::Progress { done, total } => {
                        let _ = tx.send(WorkerMsg::Progress { done, total });
                    }
                    Event::File(p) => {
                        let _ = tx.send(WorkerMsg::File(p.to_string()));
                    }
                    _ => {}
                }
                ctx.request_repaint();
            };

            if let Err(e) = update::recover(&cfg) {
                let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                ctx.request_repaint();
                return;
            }
            let src = net::Http::new(net::DEFAULT_HOST);
            let plan = match update::plan(&cfg, &src, &update::load_repair(&cfg.state), &ev) {
                Ok(p) => p,
                Err(e) => {
                    let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                    ctx.request_repaint();
                    return;
                }
            };
            let out = match update::apply(&cfg, &src, &plan, &ev) {
                Ok(o) => o,
                Err(e) => {
                    let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                    ctx.request_repaint();
                    return;
                }
            };
            if out.failed.is_empty() {
                let _ = update::save_repair(&cfg.state, &[]);
                let _ = tx.send(WorkerMsg::Done {
                    status: "Check for Updates Complete!".to_string(),
                    stale: false,
                    show_update_btn: false,
                    auto_trigger_update: false,
                    alert: false,
                });
            } else {
                let _ = tx.send(WorkerMsg::Done {
                    status: format!(
                        "{} file(s) failed to download; try again later.",
                        out.failed.len()
                    ),
                    stale: true,
                    show_update_btn: true,
                    auto_trigger_update: false,
                    alert: true,
                });
            }
            ctx.request_repaint();
        });
    }

    fn run_compact_check(&mut self) {
        let Some(dir) = &self.game_dir else {
            self.compact_summary = "Select a game folder first.".to_string();
            return;
        };
        match compact::plan_with_threshold(dir, 1_048_576) {
            Ok(p) => {
                self.compact_dirty_count = p.dirty_pkgs.len();
                self.compact_reclaimable_mb = p.reclaimable_bytes as f64 / 1_048_576.0;
                self.compact_summary = if self.compact_dirty_count == 0 {
                    "No dirty PKGs (>= 1 MB waste) found.".to_string()
                } else {
                    format!(
                        "{} dirty pkg(s), {:.1} MB reclaimable.",
                        self.compact_dirty_count, self.compact_reclaimable_mb
                    )
                };
            }
            Err(e) => {
                self.compact_dirty_count = 0;
                self.compact_reclaimable_mb = 0.0;
                self.compact_summary = format!("Check failed: {e:#}");
            }
        }
    }

    fn spawn_compact_apply(&mut self, ctx: egui::Context) {
        let Some(cfg) = self.make_cfg() else {
            return;
        };
        if self.busy {
            return;
        }
        if game_proc::running() {
            self.compact_summary =
                "Close the game and official launcher before compacting PKGs.".to_string();
            return;
        }
        self.begin_job("Rebuilding dirty PKGs…", 0.0, 1.0);
        self.status_alert = true;
        self.compact_summary = "Compacting PKGs…".to_string();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ev = |e: Event<'_>| {
                match e {
                    Event::Stage(s) => {
                        let _ = tx.send(WorkerMsg::Stage(s.to_string()));
                    }
                    Event::Progress { done, total } => {
                        let _ = tx.send(WorkerMsg::Progress { done, total });
                    }
                    Event::File(p) => {
                        let _ = tx.send(WorkerMsg::File(p.to_string()));
                    }
                    _ => {}
                }
                ctx.request_repaint();
            };
            match compact::apply_with_threshold(&cfg, 1_048_576, &ev) {
                Ok(out) => {
                    let mb = out.reclaimed_bytes as f64 / 1_048_576.0;
                    let _ = tx.send(WorkerMsg::Done {
                        status: format!(
                            "Compacted {} pkg(s), reclaimed {mb:.1} MB.",
                            out.compacted_pkgs
                        ),
                        stale: false,
                        show_update_btn: false,
                        auto_trigger_update: false,
                        alert: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(WorkerMsg::Error(format!("{e:#}")));
                }
            }
            ctx.request_repaint();
        });
    }

    fn start_game(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.game_dir.clone() else {
            return;
        };
        if self.checking_server {
            return;
        }
        let active = self.active_profile_name();
        if let Some(name) = &active {
            if self.last_launched_profile.as_deref() == Some(name.as_str())
                && !self.same_profile_armed
            {
                self.same_profile_armed = true;
                self.status = format!(
                    "Profile \"{name}\" was just launched — switch account or click Start again to launch another client."
                );
                return;
            }
        }
        self.checking_server = true;
        self.status = "Checking game server…".to_string();
        self.status_alert = false;
        let tx = self.srv_tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let status = server::check_game_server(&dir, Duration::from_millis(2500));
            let _ = tx.send(ServerCheckMsg::Done(status));
            ctx_clone.request_repaint();
        });
    }

    fn launch_game_now(&mut self) {
        let Some(dir) = &self.game_dir else {
            return;
        };
        if self.launcher_prefs.read_only_logs {
            let _ = tweaks::set_logs_readonly(dir, true);
        }
        let active = self.active_profile_name();
        self.same_profile_armed = false;
        self.launch_cooldown_until = Some(Instant::now() + Duration::from_secs(3));
        self.acct_hint = "Launching… (switching paused 3s)".to_string();
        match Command::new(dir.join("game.bin"))
            .arg("EasyFun")
            .current_dir(dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(_) => {
                self.last_launched_profile = active.clone();
                self.status_alert = false;
                self.status = match active {
                    Some(n) => format!("Starting the game ({n})…"),
                    None => "Starting the game…".to_string(),
                };
            }
            Err(e) => {
                self.status_alert = true;
                self.status = format!("Could not start the game: {e}");
            }
        }
    }

    fn poll_server_check(&mut self) {
        while let Ok(ServerCheckMsg::Done(status)) = self.srv_rx.try_recv() {
            self.checking_server = false;
            match status {
                server::ServerStatus::Online { .. } | server::ServerStatus::NoGateways => {
                    self.launch_game_now();
                }
                server::ServerStatus::Offline { total, .. } => {
                    self.status_alert = true;
                    self.status = format!(
                        "Server is down for maintenance or unreachable ({total} gateways failed)."
                    );
                }
            }
        }
    }

    fn refresh_tweaks_state(&mut self) {
        if let Some(dir) = &self.game_dir {
            self.options.logs_readonly_actual = tweaks::logs_readonly_active(dir);
            self.options.has_tweaks_backup = ini::has_tweaks_backup(dir);
            self.options.client_fix_installed = tweaks::is_client_fix_installed(dir);
            self.options.client_fix_installed_version = if self.options.client_fix_installed {
                tweaks::load_client_fix_state(&default_state_dir()).version
            } else {
                None
            };
            self.options.ak_fix_cfg = tweaks::load_ak_fix_ini(dir);
        } else {
            self.options.logs_readonly_actual = false;
            self.options.has_tweaks_backup = false;
            self.options.client_fix_installed = false;
            self.options.client_fix_installed_version = None;
            self.options.client_fix_update_available = None;
            self.options.ak_fix_cfg = tweaks::AkFixConfig::default();
        }
    }

    fn poll_client_fix(&mut self) {
        while let Ok(msg) = self.cfix_rx.try_recv() {
            self.options.client_fix_busy = false;
            match msg {
                ClientFixMsg::CheckDone { manual, res } => match res {
                    Ok(chk) => {
                        self.options.client_fix_installed_version = chk.installed_version.clone();
                        if chk.up_to_date {
                            self.options.client_fix_update_available = None;
                            if manual {
                                self.options.client_fix_is_err = false;
                                self.options.client_fix_status = format!(
                                    "Client Fix {} is up to date.",
                                    chk.latest_tag
                                );
                            }
                        } else {
                            self.options.client_fix_update_available = Some(chk.latest_tag.clone());
                            self.options.client_fix_is_err = false;
                            self.options.client_fix_status = format!(
                                "Client Fix update available: {}.",
                                chk.latest_tag
                            );
                        }
                    }
                    Err(e) => {
                        if manual {
                            self.options.client_fix_is_err = true;
                            self.options.client_fix_status = e;
                        }
                    }
                },
                ClientFixMsg::InstallDone(res) => match res {
                    Ok(tag) => {
                        self.options.client_fix_is_err = false;
                        self.options.client_fix_update_available = None;
                        self.options.client_fix_status =
                            format!("Installed Client Fix {tag} (SHA-256 verified).");
                        self.refresh_tweaks_state();
                    }
                    Err(e) => {
                        self.options.client_fix_is_err = true;
                        self.options.client_fix_status = e;
                    }
                },
            }
        }
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::Stage(s) => {
                    self.stage = s.clone();
                    self.cur_file.clear();
                    self.status = s;
                    self.status_alert = false;
                    self.b2 = 0.0;
                }
                WorkerMsg::AlertStage(s) => {
                    self.stage = s.clone();
                    self.cur_file.clear();
                    self.status = s;
                    self.status_alert = true;
                    self.b2 = 0.0;
                }
                WorkerMsg::Progress { done, total } => {
                    let f = if total > 0 {
                        (done as f32 / total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    self.b2 = f;
                    self.b1 = (self.phase_base + self.phase_span * f).clamp(0.0, 1.0);
                    let pct = (f * 100.0).round() as i32;
                    self.status = if self.cur_file.is_empty() {
                        format!("{} ({pct}%)", self.stage)
                    } else {
                        format!("{} {} ({pct}%)", self.stage, self.cur_file)
                    };
                }
                WorkerMsg::File(p) => self.cur_file = p,
                WorkerMsg::Done {
                    status,
                    stale,
                    show_update_btn,
                    auto_trigger_update,
                    alert,
                } => {
                    self.busy = false;
                    self.stale = stale;
                    self.show_update_btn = show_update_btn;
                    self.status = status.clone();
                    self.status_alert = alert;
                    if status.starts_with("Compacted ") {
                        self.compact_dirty_count = 0;
                        self.compact_reclaimable_mb = 0.0;
                        self.compact_summary = status;
                    }
                    let fill = if stale { 0.0 } else { 1.0 };
                    self.b1 = fill;
                    self.b2 = fill;
                    trim_working_set();
                    if auto_trigger_update {
                        self.spawn_update(ctx.clone());
                    }
                }
                WorkerMsg::Error(e) => {
                    self.busy = false;
                    self.stale = true;
                    self.status_alert = true;
                    if e.contains("interrupted") {
                        self.show_update_btn = true;
                    }
                    self.status = e;
                    self.b1 = 0.0;
                    self.b2 = 0.0;
                    trim_working_set();
                }
            }
        }

        if let Some(until) = self.launch_cooldown_until {
            if Instant::now() >= until {
                self.launch_cooldown_until = None;
                self.acct_hint.clear();
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
    }

    fn open_options(&mut self, tab: OptTab) {
        self.options.tab = tab;
        self.options.msg.clear();
        self.options.msg_is_err = false;
        self.options.acct_err.clear();
        self.options.dir_err.clear();
        self.options.draft.clear();
        self.options.rename_target = None;
        if let Some(dir) = &self.game_dir {
            if self.detected_client == Some(server::ClientKind::Akos) {
                let _ = ini::ensure_default_client_ini(dir);
            }
            self.options.dir_draft = dir.to_string_lossy().into_owned();
            if let Ok(cfg) = ini::read(&dir.join("client.ini")) {
                self.options.cfg = cfg;
            }
        }
        self.refresh_accounts();
        self.refresh_tweaks_state();
        self.options.open = true;
    }

    fn spawn_update_check(&mut self, manual: bool, ctx: egui::Context) {
        if self.updater.checking || self.updater.downloading {
            return;
        }
        self.updater.checking = true;
        self.updater.is_err = false;
        if manual {
            self.updater.status_text = "Checking GitHub Releases…".to_string();
        }
        let tx = self.upd_tx.clone();
        std::thread::spawn(move || {
            let res = self_update::check_latest(env!("CARGO_PKG_VERSION"), &default_state_dir())
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(UpdaterMsg::Checked { manual, res });
            ctx.request_repaint();
        });
    }

    fn spawn_update_download(&mut self, release: ReleaseInfo, ctx: egui::Context) {
        if self.updater.downloading {
            return;
        }
        self.updater.downloading = true;
        self.updater.is_err = false;
        self.updater.status_text = format!("Downloading & verifying v{}…", release.version);
        let tx = self.upd_tx.clone();
        std::thread::spawn(move || {
            let res = self_update::download_and_verify(&release, &default_state_dir())
                .map(|s| s.version)
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(UpdaterMsg::Downloaded(res));
            ctx.request_repaint();
        });
    }

    fn poll_updater(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.upd_rx.try_recv() {
            match msg {
                UpdaterMsg::Checked { manual, res } => {
                    self.updater.checking = false;
                    match res {
                        Ok(r) => {
                            self.updater.staged_version = r.staged_version.clone();
                            let auto_dl = if r.update_available {
                                if let Some(latest) = &r.latest {
                                    if r.staged_version.as_deref() == Some(latest.version.as_str()) {
                                        self.updater.status_text = format!(
                                            "Update v{} is downloaded and ready to install.",
                                            latest.version
                                        );
                                        None
                                    } else if r.skipped && !manual {
                                        self.updater.status_text = format!(
                                            "Update v{} is available (skipped).",
                                            latest.version
                                        );
                                        None
                                    } else {
                                        self.updater.status_text = format!(
                                            "New stable release available: v{}.",
                                            latest.version
                                        );
                                        if !manual
                                            && !r.skipped
                                            && self.updater.prefs.mode == UpdateMode::AutoDownload
                                            && latest.launcher_url.is_some()
                                            && latest.checksums_url.is_some()
                                        {
                                            Some(latest.clone())
                                        } else {
                                            None
                                        }
                                    }
                                } else {
                                    None
                                }
                            } else {
                                self.updater.status_text =
                                    "You are on the latest stable release.".to_string();
                                None
                            };
                            self.updater.is_err = false;
                            self.updater.check = Some(r);
                            if let Some(rel) = auto_dl {
                                self.spawn_update_download(rel, ctx.clone());
                            }
                        }
                        Err(e) => {
                            if manual {
                                self.updater.status_text = e;
                                self.updater.is_err = true;
                            } else {
                                self.updater.status_text =
                                    "Could not check for updates in background.".to_string();
                            }
                        }
                    }
                }
                UpdaterMsg::Downloaded(res) => {
                    self.updater.downloading = false;
                    match res {
                        Ok(ver) => {
                            self.updater.staged_version = Some(ver.clone());
                            self.updater.status_text = format!(
                                "Update v{ver} verified (SHA-256) and ready to install. Click Restart to Update."
                            );
                            self.updater.is_err = false;
                        }
                        Err(e) => {
                            self.updater.status_text = e;
                            self.updater.is_err = true;
                        }
                    }
                }
            }
        }
    }

    fn draw_dir_modal(&mut self, ctx: &egui::Context) {
        if self.game_dir.is_some() {
            return;
        }
        egui::Window::new("Select Official Client Folder")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(520.0, 175.0))
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(Color32::WHITE)
                    .stroke(Stroke::new(2.0_f32, Color32::from_rgb(0xc8, 0xa5, 0x67)))
                    .corner_radius(CornerRadius::same(6)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(
                        "Select an existing Aura Kingdom Global (AKOS) client folder (install the base client from the official site first).",
                    )
                    .color(Color32::from_rgb(0x33, 0x41, 0x55)),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.dir_input)
                            .desired_width(390.0)
                            .hint_text(r"C:\Games\X-Legend\AKOnlineEN\AKOnlineEN"),
                    );
                    if ui.button("Browse…").clicked() {
                        if let Some(picked) = native_pick_folder(Some(&self.dir_input)) {
                            self.dir_input = picked;
                            self.dir_err.clear();
                        }
                    }
                });
                if !self.dir_err.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(&self.dir_err)
                            .size(11.5)
                            .color(Color32::from_rgb(0xa3, 0x33, 0x33)),
                    );
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Save & Continue").clicked() {
                        let trimmed = self.dir_input.trim();
                        let path = PathBuf::from(trimmed);
                        match validate_game_dir(&path) {
                            Ok(()) => {
                                let state = default_state_dir();
                                let _ = std::fs::create_dir_all(&state);
                                if let Err(e) =
                                    std::fs::write(state.join("game_dir.txt"), trimmed)
                                {
                                    self.dir_err = format!("Cannot save game_dir.txt: {e}");
                                } else {
                                    self.detected_client = server::detect_client(&path);
                                    if self.detected_client == Some(server::ClientKind::Akos) {
                                        let _ = ini::ensure_default_client_ini(&path);
                                    }
                                    self.game_dir = Some(path);
                                    self.dir_err.clear();
                                    self.refresh_accounts();
                                    self.refresh_tweaks_state();
                                    self.spawn_check(ctx.clone());
                                }
                            }
                            Err(e) => self.dir_err = e,
                        }
                    }
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                });
            });
    }
}

impl eframe::App for AkosGuiApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.first_frame_cleared {
            self.first_frame_cleared = true;
            renderer::clear_starting_marker(&default_state_dir());
        }
        self.poll_worker(ctx);
        self.poll_updater(ctx);
        self.poll_server_check();
        self.poll_client_fix();
        self.news.poll();

        let is_official = theme::find_theme(&self.active_theme)
            .map(|m| m.is_official)
            .unwrap_or(false);
        if self.renderer_info.active == renderer::RendererChoice::Wgpu {
            let key = (
                self.active_theme.clone(),
                self.options.open,
                self.game_dir.is_none(),
            );
            if self.wgpu_region_key.as_ref() != Some(&key)
                && renderer::apply_wgpu_window_region(
                    &self.active_theme,
                    self.sprite_set(),
                    is_official,
                    self.options.open,
                    self.game_dir.is_none(),
                )
                .is_some()
            {
                self.wgpu_region_key = Some(key);
            }
        }
        let cel_variant = CelestialVariant::from_theme_id(&self.active_theme);
        if is_official || cel_variant.is_light() {
            let mut visuals = egui::Visuals::light();
            visuals.window_fill = Color32::WHITE;
            visuals.window_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x0f, 0x17, 0x2a, 0x21));
            visuals.popup_shadow = egui::epaint::Shadow::NONE;
            visuals.selection.bg_fill = Color32::from_rgb(0xe2, 0xe8, 0xf0);
            visuals.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x0f, 0x17, 0x2a));
            ctx.set_visuals(visuals);
        } else {
            let mut visuals = egui::Visuals::dark();
            match cel_variant {
                CelestialVariant::Oled => {
                    visuals.window_fill = Color32::BLACK;
                    visuals.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x22, 0x22, 0x26));
                    visuals.selection.bg_fill = Color32::from_rgb(0x3f, 0x3f, 0x46);
                }
                _ => {
                    visuals.window_fill = Color32::from_rgb(0x0c, 0x13, 0x22);
                    visuals.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x25, 0x33, 0x4d));
                    visuals.selection.bg_fill = Color32::from_rgb(0x2a, 0x36, 0x4f);
                }
            }
            visuals.popup_shadow = egui::epaint::Shadow::NONE;
            visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
            ctx.set_visuals(visuals);
        }

        let upd_pill = self.updater.pill();
        let frame = egui::Frame::NONE.fill(Color32::TRANSPARENT);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            let (actions, open_news_url) = if is_official {
                let state = OfficialFrameState {
                    theme_id: &self.active_theme,
                    sprite_set: self.sprite_set(),
                    status: &self.status,
                    status_alert: self.status_alert,
                    b1: self.b1,
                    b2: self.b2,
                    busy: self.busy,
                    stale: self.stale,
                    needs_dir: self.game_dir.is_none(),
                    launch_cooldown: self.launch_cooldown_until.is_some(),
                    update_armed: self.update_armed,
                    current_locate: &self.current_locate,
                    profiles: &self.profiles,
                    acct_hint: &self.acct_hint,
                    show_update_btn: self.show_update_btn,
                    upd_pill: upd_pill.as_ref(),
                };
                official::render_official(ui, &mut self.assets, &state, &mut self.news)
            } else {
                let state = CelestialFrameState {
                    variant: cel_variant,
                    status: &self.status,
                    status_alert: self.status_alert,
                    b1: self.b1,
                    b2: self.b2,
                    busy: self.busy,
                    stale: self.stale,
                    needs_dir: self.game_dir.is_none(),
                    launch_cooldown: self.launch_cooldown_until.is_some(),
                    update_armed: self.update_armed,
                    current_locate: &self.current_locate,
                    profiles: &self.profiles,
                    acct_hint: &self.acct_hint,
                    show_update_btn: self.show_update_btn,
                    upd_pill: upd_pill.as_ref(),
                };
                celestial::render_celestial(ui, &mut self.assets, &state, &mut self.news)
            };

            if let Some(url) = open_news_url {
                if url.starts_with("https://") || url.starts_with("http://") {
                    open_url(&url);
                }
            }

            if actions.minimize {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            if actions.close {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            if actions.scan {
                self.update_armed = false;
                self.spawn_scan(ctx.clone());
            }
            if actions.update {
                if !self.update_armed {
                    self.update_armed = true;
                    self.status = "Close the game and official launcher, then confirm.".to_string();
                } else {
                    self.update_armed = false;
                    self.spawn_update(ctx.clone());
                }
            }
            if actions.options {
                self.open_options(OptTab::Video);
            }
            if actions.manage_accounts {
                self.open_options(OptTab::Accounts);
            }
            if actions.open_about_update {
                self.open_options(OptTab::About);
            }
            if actions.fb {
                if let Some(dir) = &self.game_dir {
                    if let Some(url) = banner_url(dir, "Entry") {
                        open_url(&url);
                    }
                }
            }
            if actions.start {
                self.start_game(ctx);
            }
            if let Some(name) = actions.select_profile {
                if let Some(dir) = &self.game_dir {
                    let loc = if self.current_locate.is_empty() {
                        None
                    } else {
                        Some(self.current_locate.as_str())
                    };
                    match accounts::select(&default_state_dir(), dir, &name, loc) {
                        Ok(_) => {
                            self.same_profile_armed = false;
                            if let Ok(cfg) = ini::read(&dir.join("client.ini")) {
                                self.options.cfg = cfg;
                            }
                            self.refresh_accounts();
                            self.status = format!("Account switched to \"{name}\".");
                        }
                        Err(e) => self.status = format!("{e:#}"),
                    }
                }
            }
        });

        self.draw_dir_modal(ctx);
        let dir_str = self.game_dir.as_ref().map(|p| p.to_string_lossy().into_owned());
        let opt_actions = options_modal::draw_options_modal(
            ctx,
            &mut self.assets,
            &self.active_theme,
            dir_str.as_deref(),
            self.game_dir_source,
            self.detected_client,
            &self.current_locate,
            &self.profiles,
            &self.updater,
            &self.renderer_info,
            &self.launcher_prefs,
            &self.compact_summary,
            self.compact_dirty_count > 0,
            self.busy,
            &mut self.options,
        );
        self.handle_options_actions(opt_actions, ctx);
    }
}

impl AkosGuiApp {
    fn handle_options_actions(&mut self, a: options_modal::OptionsActions, ctx: &egui::Context) {
        if let Some(changes) = a.save_ini {
            if let Some(dir) = &self.game_dir {
                let ini_path = dir.join("client.ini");
                let old_loc = ini::read(&ini_path)
                    .ok()
                    .and_then(|m| m.get("Locate").cloned())
                    .unwrap_or_default();
                match ini::save(&ini_path, &changes) {
                    Ok(n) => {
                        if !changes.is_empty() && n == 0 {
                            self.options.msg = "No matching settings found in client.ini.".to_string();
                            self.options.msg_is_err = true;
                        } else {
                            if let Some(new_loc) = changes.get("Locate") {
                                if !old_loc.eq_ignore_ascii_case(new_loc) {
                                    let _ = ini::switch_language_accounts(dir, &old_loc, new_loc);
                                }
                            }
                            if let Ok(cfg) = ini::read(&ini_path) {
                                self.options.cfg = cfg;
                            }
                            self.options.draft.clear();
                            self.refresh_accounts();
                            let warn = game_proc::running();
                            let msg = if warn {
                                "Saved (close game clients so they don't overwrite client.ini)."
                            } else {
                                "Saved."
                            };
                            self.options.msg = msg.to_string();
                            self.options.msg_is_err = false;
                            self.status = msg.to_string();
                        }
                    }
                    Err(e) => {
                        self.options.msg = e;
                        self.options.msg_is_err = true;
                    }
                }
            }
        }
        if a.close {
            self.options.open = false;
            self.options.confirm_delete_account = None;
            self.options.confirm_delete_preset = None;
            self.assets.clear_thumbs();
            trim_working_set();
        }
        if let Some(name) = a.save_account {
            if let Some(dir) = &self.game_dir {
                let loc = (!self.current_locate.is_empty()).then_some(self.current_locate.as_str());
                match accounts::save_current(&default_state_dir(), dir, &name, loc) {
                    Ok(_) => {
                        self.options.new_profile_name.clear();
                        self.options.acct_err.clear();
                        self.same_profile_armed = false;
                        self.refresh_accounts();
                    }
                    Err(e) => self.options.acct_err = format!("{e:#}"),
                }
            }
        }
        if let Some(name) = a.select_account {
            if let Some(dir) = &self.game_dir {
                let loc = (!self.current_locate.is_empty()).then_some(self.current_locate.as_str());
                match accounts::select(&default_state_dir(), dir, &name, loc) {
                    Ok(_) => {
                        self.options.acct_err.clear();
                        self.same_profile_armed = false;
                        if let Ok(cfg) = ini::read(&dir.join("client.ini")) {
                            self.options.cfg = cfg;
                        }
                        self.refresh_accounts();
                    }
                    Err(e) => self.options.acct_err = format!("{e:#}"),
                }
            }
        }
        if let Some((old_name, new_name)) = a.rename_account {
            match accounts::rename(&default_state_dir(), &old_name, &new_name) {
                Ok(_) => {
                    if self.last_launched_profile.as_deref() == Some(old_name.as_str()) {
                        self.last_launched_profile = Some(new_name.trim().to_string());
                    }
                    self.options.rename_target = None;
                    self.options.acct_err.clear();
                    self.refresh_accounts();
                }
                Err(e) => self.options.acct_err = format!("{e:#}"),
            }
        }
        if let Some(name) = a.delete_account {
            match accounts::delete(&default_state_dir(), &name) {
                Ok(_) => {
                    if self.last_launched_profile.as_deref() == Some(name.as_str()) {
                        self.last_launched_profile = None;
                    }
                    self.options.acct_err.clear();
                    self.refresh_accounts();
                }
                Err(e) => self.options.acct_err = format!("{e:#}"),
            }
        }
        if let Some((name, auto_close)) = a.create_shortcut {
            if let Some(dir) = &self.game_dir {
                match create_account_shortcut(dir, &name, auto_close) {
                    Ok(path) => {
                        self.options.acct_err.clear();
                        self.options.msg = format!("Shortcut created: {path}");
                        self.options.msg_is_err = false;
                    }
                    Err(e) => self.options.acct_err = e,
                }
            }
        }
        if let Some(preset_name) = a.save_preset {
            if let Some(dir) = &self.game_dir {
                match accounts::save_preset_from_current(&default_state_dir(), dir, &preset_name) {
                    Ok(saved) => {
                        self.options.new_preset_name.clear();
                        self.options.acct_err.clear();
                        self.options.msg = format!("Saved preset \"{saved}\".");
                        self.options.msg_is_err = false;
                        self.refresh_accounts();
                    }
                    Err(e) => self.options.acct_err = format!("{e:#}"),
                }
            }
        }
        if let Some(preset_name) = a.apply_preset {
            if let Some(dir) = &self.game_dir {
                match accounts::apply_preset(&default_state_dir(), dir, &preset_name) {
                    Ok(()) => {
                        self.options.acct_err.clear();
                        if let Ok(cfg) = ini::read(&dir.join("client.ini")) {
                            self.options.cfg = cfg;
                        }
                        self.options.msg = format!("Applied preset \"{preset_name}\".");
                        self.options.msg_is_err = false;
                        self.refresh_accounts();
                    }
                    Err(e) => self.options.acct_err = format!("{e:#}"),
                }
            }
        }
        if let Some(preset_name) = a.delete_preset {
            match accounts::delete_preset(&default_state_dir(), &preset_name) {
                Ok(()) => {
                    self.options.acct_err.clear();
                    self.options.msg = format!("Deleted preset \"{preset_name}\".");
                    self.options.msg_is_err = false;
                    self.refresh_accounts();
                }
                Err(e) => self.options.acct_err = format!("{e:#}"),
            }
        }
        if let Some((acct_name, preset_opt)) = a.assign_account_preset {
            match accounts::assign_preset(&default_state_dir(), &acct_name, preset_opt.as_deref()) {
                Ok(()) => {
                    self.options.acct_err.clear();
                    self.options.msg = match preset_opt {
                        Some(p) => format!("Assigned preset \"{p}\" to \"{acct_name}\"."),
                        None => format!("Cleared preset for \"{acct_name}\"."),
                    };
                    self.options.msg_is_err = false;
                    self.refresh_accounts();
                }
                Err(e) => self.options.acct_err = format!("{e:#}"),
            }
        }
        if a.browse_game_dir {
            if let Some(picked) = native_pick_folder(Some(&self.options.dir_draft)) {
                self.options.dir_draft = picked;
                self.options.dir_err.clear();
            }
        }
        if a.open_game_dir {
            if let Some(dir) = &self.game_dir {
                let _ = Command::new("explorer.exe").arg(dir).spawn();
            }
        }
        if let Some(new_dir) = a.save_game_dir {
            let trimmed = new_dir.trim();
            let path = PathBuf::from(trimmed);
            match validate_game_dir(&path) {
                Ok(()) => {
                    let state = default_state_dir();
                    let _ = std::fs::create_dir_all(&state);
                    if let Err(e) = std::fs::write(state.join("game_dir.txt"), trimmed) {
                        self.options.dir_err = format!("Cannot save game_dir.txt: {e}");
                    } else {
                        let _ = update::save_repair(&state, &[]);
                        let _ = std::fs::remove_dir_all(state.join("staging"));
                        self.detected_client = server::detect_client(&path);
                        if self.detected_client == Some(server::ClientKind::Akos) {
                            let _ = ini::ensure_default_client_ini(&path);
                        }
                        self.game_dir = Some(path);
                        self.game_dir_source = "saved";
                        self.options.dir_err.clear();
                        if let Some((p, src)) = resolve_game_dir_with_source() {
                            self.detected_client = server::detect_client(&p);
                            self.game_dir = Some(p);
                            self.game_dir_source = src;
                        }
                        self.refresh_accounts();
                        self.refresh_tweaks_state();
                        self.options.msg = "Game directory saved.".to_string();
                        self.options.msg_is_err = false;
                        self.spawn_check(ctx.clone());
                    }
                }
                Err(e) => self.options.dir_err = e,
            }
        }
        if let Some(theme_id) = a.set_theme {
            if let Ok(saved) = theme::save_theme(&default_state_dir(), &theme_id) {
                self.active_theme = saved.to_string();
                let is_official = theme::find_theme(&self.active_theme)
                    .map(|m| m.is_official)
                    .unwrap_or(false);
                if !is_official {
                    self.assets.clear_official_textures();
                    trim_working_set();
                }
            }
        }
        if let Some(url) = a.open_url {
            if url.starts_with("https://") || url.starts_with("http://") {
                open_url(&url);
            }
        }
        if a.check_update {
            self.spawn_update_check(true, ctx.clone());
        }
        if let Some(rel) = a.download_update {
            self.spawn_update_download(rel, ctx.clone());
        }
        if let Some(ver) = a.apply_update {
            if let Ok(exe) = std::env::current_exe() {
                match self_update::apply_staged_update(&ver, &default_state_dir(), &exe) {
                    Ok(updated) => {
                        let _ = Command::new(&updated)
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn();
                        std::process::exit(0);
                    }
                    Err(e) => {
                        self.updater.status_text = format!("{e:#}");
                        self.updater.is_err = true;
                    }
                }
            }
        }
        if let Some((mode, skipped)) = a.set_update_prefs {
            let prefs = UpdatePrefs {
                mode,
                skipped_version: skipped,
            };
            match self_update::save_prefs(&default_state_dir(), &prefs) {
                Ok(()) => {
                    self.updater.prefs = prefs;
                    if let Some(check) = &mut self.updater.check {
                        if let Some(latest) = &check.latest {
                            check.skipped = self
                                .updater
                                .prefs
                                .skipped_version
                                .as_deref()
                                .map(|s| {
                                    self_update::parse_stable_semver(s)
                                        == self_update::parse_stable_semver(&latest.version)
                                })
                                .unwrap_or(false);
                        }
                    }
                }
                Err(e) => {
                    self.updater.status_text = format!("Failed to save update prefs: {e:#}");
                    self.updater.is_err = true;
                }
            }
        }
        if let Some(choice) = a.set_renderer {
            match renderer::save(&default_state_dir(), choice) {
                Ok(()) => {
                    self.renderer_info.saved = choice;
                }
                Err(e) => {
                    self.options.msg = format!("Failed to save renderer: {e}");
                    self.options.msg_is_err = true;
                }
            }
        }
        if a.restart_launcher {
            if let Err(e) = relaunch_self(&[]) {
                self.options.msg = format!("Failed to restart launcher: {e}");
                self.options.msg_is_err = true;
            } else {
                std::process::exit(0);
            }
        }
        if let Some(p) = a.set_launcher_prefs {
            if let Err(e) = prefs::save(&default_state_dir(), &p) {
                self.options.msg = format!("Failed to save preferences: {e}");
                self.options.msg_is_err = true;
            } else {
                self.launcher_prefs = p;
            }
        }
        if a.check_compact {
            self.run_compact_check();
        }
        if a.apply_compact {
            self.spawn_compact_apply(ctx.clone());
        }
        if let Some(enable) = a.toggle_readonly_logs {
            self.launcher_prefs.read_only_logs = enable;
            let _ = prefs::save(&default_state_dir(), &self.launcher_prefs);
            if let Some(dir) = &self.game_dir {
                match tweaks::set_logs_readonly(dir, enable) {
                    Ok(()) => {
                        self.options.msg = if enable {
                            "Log files set to read-only (error.log, UI.log, LoadFail.log).".to_string()
                        } else {
                            "Log files restored to writable.".to_string()
                        };
                        self.options.msg_is_err = false;
                    }
                    Err(e) => {
                        self.options.msg = e;
                        self.options.msg_is_err = true;
                    }
                }
                self.refresh_tweaks_state();
            }
        }
        if let Some((sec, key, val)) = a.apply_tweak_key {
            if let Some(dir) = &self.game_dir {
                let ini_path = dir.join("client.ini");
                match ini::upsert_in_sections(&ini_path, &[(&sec, &key, &val)]) {
                    Ok(_) => {
                        let _ = tweaks::set_global_tweak(&default_state_dir(), &sec, &key, &val);
                        if let Ok(cfg) = ini::read(&ini_path) {
                            self.options.cfg = cfg;
                        }
                        self.refresh_tweaks_state();
                        self.options.msg = format!("Saved globally: {key}={val}.");
                        self.options.msg_is_err = false;
                    }
                    Err(e) => {
                        self.options.msg = e;
                        self.options.msg_is_err = true;
                    }
                }
            }
        }
        if a.apply_recommended_tweaks {
            if let Some(dir) = &self.game_dir {
                let ini_path = dir.join("client.ini");
                let entries = [
                    ("Other", "ClearProcessWorking", "0"),
                    ("Option", "ParticlesInstancing", "1"),
                    ("Option", "Direct3D", "1"),
                ];
                match ini::upsert_in_sections(&ini_path, &entries) {
                    Ok(_) => {
                        let _ = tweaks::set_global_tweaks_batch(&default_state_dir(), &entries);
                        if let Ok(cfg) = ini::read(&ini_path) {
                            self.options.cfg = cfg;
                        }
                        self.refresh_tweaks_state();
                        self.options.msg = "Recommended tweaks applied globally.".to_string();
                        self.options.msg_is_err = false;
                    }
                    Err(e) => {
                        self.options.msg = e;
                        self.options.msg_is_err = true;
                    }
                }
            }
        }
        if a.restore_tweaks_backup {
            if let Some(dir) = &self.game_dir {
                match ini::restore_tweaks_backup(dir) {
                    Ok(()) => {
                        if let Ok(cfg) = ini::read(&dir.join("client.ini")) {
                            self.options.cfg = cfg;
                        }
                        self.refresh_tweaks_state();
                        self.options.msg = "Restored client.ini backup.".to_string();
                        self.options.msg_is_err = false;
                    }
                    Err(e) => {
                        self.options.msg = e;
                        self.options.msg_is_err = true;
                    }
                }
            }
        }
        if let Some(show) = a.toggle_client_fix_opt_in {
            self.launcher_prefs.show_client_fix_section = show;
            let _ = prefs::save(&default_state_dir(), &self.launcher_prefs);
        }
        if let Some(chk) = a.toggle_check_client_fix_on_launch {
            self.launcher_prefs.check_client_fix_on_launch = chk;
            let _ = prefs::save(&default_state_dir(), &self.launcher_prefs);
        }
        if a.check_client_fix_update && !self.options.client_fix_busy {
            if let Some(dir) = self.game_dir.clone() {
                self.options.client_fix_busy = true;
                self.options.client_fix_is_err = false;
                self.options.client_fix_status = "Checking for Client Fix updates…".to_string();
                let tx = self.cfix_tx.clone();
                let state = default_state_dir();
                let ctx_clone = ctx.clone();
                std::thread::spawn(move || {
                    let res = tweaks::check_client_fix_update(&state, &dir);
                    let _ = tx.send(ClientFixMsg::CheckDone { manual: true, res });
                    ctx_clone.request_repaint();
                });
            }
        }
        if a.install_client_fix && !self.options.client_fix_busy {
            if let Some(dir) = self.game_dir.clone() {
                self.options.client_fix_busy = true;
                self.options.client_fix_is_err = false;
                self.options.client_fix_status = "Downloading & verifying Client Fix…".to_string();
                let tx = self.cfix_tx.clone();
                let state = default_state_dir();
                let ctx_clone = ctx.clone();
                std::thread::spawn(move || {
                    let res = tweaks::install_client_fix(&state, &dir);
                    let _ = tx.send(ClientFixMsg::InstallDone(res));
                    ctx_clone.request_repaint();
                });
            }
        }
        if a.uninstall_client_fix && !self.options.client_fix_busy {
            if let Some(dir) = &self.game_dir {
                match tweaks::uninstall_client_fix(&default_state_dir(), dir) {
                    Ok(()) => {
                        self.options.client_fix_is_err = false;
                        self.options.client_fix_update_available = None;
                        self.options.client_fix_status = "Client Fix uninstalled.".to_string();
                        self.refresh_tweaks_state();
                    }
                    Err(e) => {
                        self.options.client_fix_is_err = true;
                        self.options.client_fix_status = e;
                    }
                }
            }
        }
        if let Some(cfg) = a.save_ak_fix_ini {
            if let Some(dir) = &self.game_dir {
                match tweaks::save_ak_fix_ini(dir, &cfg) {
                    Ok(()) => {
                        self.options.ak_fix_cfg = cfg;
                        self.options.client_fix_is_err = false;
                        self.options.client_fix_status = "Saved ak-fix.ini.".to_string();
                    }
                    Err(e) => {
                        self.options.client_fix_is_err = true;
                        self.options.client_fix_status = e;
                    }
                }
            }
        }
    }
}

fn main() {
    if let Ok(exe) = std::env::current_exe() {
        self_update::cleanup_old_binaries(&exe);
    }
    let state_dir = default_state_dir();
    let cli = renderer::parse_cli_args(std::env::args().skip(1));
    let plan = renderer::resolve_startup(&state_dir, &cli);
    renderer::write_starting_marker(&state_dir, plan.active);

    let active = plan.active;
    let fallback_attempted = plan.fallback_attempted;
    let mut viewport = ViewportBuilder::default()
        .with_title("Better Aura Kingdom Launcher")
        .with_inner_size([CANVAS_W, CANVAS_H])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false)
        .with_transparent(true);
    if let Some(icon) = assets::window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        renderer: active.to_eframe(),
        viewport,
        ..Default::default()
    };

    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        eframe::run_native(
            "Better Aura Kingdom Launcher",
            options,
            Box::new(move |cc| Ok(Box::new(AkosGuiApp::new(cc, plan)))),
        )
    }));

    let failed_msg = match outcome {
        Ok(Ok(())) => return,
        Ok(Err(e)) => format!("{e}"),
        Err(payload) => {
            if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "unexpected panic during renderer initialization".to_string()
            }
        }
    };

    renderer::clear_starting_marker(&state_dir);
    if !fallback_attempted {
        let other = active.other().as_str();
        if relaunch_self(&["--renderer", other, "--fallback-attempted"]).is_ok() {
            std::process::exit(0);
        }
    }

    show_error_box(
        "Better Aura Kingdom Launcher — Graphics Error",
        &format!(
            "Failed to initialize both OpenGL (glow) and DirectX 12 / Vulkan (wgpu) renderers.\n\n\
             Last error ({}): {failed_msg}\n\n\
             You can still use the command-line tool (akos.exe) without a GPU.",
            active.short_label()
        ),
    );
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::news_view::normalize_news_text;

    #[test]
    fn normalizes_cjk_brackets_in_news_titles() {
        assert_eq!(normalize_news_text("【Patch Note】"), "[Patch Note]");
        assert_eq!(
            normalize_news_text("【Limited Time Event】"),
            "[Limited Time Event]"
        );
    }
}

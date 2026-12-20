#![windows_subsystem = "windows"]

mod ini;
use akos_core::{accounts, default_state_dir, net, self_update, update, validate_game_dir, verify, Event};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::Emitter;

#[derive(Serialize, Clone)]
struct GameDirInfo {
    path: String,
    /// One of `"exe"`, `"env"`, or `"saved"`.
    source: &'static str,
}

/// Game folder precedence:
/// 1. Folder containing the launcher exe (if it is a valid client folder)
/// 2. `AKOS_GAME_DIR` environment variable (if it is a valid client folder)
/// 3. Path saved in `<state>/game_dir.txt` (if it is a valid client folder)
fn resolve_game_dir() -> Result<GameDirInfo, String> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf()));
    if let Some(d) = exe_dir {
        if validate_game_dir(&d).is_ok() {
            return Ok(GameDirInfo { path: d.to_string_lossy().into_owned(), source: "exe" });
        }
    }
    if let Some(env_dir) = std::env::var_os("AKOS_GAME_DIR").map(PathBuf::from) {
        if validate_game_dir(&env_dir).is_ok() {
            return Ok(GameDirInfo { path: env_dir.to_string_lossy().into_owned(), source: "env" });
        }
    }
    let saved_file = default_state_dir().join("game_dir.txt");
    if let Ok(text) = std::fs::read_to_string(&saved_file) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            let d = PathBuf::from(trimmed);
            if validate_game_dir(&d).is_ok() {
                return Ok(GameDirInfo { path: d.to_string_lossy().into_owned(), source: "saved" });
            }
        }
    }
    Err(format!(
        "Game folder not found. Select your official Aura Kingdom client folder (containing game.bin and pkg\\) or configure {}.",
        saved_file.display()
    ))
}

fn game_dir() -> Result<PathBuf, String> {
    resolve_game_dir().map(|info| PathBuf::from(info.path))
}

#[tauri::command]
fn get_game_dir() -> Option<GameDirInfo> {
    resolve_game_dir().ok()
}

#[tauri::command]
fn set_game_dir(path: String) -> Result<GameDirInfo, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Please enter or select a folder path.".into());
    }
    validate_game_dir(Path::new(trimmed))?;
    let state = default_state_dir();
    std::fs::create_dir_all(&state).map_err(|e| format!("Cannot create state folder: {e}"))?;
    std::fs::write(state.join("game_dir.txt"), trimmed)
        .map_err(|e| format!("Cannot save game_dir.txt: {e}"))?;
    // Clear stale scan/verify state so results from the previous install never carry over.
    let _ = update::save_repair(&state, &[]);
    let _ = std::fs::remove_dir_all(state.join("staging"));
    resolve_game_dir()
}

#[cfg(windows)]
fn native_pick_folder(initial: Option<String>) -> Result<Option<String>, String> {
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
        let res = (|| -> Result<Option<String>, String> {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)
                .map_err(|e| format!("Could not open folder picker: {e}"))?;
            let opts = dialog
                .GetOptions()
                .map_err(|e| format!("Could not read dialog options: {e}"))?;
            dialog
                .SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
                .map_err(|e| format!("Could not set dialog options: {e}"))?;
            dialog
                .SetTitle(w!("Select Aura Kingdom Official Client Folder"))
                .map_err(|e| format!("Could not set dialog title: {e}"))?;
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
                    return Ok(None);
                }
                return Err(format!("Folder picker failed: {e}"));
            }
            let item = dialog
                .GetResult()
                .map_err(|e| format!("Could not read selected folder: {e}"))?;
            let pwstr: PWSTR = item
                .GetDisplayName(SIGDN_FILESYSPATH)
                .map_err(|e| format!("Could not read folder path: {e}"))?;
            let picked = pwstr.to_string().map_err(|e| format!("Invalid folder path: {e}"));
            CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
            picked.map(Some)
        })();
        if should_uninit {
            CoUninitialize();
        }
        res
    }
}

#[cfg(not(windows))]
fn native_pick_folder(_initial: Option<String>) -> Result<Option<String>, String> {
    Err("Folder picker is only supported on Windows.".into())
}

#[tauri::command]
async fn pick_folder(initial: Option<String>) -> Result<Option<String>, String> {
    std::thread::spawn(move || native_pick_folder(initial))
        .join()
        .map_err(|_| "Folder picker thread panicked".to_string())?
}

fn config() -> Result<update::Config, String> {
    Ok(update::Config { game: game_dir()?, state: default_state_dir(), threads: 6, check_running: true })
}

#[tauri::command]
fn read_settings() -> Result<HashMap<String, String>, String> { ini::read(&game_dir()?.join("client.ini")) }

#[derive(Serialize)]
struct SaveSettingsResult {
    updated: usize,
    game_running: bool,
}

#[tauri::command]
fn save_settings(changes: HashMap<String, String>) -> Result<SaveSettingsResult, String> {
    let dir = game_dir()?;
    let ini_path = dir.join("client.ini");
    let old_locate = ini::read(&ini_path).ok().and_then(|m| m.get("Locate").cloned()).unwrap_or_default();
    let count = ini::save(&ini_path, &changes)?;
    if !changes.is_empty() && count == 0 {
        return Err("No matching settings were found in client.ini.".into());
    }
    if let Some(new_locate) = changes.get("Locate") {
        if !old_locate.eq_ignore_ascii_case(new_locate) {
            ini::switch_language_accounts(&dir, &old_locate, new_locate)?;
        }
    }
    Ok(SaveSettingsResult { updated: count, game_running: akos_core::proc::running() })
}

#[tauri::command]
fn start_game() -> Result<(), String> {
    let dir = game_dir()?;
    Command::new(dir.join("game.bin")).arg("EasyFun").current_dir(&dir)
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ()).map_err(|e| format!("Could not start the game: {e}"))
}

fn open_url(url: &str) {
    let _ = Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
}

#[derive(Serialize)]
struct AppInfo {
    name: &'static str,
    version: &'static str,
}

#[tauri::command]
fn get_app_info() -> AppInfo {
    AppInfo {
        name: "Better Aura Kingdom Launcher",
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[tauri::command]
fn minimize_window(window: tauri::Window) {
    let _ = window.minimize();
}

#[tauri::command]
fn close_window(window: tauri::Window) {
    let _ = window.close();
}

const VALID_THEMES: &[&str] = &[
    "official-sorcerer",
    "official-astraea",
    "official-serena",
    "official-dante",
    "official-tyr",
    "official-chibi",
    "official-whipmaster",
    "celestial-midnight",
    "celestial-oled",
    "celestial-light",
];
const DEFAULT_THEME: &str = "celestial-midnight";

fn normalize_theme(raw: &str) -> &str {
    let t = raw.trim();
    if t == "official" {
        "official-chibi"
    } else {
        t
    }
}

#[tauri::command]
fn get_theme() -> String {
    let path = default_state_dir().join("theme.txt");
    if let Ok(raw) = std::fs::read_to_string(path) {
        let t = normalize_theme(&raw);
        if VALID_THEMES.contains(&t) {
            return t.to_string();
        }
    }
    DEFAULT_THEME.to_string()
}

#[tauri::command]
fn set_theme(theme: String) -> Result<String, String> {
    let t = normalize_theme(&theme);
    if !VALID_THEMES.contains(&t) {
        return Err(format!("Unknown theme: {t}"));
    }
    let state = default_state_dir();
    std::fs::create_dir_all(&state).map_err(|e| format!("Cannot create state folder: {e}"))?;
    std::fs::write(state.join("theme.txt"), t)
        .map_err(|e| format!("Cannot save theme.txt: {e}"))?;
    Ok(t.to_string())
}

#[tauri::command]
fn open_news(nid: u32) {
    open_url(&format!("https://www.x-legend.com/online/aurakingdom/patch/en/news_in.php?nid={nid}"));
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only http/https URLs are allowed.".into());
    }
    open_url(&url);
    Ok(())
}

/// Address for a key (Entry = Facebook) in Banner.ini.
fn banner(key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(&std::fs::read(game_dir().ok()?.join("Banner.ini")).ok()?).replace('\0', "");
    let line = text.lines().find(|l| l.trim_start().to_lowercase().starts_with(&key.to_lowercase()))?;
    let url = line[line.find("http")?..].split_whitespace().next()?.to_string();
    Some(url)
}

#[tauri::command]
fn open_facebook() {
    if let Some(url) = banner("Entry") { open_url(&url); }
}

// ---- long-running work: runs on a blocking thread, reports through the "akos" event ----

#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Msg { Stage { text: String }, Progress { done: usize, total: usize }, File { path: String }, Note { text: String }, Failed { path: String, why: String } }

fn sink(app: tauri::AppHandle) -> impl Fn(Event<'_>) + Sync {
    move |e| {
        let m = match e {
            Event::Stage(s) => Msg::Stage { text: s.into() },
            Event::Progress { done, total } => Msg::Progress { done, total },
            Event::File(p) => Msg::File { path: p.into() },
            Event::Note(s) => Msg::Note { text: s.into() },
            Event::Failed { path, why } => Msg::Failed { path: path.into(), why: why.into() },
        };
        let _ = app.emit("akos", m);
    }
}

#[derive(Serialize)]
struct ScanResult {
    total: usize,
    damaged: usize,
    loose_total: usize,
    loose_damaged: usize,
    secs: f64,
}

#[tauri::command]
async fn scan(app: tauri::AppHandle) -> Result<ScanResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config()?;
        let ev = sink(app);
        let r = verify::verify(&cfg.game.join("pkg"), 0, &ev).map_err(|e| format!("{e:#}"))?;
        let paths: Vec<String> = r.failures.iter().map(|f| f.path.clone()).collect();
        update::save_repair(&cfg.state, &paths).map_err(|e| format!("{e:#}"))?;
        let src = net::Http::new(net::DEFAULT_HOST);
        let lr = update::verify_loose_live(&cfg, &src, &ev).map_err(|e| format!("{e:#}"))?;
        let loose_total = lr.total;
        let loose_damaged = lr.failures.len();
        if paths.is_empty() && loose_damaged == 0 {
            if let Ok(removed) = verify::clean_stray_pkgs(&cfg.game.join("pkg")) {
                if !removed.is_empty() {
                    ev(Event::Note(&format!("Removed {} stray .pkg file(s).", removed.len())));
                }
            }
        }
        Ok(ScanResult {
            total: r.total,
            damaged: paths.len(),
            loose_total,
            loose_damaged,
            secs: r.secs,
        })
    }).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct CheckResult { version: String, count: usize, launcher_update: bool, deletions: usize, interrupted: bool }

#[tauri::command]
async fn check(app: tauri::AppHandle) -> Result<CheckResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config()?;
        if update::pending(&cfg) {
            return Ok(CheckResult { version: String::new(), count: 0, launcher_update: false, deletions: 0, interrupted: true });
        }
        let src = net::Http::new(net::DEFAULT_HOST);
        let p = update::plan(&cfg, &src, &update::load_repair(&cfg.state), &sink(app)).map_err(|e| format!("{e:#}"))?;
        Ok(CheckResult { version: p.version, count: p.items.len(), launcher_update: p.launcher_update, deletions: p.deletions, interrupted: false })
    }).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct UpdateResult { applied: usize, failed: usize }

#[tauri::command]
async fn run_update(app: tauri::AppHandle) -> Result<UpdateResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cfg = config()?;
        let ev = sink(app);
        update::recover(&cfg).map_err(|e| format!("{e:#}"))?;
        let src = net::Http::new(net::DEFAULT_HOST);
        let plan = update::plan(&cfg, &src, &update::load_repair(&cfg.state), &ev).map_err(|e| format!("{e:#}"))?;
        let out = update::apply(&cfg, &src, &plan, &ev).map_err(|e| format!("{e:#}"))?;
        if out.failed.is_empty() { let _ = update::save_repair(&cfg.state, &[]); }
        Ok(UpdateResult { applied: out.applied, failed: out.failed.len() })
    }).await.map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct AccountProfileDto {
    name: String,
    last_used_locate: Option<String>,
    is_active: bool,
}

#[derive(Serialize)]
struct AccountListResponse {
    current_locate: String,
    profiles: Vec<AccountProfileDto>,
}

fn current_locate(dir: &Path) -> Option<String> {
    ini::read(&dir.join("client.ini"))
        .ok()
        .and_then(|m| m.get("Locate").cloned())
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
}

fn build_account_response(dir: &Path) -> Result<AccountListResponse, String> {
    let locate = current_locate(dir).unwrap_or_default();
    let list = accounts::list(&default_state_dir(), dir).map_err(|e| format!("{e:#}"))?;
    let profiles = list
        .into_iter()
        .map(|p| AccountProfileDto {
            name: p.name,
            last_used_locate: p.last_used_locate,
            is_active: p.is_active,
        })
        .collect();
    Ok(AccountListResponse { current_locate: locate, profiles })
}

#[tauri::command]
fn list_accounts() -> Result<AccountListResponse, String> {
    build_account_response(&game_dir()?)
}

#[tauri::command]
fn save_account(name: String) -> Result<AccountListResponse, String> {
    let dir = game_dir()?;
    let loc = current_locate(&dir);
    accounts::save_current(&default_state_dir(), &dir, &name, loc.as_deref())
        .map_err(|e| format!("{e:#}"))?;
    build_account_response(&dir)
}

#[tauri::command]
fn select_account(name: String) -> Result<AccountListResponse, String> {
    let dir = game_dir()?;
    let loc = current_locate(&dir);
    accounts::select(&default_state_dir(), &dir, &name, loc.as_deref())
        .map_err(|e| format!("{e:#}"))?;
    build_account_response(&dir)
}

#[tauri::command]
fn rename_account(old_name: String, new_name: String) -> Result<AccountListResponse, String> {
    let dir = game_dir()?;
    accounts::rename(&default_state_dir(), &old_name, &new_name).map_err(|e| format!("{e:#}"))?;
    build_account_response(&dir)
}

#[tauri::command]
fn delete_account(name: String) -> Result<AccountListResponse, String> {
    let dir = game_dir()?;
    accounts::delete(&default_state_dir(), &name).map_err(|e| format!("{e:#}"))?;
    build_account_response(&dir)
}

#[cfg(windows)]
#[tauri::command]
fn create_account_shortcut(name: String, auto_close: bool) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let dir = game_dir()?;
    let profiles = accounts::list(&default_state_dir(), &dir).map_err(|e| format!("{e:#}"))?;
    if !profiles.iter().any(|p| p.name.eq_ignore_ascii_case(&name)) {
        return Err(format!("Account profile '{name}' not found."));
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .ok_or_else(|| "Cannot determine launcher directory.".to_string())?;
    let cli_path = exe_dir.join("akos.exe");
    if !cli_path.is_file() {
        return Err("akos.exe must be in the same folder as akos-launcher.exe to create direct-launch shortcuts.".into());
    }
    let icon_path = format!("{},0", dir.join("game.bin").display());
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
        .env("AKOS_LNK_NAME", &name)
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
#[tauri::command]
fn create_account_shortcut(_name: String, _auto_close: bool) -> Result<String, String> {
    Err("Desktop shortcuts are only supported on Windows.".into())
}

fn is_valid_webview2_version(pv: &str) -> bool {
    let t = pv.trim();
    !t.is_empty() && t != "0.0.0.0"
}

#[cfg(windows)]
fn webview2_installed() -> bool {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE,
    };

    const SUBKEYS: &[PCWSTR] = &[
        w!(r"SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
        w!(r"Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
        w!(r"SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"),
    ];
    let roots = [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE];

    for (root, subkey) in roots.into_iter().zip(SUBKEYS.iter().copied()) {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(root, subkey, Some(0), KEY_READ, &mut hkey).is_ok() {
                let mut buf = [0u16; 128];
                let mut len = (buf.len() * 2) as u32;
                let mut kind = REG_VALUE_TYPE::default();
                let res = RegQueryValueExW(
                    hkey,
                    w!("pv"),
                    None,
                    Some(&mut kind),
                    Some(buf.as_mut_ptr() as *mut u8),
                    Some(&mut len),
                );
                let _ = RegCloseKey(hkey);
                if res.is_ok() && len >= 2 {
                    let units = (len as usize) / 2;
                    let slice = &buf[..units.min(buf.len())];
                    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                    let ver = String::from_utf16_lossy(&slice[..end]);
                    if is_valid_webview2_version(&ver) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(windows)]
fn ensure_webview2_or_exit() {
    if webview2_installed() {
        return;
    }
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    unsafe {
        MessageBoxW(
            None,
            w!(
                "Microsoft Edge WebView2 Runtime is required to run Better Aura Kingdom Launcher (Windows 10/11 x64).\n\n\
                 Please install the Evergreen WebView2 Runtime from:\n\
                 https://developer.microsoft.com/microsoft-edge/webview2/\n\n\
                 Note: The akos.exe CLI tool works without WebView2."
            ),
            w!("Better Aura Kingdom Launcher — WebView2 Required"),
            MB_OK | MB_ICONERROR,
        );
    }
    std::process::exit(1);
}

#[cfg(not(windows))]
fn ensure_webview2_or_exit() {}

#[tauri::command]
fn get_update_prefs() -> self_update::UpdatePrefs {
    self_update::load_prefs(&default_state_dir())
}

#[tauri::command]
fn set_update_prefs(
    mode: String,
    skipped_version: Option<String>,
) -> Result<self_update::UpdatePrefs, String> {
    let parsed_mode = self_update::UpdateMode::parse(&mode)
        .ok_or_else(|| format!("Invalid update mode: {mode}"))?;
    let prefs = self_update::UpdatePrefs {
        mode: parsed_mode,
        skipped_version: skipped_version.and_then(|s| {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        }),
    };
    self_update::save_prefs(&default_state_dir(), &prefs).map_err(|e| e.to_string())?;
    Ok(prefs)
}

#[tauri::command]
async fn check_launcher_update() -> Result<self_update::UpdateCheckResult, String> {
    std::thread::spawn(|| {
        self_update::check_latest(env!("CARGO_PKG_VERSION"), &default_state_dir())
            .map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "Update check thread panicked".to_string())?
}

#[tauri::command]
async fn download_launcher_update(release: self_update::ReleaseInfo) -> Result<String, String> {
    std::thread::spawn(move || {
        self_update::download_and_verify(&release, &default_state_dir())
            .map(|staged| staged.version)
            .map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "Update download thread panicked".to_string())?
}

#[tauri::command]
fn apply_launcher_update(version: String) -> Result<(), String> {
    let current_exe =
        std::env::current_exe().map_err(|e| format!("Cannot locate running executable: {e}"))?;
    let updated_exe =
        self_update::apply_staged_update(&version, &default_state_dir(), &current_exe)
            .map_err(|e| e.to_string())?;
    Command::new(&updated_exe)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Updated binary is ready, but failed to relaunch: {e}"))?;
    std::process::exit(0);
}

fn main() {
    ensure_webview2_or_exit();
    if let Ok(exe) = std::env::current_exe() {
        self_update::cleanup_old_binaries(&exe);
    }
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            start_game,
            read_settings,
            save_settings,
            get_app_info,
            get_theme,
            set_theme,
            get_update_prefs,
            set_update_prefs,
            check_launcher_update,
            download_launcher_update,
            apply_launcher_update,
            minimize_window,
            close_window,
            open_news,
            open_external_url,
            open_facebook,
            get_game_dir,
            set_game_dir,
            pick_folder,
            list_accounts,
            save_account,
            select_account,
            rename_account,
            delete_account,
            create_account_shortcut,
            scan,
            check,
            run_update
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the launcher");
}

#[cfg(test)]
mod tests {
    use super::is_valid_webview2_version;

    #[test]
    fn webview2_pv_validation() {
        assert!(!is_valid_webview2_version(""));
        assert!(!is_valid_webview2_version("   "));
        assert!(!is_valid_webview2_version("0.0.0.0"));
        assert!(is_valid_webview2_version("131.0.2903.86"));
    }
}

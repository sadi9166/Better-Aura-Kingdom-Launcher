use akos_core::{accounts, compact, default_state_dir, net, tweaks, update, verify, Event};
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Parser)]
#[command(about = "Aura Kingdom (AKOS) client tools")]
struct Cli {
    /// Game folder (the one containing pkg/ and game.bin)
    #[arg(short, long, global = true)]
    game: Option<PathBuf>,
    /// Launcher state folder (backups, staging, repair list)
    #[arg(long, global = true)]
    state: Option<PathBuf>,
    /// Worker threads (0 = one per CPU thread)
    #[arg(short, long, global = true, default_value_t = 0)]
    threads: usize,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// CRC-check every pkg entry (read-only); damaged entries are remembered for the next update
    Verify {
        /// Check this pkg folder directly instead of <game>/pkg
        #[arg(long)]
        pkg_dir: Option<PathBuf>,
        /// Remove stray .pkg files not referenced by pkg.sp or pkg.idx
        #[arg(long)]
        clean_stray: bool,
        /// Also verify loose files against the live server manifest
        #[arg(long)]
        loose: bool,
        /// Patch host (used with --loose)
        #[arg(long, default_value = net::DEFAULT_HOST)]
        host: String,
        /// Use a saved patch folder instead of the server (testing)
        #[arg(long)]
        from: Option<PathBuf>,
    },
    /// Compare with the server; add --apply to download and install
    Update {
        #[arg(long)]
        apply: bool,
        /// Patch host
        #[arg(long, default_value = net::DEFAULT_HOST)]
        host: String,
        /// Use a saved patch folder instead of the server (testing)
        #[arg(long)]
        from: Option<PathBuf>,
    },
    /// Reclaim dead space in dirty .pkg files sequentially (dry run unless --apply)
    Compact {
        #[arg(long)]
        apply: bool,
        /// Only compact PKGs with at least this many MB of reclaimable dead space
        #[arg(long, default_value_t = 0)]
        min_waste_mb: u64,
    },
    /// Verify/update against the live server, switch to an account profile, and launch game.bin
    Launch {
        /// Saved account profile name to activate before launching
        #[arg(short, long)]
        profile: Option<String>,
        /// Patch host
        #[arg(long, default_value = net::DEFAULT_HOST)]
        host: String,
        /// Use a saved patch folder instead of the server (testing)
        #[arg(long)]
        from: Option<PathBuf>,
        /// Pause for Enter on error (used by Desktop shortcuts so errors remain visible)
        #[arg(long)]
        pause_on_error: bool,
        /// Pause for Enter after launching game.bin instead of closing the console automatically
        #[arg(long)]
        keep_open: bool,
        /// Check/update and validate profile without spawning game.bin
        #[arg(long)]
        dry_run: bool,
        /// Seconds to hold the cross-process launch lock (0 = auto-detect game window + 9s buffer)
        #[arg(long, default_value_t = 0)]
        hold_secs: u64,
        /// One-off named client settings preset override for this launch
        #[arg(long)]
        preset: Option<String>,
    },
    /// Manage reusable named client.ini settings presets and account assignments
    Preset {
        #[command(subcommand)]
        action: PresetCmd,
    },
    /// Hidden CLI helper: update once, then launch multiple profiles sequentially
    #[command(hide = true)]
    LaunchGroup {
        /// Comma-separated account profile names (e.g. "Main,Alt1,Alt2")
        #[arg(long)]
        profiles: String,
        /// Seconds to hold launch lock between clients (0 = auto-detect game window + 9s buffer)
        #[arg(long, default_value_t = 0)]
        delay: u64,
        /// Patch host
        #[arg(long, default_value = net::DEFAULT_HOST)]
        host: String,
        /// Use a saved patch folder instead of the server (testing)
        #[arg(long)]
        from: Option<PathBuf>,
        /// Pause for Enter on error (used by Desktop shortcuts so errors remain visible)
        #[arg(long)]
        pause_on_error: bool,
        /// Pause for Enter after launching all clients
        #[arg(long)]
        keep_open: bool,
        /// Check/update and validate profiles without spawning game.bin
        #[arg(long)]
        dry_run: bool,
    },
    /// Hidden CLI helper: create a Desktop shortcut that runs `launch-group`
    #[command(hide = true)]
    ShortcutGroup {
        /// Comma-separated account profile names (e.g. "Main,Alt1,Alt2")
        #[arg(long)]
        profiles: String,
        /// Shortcut label ("Aura Kingdom (<name>).lnk")
        #[arg(long)]
        name: String,
        /// Seconds to hold launch lock between clients (0 = auto-detect game window + 9s buffer)
        #[arg(long, default_value_t = 0)]
        delay: u64,
        /// Close the console automatically after all clients are launched
        #[arg(long)]
        auto_close: bool,
    },
}

#[derive(Subcommand)]
enum PresetCmd {
    /// List saved client settings presets
    List,
    /// Save the game folder's current client.ini as a named preset
    Save { name: String },
    /// Apply a named preset to client.ini (overlaying global tweaks)
    Apply { name: String },
    /// Assign (or --clear) a named preset for an account profile
    Assign {
        profile: String,
        /// Preset name to assign
        preset: Option<String>,
        /// Clear the profile's assigned preset
        #[arg(long)]
        clear: bool,
    },
    /// Delete a saved named preset
    Delete { name: String },
}

fn print(e: Event) {
    match e {
        Event::Stage(s) => println!("== {s}"),
        Event::Note(s) => println!("note: {s}"),
        Event::Failed { path, why } => println!("FAILED {path}: {why}"),
        Event::Progress { .. } | Event::File(_) => {}
    }
}

fn main() {
    let cli = Cli::parse();
    let pause_on_error = matches!(
        cli.cmd,
        Cmd::Launch { pause_on_error: true, .. }
            | Cmd::LaunchGroup { pause_on_error: true, .. }
    );
    if let Err(e) = run(cli) {
        eprintln!("\nERROR: {e:#}");
        if pause_on_error {
            eprintln!("\nPress Enter to close...");
            let mut buf = String::new();
            let _ = std::io::stdin().read_line(&mut buf);
        }
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let state = cli.state.clone().unwrap_or_else(default_state_dir);
    match cli.cmd {
        Cmd::Verify { pkg_dir, clean_stray, loose, host, from } => {
            if loose && cli.game.is_none() {
                anyhow::bail!("--loose requires --game <dir>");
            }
            let dir = match (&pkg_dir, &cli.game) {
                (Some(d), _) => d.clone(),
                (None, Some(g)) => g.join("pkg"),
                _ => anyhow::bail!("give --game or --pkg-dir"),
            };
            let r = verify::verify(&dir, cli.threads, &print)?;
            let mb = r.bytes as f64 / 1_048_576.0;
            println!("{} entries, {} failed; {mb:.0} MB unpacked in {:.1} s ({:.0} MB/s)", r.total, r.failures.len(), r.secs, mb / r.secs);
            for f in r.failures.iter().take(10) {
                println!("  {} | {}", f.path, f.detail);
            }
            let mut loose_failed = 0usize;
            if loose {
                let game = cli.game.clone().unwrap();
                let cfg = update::Config { game, state: state.clone(), threads: if cli.threads == 0 { 6 } else { cli.threads }, check_running: false };
                let src: Box<dyn net::Source> = if let Some(d) = from {
                    Box::new(net::DirSource(d))
                } else {
                    Box::new(net::Http::new(&host))
                };
                let lr = update::verify_loose_live(&cfg, src.as_ref(), &print)?;
                let missing = lr.failures.iter().filter(|f| f.kind == update::LooseIssue::Missing).count();
                let corrupted = lr.failures.len() - missing;
                loose_failed = lr.failures.len();
                println!(
                    "loose files: {} checked, {missing} missing, {corrupted} corrupted ({:.1} s)",
                    lr.total, lr.secs
                );
                for f in lr.failures.iter().take(10) {
                    let kind = if f.kind == update::LooseIssue::Missing { "MISSING" } else { "CORRUPTED" };
                    println!("  {kind} {} | {}", f.path, f.detail);
                }
            }
            if clean_stray {
                let removed = verify::clean_stray_pkgs(&dir)?;
                if !removed.is_empty() {
                    println!("removed {} stray .pkg file(s)", removed.len());
                }
            } else if let Ok(strays) = verify::find_stray_pkgs(&dir) {
                if !strays.is_empty() {
                    println!("found {} stray .pkg file(s) (pass --clean-stray to remove)", strays.len());
                }
            }
            let paths: Vec<String> = r.failures.iter().map(|f| f.path.clone()).collect();
            update::save_repair(&state, &paths)?;
            if !paths.is_empty() || loose_failed > 0 {
                std::process::exit(2);
            }
        }
        Cmd::Update { apply, host, from } => {
            let game = cli.game.clone().context("give --game")?;
            let cfg = update::Config { game, state, threads: if cli.threads == 0 { 6 } else { cli.threads }, check_running: true };
            let src: Box<dyn net::Source> = match from {
                Some(d) => Box::new(net::DirSource(d)),
                None => Box::new(net::Http::new(&host)),
            };
            if apply && update::recover(&cfg)? {
                println!("restored the files of an interrupted update");
            }
            let repair = update::load_repair(&cfg.state);
            let plan = update::plan(&cfg, src.as_ref(), &repair, &print)?;
            println!("server version {}", plan.version);
            for it in &plan.items {
                println!("  {} {}", if it.pack { "pkg  " } else { "loose" }, it.path);
            }
            println!("{} files need updating, {} scheduled for deletion", plan.items.len(), plan.deletions);
            if (plan.items.is_empty() && plan.deletions_list.is_empty()) || !apply {
                if !plan.items.is_empty() || !plan.deletions_list.is_empty() {
                    println!("dry run: nothing was written (add --apply)");
                }
                return Ok(());
            }
            let out = update::apply(&cfg, src.as_ref(), &plan, &print)?;
            println!("applied {} files, {} failed", out.applied, out.failed.len());
            if out.failed.is_empty() {
                update::save_repair(&cfg.state, &[])?;
            } else {
                println!("the game is NOT fully up to date; run again");
            }
        }
        Cmd::Compact { apply, min_waste_mb } => {
            let game = cli.game.clone().context("give --game")?;
            let cfg = update::Config { game, state, threads: 1, check_running: true };
            if apply && update::recover(&cfg)? {
                println!("restored the files of an interrupted update");
            }
            let min_bytes = min_waste_mb * 1_048_576;
            let p = compact::plan_with_threshold(&cfg.game, min_bytes)?;
            let mb = p.reclaimable_bytes as f64 / 1_048_576.0;
            println!(
                "{} dirty pkg(s) ({} empty, {} bloated-only), {mb:.1} MB reclaimable",
                p.dirty_pkgs.len(),
                p.empty_pkgs,
                p.bloated_only
            );
            if p.dirty_pkgs.is_empty() || !apply {
                if !p.dirty_pkgs.is_empty() {
                    println!("dry run: nothing was written (add --apply)");
                }
                return Ok(());
            }
            let out = compact::apply_with_threshold(&cfg, min_bytes, &print)?;
            println!(
                "compacted {} pkg(s), reclaimed {:.1} MB",
                out.compacted_pkgs,
                out.reclaimed_bytes as f64 / 1_048_576.0
            );
        }
        Cmd::Launch { profile, host, from, keep_open, dry_run, hold_secs, preset, .. } => {
            let game = akos_core::resolve_game_dir(cli.game.as_deref(), &state)
                .map_err(|e| anyhow::anyhow!(e))?;
            if let Some(ref name) = profile {
                let profiles = accounts::list(&state, &game)?;
                if !profiles.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
                    anyhow::bail!("Account profile '{name}' not found.");
                }
            }
            if let Some(ref p) = preset {
                let presets = accounts::list_presets(&state)?;
                if !presets.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                    anyhow::bail!("Settings preset '{p}' not found.");
                }
            }
            ensure_updated(&game, &state, cli.threads, &host, from.as_deref())?;
            if let Some(ref name) = profile {
                let loc = accounts::read_client_locate(&game);
                let _lock = LaunchLock::acquire();
                let info = accounts::select_with_preset_override(
                    &state,
                    &game,
                    name,
                    loc.as_deref(),
                    preset.as_deref(),
                )?;
                tweaks::enforce_readonly_logs_if_enabled(&state, &game);
                if let Some(p) = preset.as_deref().or(info.assigned_preset.as_deref()) {
                    println!("Account profile switched to \"{name}\" (preset: \"{p}\").");
                } else {
                    println!("Account profile switched to \"{name}\".");
                }
                if dry_run {
                    println!("Dry run: skipping game.bin launch.");
                    return Ok(());
                }
                let mut child = Command::new(game.join("game.bin"))
                    .arg("EasyFun")
                    .current_dir(&game)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .context("Could not start game.bin")?;
                println!("Launched game.bin.");
                wait_for_game_init(&mut child, hold_secs);
            } else {
                if let Some(ref p) = preset {
                    accounts::apply_preset(&state, &game, p)?;
                    println!("Applied settings preset \"{p}\".");
                }
                tweaks::enforce_readonly_logs_if_enabled(&state, &game);
                if dry_run {
                    println!("Dry run: skipping game.bin launch.");
                    return Ok(());
                }
                Command::new(game.join("game.bin"))
                    .arg("EasyFun")
                    .current_dir(&game)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .context("Could not start game.bin")?;
                println!("Launched game.bin.");
            }
            if keep_open {
                println!("\nPress Enter to close...");
                let mut buf = String::new();
                let _ = std::io::stdin().read_line(&mut buf);
            }
        }
        Cmd::Preset { action } => match action {
            PresetCmd::List => {
                let presets = accounts::list_presets(&state)?;
                if presets.is_empty() {
                    println!("No saved client settings presets.");
                } else {
                    for p in presets {
                        println!("{p}");
                    }
                }
            }
            PresetCmd::Save { name } => {
                let game = akos_core::resolve_game_dir(cli.game.as_deref(), &state)
                    .map_err(|e| anyhow::anyhow!(e))?;
                let saved = accounts::save_preset_from_current(&state, &game, &name)?;
                println!("Saved client settings preset \"{saved}\".");
            }
            PresetCmd::Apply { name } => {
                let game = akos_core::resolve_game_dir(cli.game.as_deref(), &state)
                    .map_err(|e| anyhow::anyhow!(e))?;
                accounts::apply_preset(&state, &game, &name)?;
                println!("Applied client settings preset \"{name}\" (with global tweaks).");
            }
            PresetCmd::Assign { profile, preset, clear } => {
                if clear || preset.is_none() {
                    accounts::assign_preset(&state, &profile, None)?;
                    println!("Cleared assigned preset for \"{profile}\".");
                } else if let Some(p) = preset {
                    accounts::assign_preset(&state, &profile, Some(&p))?;
                    println!("Assigned preset \"{p}\" to \"{profile}\".");
                }
            }
            PresetCmd::Delete { name } => {
                accounts::delete_preset(&state, &name)?;
                println!("Deleted settings preset \"{name}\".");
            }
        },
        Cmd::LaunchGroup { profiles, delay, host, from, keep_open, dry_run, .. } => {
            let names = parse_profile_list(&profiles)?;
            let game = akos_core::resolve_game_dir(cli.game.as_deref(), &state)
                .map_err(|e| anyhow::anyhow!(e))?;
            let existing = accounts::list(&state, &game)?;
            for name in &names {
                if !existing.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
                    anyhow::bail!("Account profile '{name}' not found.");
                }
            }
            ensure_updated(&game, &state, cli.threads, &host, from.as_deref())?;
            if dry_run {
                println!("Dry run: validated {} profile(s): {}", names.len(), names.join(", "));
                return Ok(());
            }
            for (idx, name) in names.iter().enumerate() {
                let loc = accounts::read_client_locate(&game);
                let _lock = LaunchLock::acquire();
                accounts::select(&state, &game, name, loc.as_deref())?;
                tweaks::enforce_readonly_logs_if_enabled(&state, &game);
                println!("[{}/{}] Account profile switched to \"{name}\".", idx + 1, names.len());
                let mut child = Command::new(game.join("game.bin"))
                    .arg("EasyFun")
                    .current_dir(&game)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .with_context(|| format!("Could not start game.bin for profile '{name}'"))?;
                println!("[{}/{}] Launched game.bin.", idx + 1, names.len());
                wait_for_game_init(&mut child, delay);
            }
            if keep_open {
                println!("\nPress Enter to close...");
                let mut buf = String::new();
                let _ = std::io::stdin().read_line(&mut buf);
            }
        }
        Cmd::ShortcutGroup { profiles, name, delay, auto_close } => {
            let names = parse_profile_list(&profiles)?;
            let clean_name = accounts::validate_name(&name)?;
            let game = akos_core::resolve_game_dir(cli.game.as_deref(), &state)
                .map_err(|e| anyhow::anyhow!(e))?;
            let existing = accounts::list(&state, &game)?;
            for n in &names {
                if !existing.iter().any(|p| p.name.eq_ignore_ascii_case(n)) {
                    anyhow::bail!("Account profile '{n}' not found.");
                }
            }
            let joined = names.join(",");
            let lnk = create_group_shortcut(&game, &clean_name, &joined, delay, auto_close)?;
            println!("Shortcut created: {lnk}");
        }
    }
    Ok(())
}

fn ensure_updated(
    game: &PathBuf,
    state: &PathBuf,
    threads: usize,
    host: &str,
    from: Option<&std::path::Path>,
) -> Result<()> {
    let cfg = update::Config {
        game: game.clone(),
        state: state.clone(),
        threads: if threads == 0 { 6 } else { threads },
        check_running: true,
    };
    let src: Box<dyn net::Source> = match from {
        Some(d) => Box::new(net::DirSource(d.to_path_buf())),
        None => Box::new(net::Http::new(host)),
    };
    if update::pending(&cfg) {
        println!("== Recovering interrupted update...");
        update::recover(&cfg)?;
    }
    let plan = update::plan(&cfg, src.as_ref(), &update::load_repair(&cfg.state), &print)?;
    if !plan.items.is_empty() || !plan.deletions_list.is_empty() {
        println!(
            "Updating {} file(s), {} deletion(s)...",
            plan.items.len(),
            plan.deletions_list.len()
        );
        let out = update::apply(&cfg, src.as_ref(), &plan, &print)?;
        if !out.failed.is_empty() {
            anyhow::bail!(
                "{} file(s) could not be downloaded; refusing to launch outdated client",
                out.failed.len()
            );
        }
        update::save_repair(&cfg.state, &[])?;
    } else {
        println!("Client is up to date (version {}).", plan.version);
    }
    Ok(())
}

fn parse_profile_list(raw: &str) -> Result<Vec<String>> {
    let list: Vec<String> = raw
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    if list.is_empty() {
        anyhow::bail!("--profiles must contain at least one profile name.");
    }
    Ok(list)
}

#[cfg(windows)]
fn has_visible_window(target_pid: u32) -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(*mut core::ffi::c_void, isize) -> i32,
            l_param: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: *mut core::ffi::c_void, lpdw_process_id: *mut u32)
            -> u32;
        fn IsWindowVisible(hwnd: *mut core::ffi::c_void) -> i32;
    }

    struct SearchState {
        pid: u32,
        found: bool,
    }

    unsafe extern "system" fn enum_cb(hwnd: *mut core::ffi::c_void, l_param: isize) -> i32 {
        let state = &mut *(l_param as *mut SearchState);
        let mut win_pid: u32 = 0;
        let _ = GetWindowThreadProcessId(hwnd, &mut win_pid);
        if win_pid == state.pid && IsWindowVisible(hwnd) != 0 {
            state.found = true;
            return 0; // stop enumerating
        }
        1
    }

    let mut state = SearchState {
        pid: target_pid,
        found: false,
    };
    unsafe {
        let _ = EnumWindows(enum_cb, &mut state as *mut SearchState as isize);
    }
    state.found
}

fn wait_for_game_init(child: &mut std::process::Child, hold_secs: u64) {
    if hold_secs > 0 {
        std::thread::sleep(std::time::Duration::from_secs(hold_secs));
        return;
    }
    #[cfg(windows)]
    {
        let pid = child.id();
        let start = std::time::Instant::now();
        let max_wait = std::time::Duration::from_secs(15);
        while start.elapsed() < max_wait {
            if let Ok(Some(_)) = child.try_wait() {
                return;
            }
            if has_visible_window(pid) {
                println!("game.bin window detected; waiting 9s for intro + account load...");
                std::thread::sleep(std::time::Duration::from_secs(9));
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        println!("Timed out waiting for game.bin window; releasing launch lock.");
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        std::thread::sleep(std::time::Duration::from_millis(3500));
    }
}

#[cfg(windows)]
fn create_group_shortcut(
    game_dir: &std::path::Path,
    name: &str,
    profiles_csv: &str,
    delay: u64,
    auto_close: bool,
) -> Result<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe_path = std::env::current_exe().context("Cannot determine akos.exe path.")?;
    let exe_dir = exe_path
        .parent()
        .context("Cannot determine akos.exe directory.")?;
    let icon_path = format!("{},0", game_dir.join("game.bin").display());
    let mut args = format!("launch-group --profiles \"{profiles_csv}\"");
    if delay > 0 {
        args.push_str(&format!(" --delay {delay}"));
    }
    if !auto_close {
        args.push_str(" --keep-open");
    }
    args.push_str(" --pause-on-error");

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
$sc.Description = "Launch Aura Kingdom Group (" + $env:AKOS_LNK_NAME + ")"
$sc.Save()
Write-Output $lnkPath
"#;
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .env("AKOS_LNK_NAME", name)
        .env("AKOS_LNK_TARGET", &exe_path)
        .env("AKOS_LNK_ARGS", &args)
        .env("AKOS_LNK_WORKDIR", exe_dir)
        .env("AKOS_LNK_ICON", &icon_path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .context("Failed to create group shortcut")?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        anyhow::bail!("Failed to create group shortcut: {}", stderr.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(not(windows))]
fn create_group_shortcut(
    _game_dir: &std::path::Path,
    _name: &str,
    _profiles_csv: &str,
    _delay: u64,
    _auto_close: bool,
) -> Result<String> {
    anyhow::bail!("Desktop shortcuts are only supported on Windows.")
}

#[cfg(windows)]
struct LaunchLock(*mut core::ffi::c_void);

#[cfg(windows)]
impl LaunchLock {
    fn acquire() -> Option<Self> {
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateMutexW(
                lp_mutex_attributes: *const core::ffi::c_void,
                b_initial_owner: i32,
                lp_name: *const u16,
            ) -> *mut core::ffi::c_void;
            fn WaitForSingleObject(h_handle: *mut core::ffi::c_void, dw_milliseconds: u32) -> u32;
        }
        const INFINITE: u32 = 0xFFFF_FFFF;
        const WAIT_OBJECT_0: u32 = 0x0000_0000;
        const WAIT_ABANDONED: u32 = 0x0000_0080;

        let name: Vec<u16> = "Local\\AkosLauncher_LaunchLock\0".encode_utf16().collect();
        unsafe {
            let h = CreateMutexW(core::ptr::null(), 0, name.as_ptr());
            if h.is_null() {
                return None;
            }
            let wait = WaitForSingleObject(h, INFINITE);
            if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
                Some(Self(h))
            } else {
                #[link(name = "kernel32")]
                extern "system" {
                    fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
                }
                let _ = CloseHandle(h);
                None
            }
        }
    }
}

#[cfg(windows)]
impl Drop for LaunchLock {
    fn drop(&mut self) {
        #[link(name = "kernel32")]
        extern "system" {
            fn ReleaseMutex(h_mutex: *mut core::ffi::c_void) -> i32;
            fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
        }
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(not(windows))]
struct LaunchLock;

#[cfg(not(windows))]
impl LaunchLock {
    fn acquire() -> Option<Self> {
        Some(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_lock_acquires_and_drops() {
        let lock = LaunchLock::acquire();
        assert!(lock.is_some());
        drop(lock);
    }

    #[test]
    fn parse_profile_list_trims_and_rejects_empty() {
        assert_eq!(
            parse_profile_list(" Main , Alt1 ,, Alt2 ").unwrap(),
            vec!["Main", "Alt1", "Alt2"]
        );
        assert!(parse_profile_list(" , , ").is_err());
    }
}

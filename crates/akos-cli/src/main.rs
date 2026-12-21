use akos_core::{accounts, compact, default_state_dir, net, update, verify, Event};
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
    },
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
    let pause_on_error = matches!(cli.cmd, Cmd::Launch { pause_on_error: true, .. });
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
        Cmd::Launch { profile, host, from, keep_open, dry_run, .. } => {
            let game = akos_core::resolve_game_dir(cli.game.as_deref(), &state)
                .map_err(|e| anyhow::anyhow!(e))?;
            if let Some(ref name) = profile {
                let profiles = accounts::list(&state, &game)?;
                if !profiles.iter().any(|p| p.name.eq_ignore_ascii_case(name)) {
                    anyhow::bail!("Account profile '{name}' not found.");
                }
            }
            let cfg = update::Config {
                game: game.clone(),
                state: state.clone(),
                threads: if cli.threads == 0 { 6 } else { cli.threads },
                check_running: true,
            };
            let src: Box<dyn net::Source> = match from {
                Some(d) => Box::new(net::DirSource(d)),
                None => Box::new(net::Http::new(&host)),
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
            if let Some(ref name) = profile {
                let loc = accounts::read_client_locate(&game);
                let _lock = LaunchLock::acquire();
                accounts::select(&state, &game, name, loc.as_deref())?;
                println!("Account profile switched to \"{name}\".");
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
                // Hold the cross-process lock briefly so rapid multi-shortcut launches
                // do not overwrite res\Account.ini before this game.bin reads it.
                std::thread::sleep(std::time::Duration::from_millis(3500));
            } else {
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
    }
    Ok(())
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
}

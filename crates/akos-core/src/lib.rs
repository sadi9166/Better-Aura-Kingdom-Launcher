//! akos-core: everything the launcher knows about the Aura Kingdom (X-Legend) client format
//! and patch protocol. No UI, no global state: callers pass a `Config` and an event `Sink`.

pub mod accounts;
pub mod compact;
pub mod idx;
pub mod inflate;
pub mod ini;
pub mod io;
pub mod net;
pub mod news;
pub mod package;
pub mod proc;
pub mod self_update;
pub mod server;
pub mod theme;
pub mod tweaks;
pub mod update;
pub mod verify;

use std::io::Read;
use std::path::{Path, PathBuf};

/// Progress reported by long operations.
#[derive(Debug, Clone)]
pub enum Event<'a> {
    /// A new phase started (shown as the status line).
    Stage(&'a str),
    /// Work done / total for the current phase.
    Progress { done: usize, total: usize },
    /// A file currently being processed (best effort, throttled).
    File(&'a str),
    /// Informational message.
    Note(&'a str),
    /// One item failed (the operation continues).
    Failed { path: &'a str, why: &'a str },
}

/// Receiver of events. Must be callable from worker threads.
pub type Sink<'a> = &'a (dyn for<'e> Fn(Event<'e>) + Sync);

/// A sink that ignores everything.
pub fn silent(_: Event<'_>) {}

/// Where launcher state (backups, staging, repair list, config) lives.
pub fn default_state_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(d) => PathBuf::from(d).join("AkosLauncher"),
        None => PathBuf::from("akos-state"),
    }
}

/// Validates that `dir` is an Official Aura Kingdom client folder containing `game.bin`,
/// `pkg/pkg.sp`, and a `PackVer01` `pkg/pkg.idx`.
pub fn validate_game_dir(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("Folder does not exist: {}", dir.display()));
    }
    if let Some(kind) = server::detect_client(dir) {
        if kind != server::ClientKind::Akos {
            return Err(format!(
                "Detected {} client folder. This version currently supports Aura Kingdom Global (AKOS) only.",
                kind.display_name()
            ));
        }
    }
    let idx_path = dir.join("pkg").join("pkg.idx");
    if !idx_path.exists() && dir.join("pkg.idx").exists() {
        return Err(
            "That looks like the pkg subfolder. Select the parent game folder containing game.bin and pkg/.".into(),
        );
    }
    if !idx_path.is_file() {
        return Err("Missing pkg/pkg.idx in the selected folder.".into());
    }
    let mut header = [0u8; idx::HEADER];
    let mut file = std::fs::File::open(&idx_path)
        .map_err(|e| format!("Cannot read pkg/pkg.idx: {e}"))?;
    let n = file
        .read(&mut header)
        .map_err(|e| format!("Cannot read pkg/pkg.idx header: {e}"))?;
    if !idx::has_magic(&header[..n]) {
        return Err("pkg/pkg.idx is not a valid PackVer01 index.".into());
    }
    if !dir.join("pkg").join("pkg.sp").is_file() {
        return Err("Missing pkg/pkg.sp in the selected folder.".into());
    }
    if !dir.join("game.bin").is_file() {
        return Err("Missing game.bin in the selected folder.".into());
    }
    Ok(())
}

/// Resolves the game directory using precedence:
/// 1. Explicit path passed by caller (validated strictly)
/// 2. Folder containing the running executable
/// 3. `AKOS_GAME_DIR` environment variable
/// 4. Path saved in `<state>/game_dir.txt`
pub fn resolve_game_dir(explicit: Option<&Path>, state: &Path) -> Result<PathBuf, String> {
    if let Some(d) = explicit {
        validate_game_dir(d)?;
        return Ok(d.to_path_buf());
    }
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
        if validate_game_dir(&exe_dir).is_ok() {
            return Ok(exe_dir);
        }
    }
    if let Some(env_dir) = std::env::var_os("AKOS_GAME_DIR").map(PathBuf::from) {
        if validate_game_dir(&env_dir).is_ok() {
            return Ok(env_dir);
        }
    }
    let saved_file = state.join("game_dir.txt");
    if let Ok(text) = std::fs::read_to_string(&saved_file) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            let d = PathBuf::from(trimmed);
            if validate_game_dir(&d).is_ok() {
                return Ok(d);
            }
        }
    }
    Err(format!(
        "Game folder not found. Select your official Aura Kingdom client folder (containing game.bin and pkg\\) or configure {}.",
        saved_file.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("akos_core_{name}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn valid_header() -> Vec<u8> {
        let mut h = vec![0u8; idx::HEADER];
        h[260..269].copy_from_slice(b"PackVer01");
        h
    }

    #[test]
    fn validate_game_dir_cases() {
        let d = temp_dir("valid");
        fs::create_dir_all(d.join("pkg")).unwrap();
        fs::write(d.join("pkg/pkg.idx"), valid_header()).unwrap();
        fs::write(d.join("pkg/pkg.sp"), [0u8; 12]).unwrap();
        fs::write(d.join("game.bin"), b"").unwrap();
        assert!(validate_game_dir(&d).is_ok());

        // Missing game.bin
        fs::remove_file(d.join("game.bin")).unwrap();
        assert!(validate_game_dir(&d).unwrap_err().contains("game.bin"));

        // pkg/ subfolder mistake
        let sub = d.join("pkg");
        let err = validate_game_dir(&sub).unwrap_err();
        assert!(err.contains("pkg subfolder"), "unexpected error: {err}");

        // Bad magic
        fs::write(d.join("game.bin"), b"").unwrap();
        fs::write(d.join("pkg/pkg.idx"), vec![0u8; idx::HEADER]).unwrap();
        assert!(validate_game_dir(&d).unwrap_err().contains("PackVer01"));

        let _ = fs::remove_dir_all(&d);
    }
}

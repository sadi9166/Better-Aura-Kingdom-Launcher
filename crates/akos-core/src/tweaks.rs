//! Non-invasive client stutter tweaks and optional `Better-Aura-Kingdom-Client-Fix` integration.

use crate::self_update::{parse_sha256sums, sha256_file};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

/// Synchronous hot-path log files that cause micro-stutters when writable.
/// Never touch `CEGUI.log`, `main.log`, or create `route_msg.log`.
pub const STUTTER_LOGS: [&str; 3] = ["error.log", "UI.log", "LoadFail.log"];

pub const CLIENT_FIX_REPO_URL: &str = "https://github.com/sadi9166/Better-Aura-Kingdom-Client-Fix";
pub const CLIENT_FIX_RELEASES_API: &str =
    "https://api.github.com/repos/sadi9166/Better-Aura-Kingdom-Client-Fix/releases/latest";

const CLIENT_FIX_DLL: &str = "version.dll";
const CLIENT_FIX_INI: &str = "ak-fix.ini";
const CLIENT_FIX_LOG: &str = "ak-fix.log";
const CHECKSUMS_ASSET: &str = "SHA256SUMS.txt";
const CLIENT_FIX_STATE_FILE: &str = "client_fix_state.json";
const GLOBAL_TWEAKS_FILE: &str = "global_tweaks.txt";
const LAUNCHER_PREFS_FILE: &str = "launcher_prefs.txt";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AkFixConfig {
    pub preserve_refresh_rate: bool,
    pub block_working_set_trim: bool,
    pub block_error_logs: bool,
    pub per_monitor_dpi_aware: bool,
    pub debug_log: bool,
}

impl Default for AkFixConfig {
    fn default() -> Self {
        Self {
            preserve_refresh_rate: true,
            block_working_set_trim: true,
            block_error_logs: true,
            per_monitor_dpi_aware: true,
            debug_log: false,
        }
    }
}

/// Enables or disables `FILE_ATTRIBUTE_READONLY` on `error.log`, `UI.log`, and `LoadFail.log`.
/// When enabling, missing files are created empty (0 bytes) and writable files are truncated.
/// Never touches `CEGUI.log`, `main.log`, or creates `route_msg.log`.
pub fn set_logs_readonly(game_dir: &Path, enable: bool) -> Result<(), String> {
    for name in STUTTER_LOGS {
        let path = game_dir.join(name);
        if enable {
            if !path.exists() {
                fs::File::create(&path)
                    .map_err(|e| format!("cannot create {name}: {e}"))?;
            } else if let Ok(meta) = fs::metadata(&path) {
                if !meta.permissions().readonly() {
                    let _ = fs::File::create(&path);
                }
            }
            let mut perms = fs::metadata(&path)
                .map_err(|e| format!("cannot stat {name}: {e}"))?
                .permissions();
            if !perms.readonly() {
                perms.set_readonly(true);
                fs::set_permissions(&path, perms)
                    .map_err(|e| format!("cannot set read-only on {name}: {e}"))?;
            }
        } else if path.exists() {
            let mut perms = fs::metadata(&path)
                .map_err(|e| format!("cannot stat {name}: {e}"))?
                .permissions();
            if perms.readonly() {
                perms.set_readonly(false);
                fs::set_permissions(&path, perms)
                    .map_err(|e| format!("cannot clear read-only on {name}: {e}"))?;
            }
        }
    }
    Ok(())
}

/// Returns `true` iff all 3 stutter log files exist and are marked read-only.
pub fn logs_readonly_active(game_dir: &Path) -> bool {
    STUTTER_LOGS.iter().all(|name| {
        fs::metadata(game_dir.join(name))
            .is_ok_and(|m| m.is_file() && m.permissions().readonly())
    })
}

/// Checks `<state>/launcher_prefs.txt` for `read_only_logs=true` and re-enforces
/// read-only stutter logs if enabled.
pub fn enforce_readonly_logs_if_enabled(state: &Path, game_dir: &Path) {
    let Ok(text) = fs::read_to_string(state.join(LAUNCHER_PREFS_FILE)) else {
        return;
    };
    let enabled = text.lines().any(|line| {
        let Some((k, v)) = line.split_once('=') else {
            return false;
        };
        k.trim() == "read_only_logs"
            && matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
    });
    if enabled {
        let _ = set_logs_readonly(game_dir, true);
    }
}

/// Loads saved global `client.ini` tweaks from `<state>/global_tweaks.txt`.
/// Each line is formatted as `Section\tKey\tValue`.
pub fn load_global_tweaks(state: &Path) -> Vec<(String, String, String)> {
    let Ok(text) = fs::read_to_string(state.join(GLOBAL_TWEAKS_FILE)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for raw in text.lines() {
        let mut parts = raw.splitn(3, '\t');
        let (Some(sec), Some(key), Some(val)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (sec, key, val) = (sec.trim(), key.trim(), val.trim());
        if !sec.is_empty() && !key.is_empty() && !val.is_empty() {
            out.push((sec.to_string(), key.to_string(), val.to_string()));
        }
    }
    out
}

/// Saves or updates multiple global `client.ini` tweaks atomically in `<state>/global_tweaks.txt`.
pub fn set_global_tweaks_batch(state: &Path, entries: &[(&str, &str, &str)]) -> Result<(), String> {
    let mut items = load_global_tweaks(state);
    for &(sec, key, val) in entries {
        if let Some(existing) = items
            .iter_mut()
            .find(|(s, k, _)| s.eq_ignore_ascii_case(sec) && k == key)
        {
            existing.0 = sec.to_string();
            existing.2 = val.to_string();
        } else {
            items.push((sec.to_string(), key.to_string(), val.to_string()));
        }
    }
    fs::create_dir_all(state).map_err(|e| format!("cannot create state dir: {e}"))?;
    let mut body = String::new();
    for (s, k, v) in items {
        body.push_str(&s);
        body.push('\t');
        body.push_str(&k);
        body.push('\t');
        body.push_str(&v);
        body.push('\n');
    }
    let tmp = state.join(format!("{GLOBAL_TWEAKS_FILE}.tmp"));
    let dst = state.join(GLOBAL_TWEAKS_FILE);
    fs::write(&tmp, body.as_bytes()).map_err(|e| format!("cannot write {GLOBAL_TWEAKS_FILE}: {e}"))?;
    fs::rename(&tmp, &dst).map_err(|e| format!("cannot save {GLOBAL_TWEAKS_FILE}: {e}"))?;
    Ok(())
}

/// Saves or updates a single global `client.ini` tweak.
pub fn set_global_tweak(state: &Path, section: &str, key: &str, value: &str) -> Result<(), String> {
    set_global_tweaks_batch(state, &[(section, key, value)])
}

/// Overlays all saved global tweaks onto `<game_dir>/client.ini` (if both exist).
pub fn apply_global_tweaks(state: &Path, game_dir: &Path) -> Result<usize, String> {
    let items = load_global_tweaks(state);
    let ini_path = game_dir.join("client.ini");
    if items.is_empty() || !ini_path.is_file() {
        return Ok(0);
    }
    let refs: Vec<(&str, &str, &str)> = items
        .iter()
        .map(|(s, k, v)| (s.as_str(), k.as_str(), v.as_str()))
        .collect();
    crate::ini::upsert_in_sections(&ini_path, &refs)
}

pub fn is_client_fix_installed(game_dir: &Path) -> bool {
    game_dir.join(CLIENT_FIX_DLL).is_file()
}

pub fn load_ak_fix_ini(game_dir: &Path) -> AkFixConfig {
    let mut cfg = AkFixConfig::default();
    let Ok(text) = fs::read_to_string(game_dir.join(CLIENT_FIX_INI)) else {
        return cfg;
    };
    let mut in_akfix = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_akfix = line[1..line.len() - 1].trim().eq_ignore_ascii_case("AKFix");
            continue;
        }
        if !in_akfix {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let enabled = v.trim() != "0";
        match k.trim() {
            "PreserveRefreshRate" => cfg.preserve_refresh_rate = enabled,
            "BlockWorkingSetTrim" => cfg.block_working_set_trim = enabled,
            "BlockErrorLogs" => cfg.block_error_logs = enabled,
            "PerMonitorDpiAware" => cfg.per_monitor_dpi_aware = enabled,
            "DebugLog" => cfg.debug_log = enabled,
            _ => {}
        }
    }
    cfg
}

pub fn save_ak_fix_ini(game_dir: &Path, cfg: &AkFixConfig) -> Result<(), String> {
    let b = |v: bool| if v { 1 } else { 0 };
    let body = format!(
        "[AKFix]\r\n\
; Optional configuration for Better-Aura-Kingdom-Client-Fix (version.dll).\r\n\
PreserveRefreshRate={}\r\n\
BlockWorkingSetTrim={}\r\n\
BlockErrorLogs={}\r\n\
PerMonitorDpiAware={}\r\n\
DebugLog={}\r\n",
        b(cfg.preserve_refresh_rate),
        b(cfg.block_working_set_trim),
        b(cfg.block_error_logs),
        b(cfg.per_monitor_dpi_aware),
        b(cfg.debug_log),
    );
    let tmp = game_dir.join("ak-fix.ini.tmp");
    let dst = game_dir.join(CLIENT_FIX_INI);
    fs::write(&tmp, body.as_bytes()).map_err(|e| format!("cannot write ak-fix.ini: {e}"))?;
    fs::rename(&tmp, &dst).map_err(|e| format!("cannot save ak-fix.ini: {e}"))?;
    Ok(())
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

fn download_to_file(agent: &ureq::Agent, url: &str, dest: &Path) -> Result<(), String> {
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("download failed ({url}): {e}"))?;
    let mut reader = resp.into_reader();
    let mut file = fs::File::create(dest)
        .map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
    std::io::copy(&mut reader, &mut file)
        .map_err(|e| format!("write error on {}: {e}", dest.display()))?;
    file.flush()
        .map_err(|e| format!("flush error on {}: {e}", dest.display()))?;
    Ok(())
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientFixState {
    pub version: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientFixCheckResult {
    pub latest_tag: String,
    pub installed_version: Option<String>,
    pub up_to_date: bool,
}

pub fn load_client_fix_state(state: &Path) -> ClientFixState {
    let Ok(text) = fs::read_to_string(state.join(CLIENT_FIX_STATE_FILE)) else {
        return ClientFixState::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_client_fix_state(state: &Path, st: &ClientFixState) -> Result<(), String> {
    fs::create_dir_all(state).map_err(|e| format!("cannot create state dir: {e}"))?;
    let json = serde_json::to_string_pretty(st)
        .map_err(|e| format!("cannot serialize client fix state: {e}"))?;
    let tmp = state.join(format!("{CLIENT_FIX_STATE_FILE}.tmp"));
    let dst = state.join(CLIENT_FIX_STATE_FILE);
    fs::write(&tmp, json.as_bytes()).map_err(|e| format!("cannot write {CLIENT_FIX_STATE_FILE}: {e}"))?;
    fs::rename(&tmp, &dst).map_err(|e| format!("cannot save {CLIENT_FIX_STATE_FILE}: {e}"))?;
    Ok(())
}

pub fn clear_client_fix_state(state: &Path) {
    let _ = fs::remove_file(state.join(CLIENT_FIX_STATE_FILE));
}

/// Checks GitHub Releases for `Better-Aura-Kingdom-Client-Fix` by fetching only
/// `releases/latest` + `SHA256SUMS.txt` and comparing against the local `version.dll` SHA-256.
pub fn check_client_fix_update(state: &Path, game_dir: &Path) -> Result<ClientFixCheckResult, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(15))
        .user_agent("AkosLauncher/2.3")
        .build();

    let resp = agent
        .get(CLIENT_FIX_RELEASES_API)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Failed to check Client Fix releases: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Failed to read GitHub release response: {e}"))?;
    let release: GhRelease = serde_json::from_str(&body)
        .map_err(|e| format!("Invalid GitHub release response: {e}"))?;

    let sums_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(CHECKSUMS_ASSET))
        .map(|a| a.browser_download_url.clone())
        .ok_or_else(|| "Latest Client Fix release is missing SHA256SUMS.txt.".to_string())?;
    let sums_text = agent
        .get(&sums_url)
        .call()
        .map_err(|e| format!("Failed to download SHA256SUMS.txt: {e}"))?
        .into_string()
        .map_err(|e| format!("Failed to read SHA256SUMS.txt: {e}"))?;
    let sums = parse_sha256sums(&sums_text);
    let expected_dll = sums
        .get(&CLIENT_FIX_DLL.to_ascii_lowercase())
        .ok_or_else(|| "SHA256SUMS.txt does not contain a checksum for version.dll.".to_string())?;

    let dll_path = game_dir.join(CLIENT_FIX_DLL);
    if dll_path.is_file() {
        let local_hash = sha256_file(&dll_path)
            .map_err(|e| format!("Failed to hash local version.dll: {e:#}"))?;
        if local_hash.eq_ignore_ascii_case(expected_dll) {
            let _ = save_client_fix_state(
                state,
                &ClientFixState {
                    version: Some(release.tag_name.clone()),
                    sha256: Some(local_hash),
                },
            );
            return Ok(ClientFixCheckResult {
                latest_tag: release.tag_name.clone(),
                installed_version: Some(release.tag_name),
                up_to_date: true,
            });
        }
    }

    Ok(ClientFixCheckResult {
        latest_tag: release.tag_name,
        installed_version: load_client_fix_state(state).version,
        up_to_date: false,
    })
}

/// Downloads and SHA-256 verifies the latest `Better-Aura-Kingdom-Client-Fix` release
/// into `game_dir`. Preserves an existing `ak-fix.ini` on update.
pub fn install_client_fix(state: &Path, game_dir: &Path) -> Result<String, String> {
    if crate::proc::running() {
        return Err("Close the game and official launcher before installing Client Fix.".into());
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .user_agent("AkosLauncher/2.2")
        .build();

    let resp = agent
        .get(CLIENT_FIX_RELEASES_API)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Failed to check Client Fix releases: {e}"))?;
    let body = resp
        .into_string()
        .map_err(|e| format!("Failed to read GitHub release response: {e}"))?;
    let release: GhRelease = serde_json::from_str(&body)
        .map_err(|e| format!("Invalid GitHub release response: {e}"))?;

    let find_asset = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .map(|a| a.browser_download_url.clone())
    };
    let dll_url = find_asset(CLIENT_FIX_DLL)
        .ok_or_else(|| "Latest Client Fix release is missing version.dll.".to_string())?;
    let sums_url = find_asset(CHECKSUMS_ASSET)
        .ok_or_else(|| "Latest Client Fix release is missing SHA256SUMS.txt.".to_string())?;
    let ini_url = find_asset(CLIENT_FIX_INI);

    let sums_text = agent
        .get(&sums_url)
        .call()
        .map_err(|e| format!("Failed to download SHA256SUMS.txt: {e}"))?
        .into_string()
        .map_err(|e| format!("Failed to read SHA256SUMS.txt: {e}"))?;
    let sums = parse_sha256sums(&sums_text);
    let expected_dll = sums
        .get(&CLIENT_FIX_DLL.to_ascii_lowercase())
        .ok_or_else(|| "SHA256SUMS.txt does not contain a checksum for version.dll.".to_string())?;

    let dll_tmp = game_dir.join("version.dll.tmp");
    download_to_file(&agent, &dll_url, &dll_tmp)?;
    let actual_dll = match sha256_file(&dll_tmp) {
        Ok(h) => h,
        Err(e) => {
            let _ = fs::remove_file(&dll_tmp);
            return Err(format!("Failed to hash version.dll: {e:#}"));
        }
    };
    if actual_dll != *expected_dll {
        let _ = fs::remove_file(&dll_tmp);
        return Err(format!(
            "SHA-256 mismatch for version.dll (expected {expected_dll}, got {actual_dll})."
        ));
    }
    fs::rename(&dll_tmp, game_dir.join(CLIENT_FIX_DLL))
        .map_err(|e| format!("Failed to install version.dll: {e}"))?;

    let _ = save_client_fix_state(
        state,
        &ClientFixState {
            version: Some(release.tag_name.clone()),
            sha256: Some(actual_dll),
        },
    );

    let ini_dst = game_dir.join(CLIENT_FIX_INI);
    if !ini_dst.exists() {
        if let Some(url) = ini_url {
            let ini_tmp = game_dir.join("ak-fix.ini.tmp");
            if download_to_file(&agent, &url, &ini_tmp).is_ok() {
                let ok = match sums.get(&CLIENT_FIX_INI.to_ascii_lowercase()) {
                    Some(expected) => sha256_file(&ini_tmp).is_ok_and(|h| h == *expected),
                    None => true,
                };
                if ok {
                    let _ = fs::rename(&ini_tmp, &ini_dst);
                } else {
                    let _ = fs::remove_file(&ini_tmp);
                }
            }
        }
    }

    Ok(release.tag_name)
}

/// Removes `version.dll` (and `ak-fix.ini` / `ak-fix.log` if present) from `game_dir`.
pub fn uninstall_client_fix(state: &Path, game_dir: &Path) -> Result<(), String> {
    if crate::proc::running() {
        return Err("Close the game and official launcher before uninstalling Client Fix.".into());
    }
    for name in [CLIENT_FIX_DLL, CLIENT_FIX_INI, CLIENT_FIX_LOG] {
        let path = game_dir.join(name);
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("cannot remove {name}: {e}"))?;
        }
    }
    clear_client_fix_state(state);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_game(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!("akos_tweaks_{tag}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn readonly_logs_toggle_and_guardrails() {
        let game = temp_game("logs");
        // Seed existing non-empty error.log and a CEGUI.log we must not touch.
        fs::write(game.join("error.log"), b"some old error").unwrap();
        fs::write(game.join("CEGUI.log"), b"cegui").unwrap();

        assert!(!logs_readonly_active(&game));
        set_logs_readonly(&game, true).unwrap();
        assert!(logs_readonly_active(&game));

        for name in STUTTER_LOGS {
            let p = game.join(name);
            assert!(p.is_file());
            assert_eq!(fs::metadata(&p).unwrap().len(), 0);
            assert!(fs::metadata(&p).unwrap().permissions().readonly());
        }
        // Guardrails: CEGUI.log stays writable, route_msg.log is never created.
        assert!(!fs::metadata(game.join("CEGUI.log")).unwrap().permissions().readonly());
        assert!(!game.join("route_msg.log").exists());

        set_logs_readonly(&game, false).unwrap();
        assert!(!logs_readonly_active(&game));
        for name in STUTTER_LOGS {
            assert!(!fs::metadata(game.join(name)).unwrap().permissions().readonly());
        }

        let _ = fs::remove_dir_all(&game);
    }

    #[test]
    fn ak_fix_ini_roundtrip_and_defaults() {
        let game = temp_game("akfix");
        assert_eq!(load_ak_fix_ini(&game), AkFixConfig::default());

        let custom = AkFixConfig {
            preserve_refresh_rate: true,
            block_working_set_trim: false,
            block_error_logs: true,
            per_monitor_dpi_aware: false,
            debug_log: true,
        };
        save_ak_fix_ini(&game, &custom).unwrap();
        assert_eq!(load_ak_fix_ini(&game), custom);

        let _ = fs::remove_dir_all(&game);
    }

    #[test]
    fn global_tweaks_roundtrip_and_apply_overlay() {
        let root = temp_game("global_tweaks");
        let state = root.join("state");
        let game = root.join("game");
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&game).unwrap();
        fs::write(
            game.join("client.ini"),
            b"[Option]\r\nParticlesInstancing=0\r\n[Other]\r\nLocate=US\r\n",
        )
        .unwrap();

        assert!(load_global_tweaks(&state).is_empty());
        assert_eq!(apply_global_tweaks(&state, &game).unwrap(), 0);

        set_global_tweaks_batch(
            &state,
            &[
                ("Other", "ClearProcessWorking", "0"),
                ("Option", "ParticlesInstancing", "1"),
            ],
        )
        .unwrap();
        set_global_tweak(&state, "Option", "ParticlesInstancing", "1").unwrap();
        assert_eq!(load_global_tweaks(&state).len(), 2);

        let applied = apply_global_tweaks(&state, &game).unwrap();
        assert_eq!(applied, 2);
        let parsed = crate::ini::read(&game.join("client.ini")).unwrap();
        assert_eq!(parsed.get("ClearProcessWorking").map(String::as_str), Some("0"));
        assert_eq!(parsed.get("ParticlesInstancing").map(String::as_str), Some("1"));
        assert_eq!(parsed.get("Locate").map(String::as_str), Some("US"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn enforce_readonly_logs_reads_launcher_prefs() {
        let root = temp_game("enforce_ro");
        let state = root.join("state");
        let game = root.join("game");
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&game).unwrap();

        fs::write(state.join(LAUNCHER_PREFS_FILE), "read_only_logs=false\n").unwrap();
        enforce_readonly_logs_if_enabled(&state, &game);
        assert!(!logs_readonly_active(&game));

        fs::write(state.join(LAUNCHER_PREFS_FILE), "read_only_logs=true\n").unwrap();
        enforce_readonly_logs_if_enabled(&state, &game);
        assert!(logs_readonly_active(&game));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn client_fix_state_roundtrip() {
        let root = temp_game("cfix_state");
        assert_eq!(load_client_fix_state(&root), ClientFixState::default());

        let st = ClientFixState {
            version: Some("v1.0.0".to_string()),
            sha256: Some("abc123".to_string()),
        };
        save_client_fix_state(&root, &st).unwrap();
        assert_eq!(load_client_fix_state(&root), st);

        clear_client_fix_state(&root);
        assert_eq!(load_client_fix_state(&root), ClientFixState::default());

        let _ = fs::remove_dir_all(&root);
    }
}

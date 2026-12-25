//! Flat-pool Account Profile Switcher using opaque, raw-byte `res/Account.ini` snapshots.
//!
//! Snapshots live under `<state>/accounts/<profile>.ini` (outside the game folder, git, and
//! release zips). Switching copies raw bytes verbatim via `tmp -> rename` so scrambling, Big5
//! text, and `\r\n` line endings are never altered, and syncs `res/Account_<lang>.ini` when
//! `Locate` is known so the official launcher and language switching stay consistent.

use crate::update;
use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const META_FILE: &str = "meta.txt";
const ACTIVE_FILE: &str = "active.txt";
const RESERVED: [&str; 3] = ["meta", "active", "account"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileInfo {
    pub name: String,
    /// Non-blocking metadata hint recording the `Locate` value when last saved or selected.
    pub last_used_locate: Option<String>,
    /// True if this profile's raw bytes match the current `<game>/res/Account.ini`.
    pub is_active: bool,
    /// True if a companion `<profile>.client.ini` snapshot exists alongside this profile.
    pub has_client_ini: bool,
}

pub fn accounts_dir(state: &Path) -> PathBuf {
    state.join("accounts")
}

/// Validates a profile name for safe flat-file storage on Windows.
pub fn validate_name(name: &str) -> Result<String> {
    let t = name.trim();
    ensure!(!t.is_empty(), "Profile name cannot be empty.");
    ensure!(t.chars().count() <= 64, "Profile name must be 64 characters or fewer.");
    ensure!(!t.starts_with('.') && !t.ends_with('.'), "Profile name cannot start or end with a dot.");
    ensure!(
        !t.chars().any(|c| c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')),
        "Profile name contains invalid characters."
    );
    ensure!(
        !RESERVED.contains(&t.to_ascii_lowercase().as_str()),
        "Profile name '{t}' is reserved."
    );
    ensure!(
        !t.to_ascii_lowercase().ends_with(".client"),
        "Profile name cannot end with '.client'."
    );
    Ok(t.to_string())
}

fn profile_path(state: &Path, name: &str) -> PathBuf {
    accounts_dir(state).join(format!("{name}.ini"))
}

fn client_ini_profile_path(state: &Path, name: &str) -> PathBuf {
    accounts_dir(state).join(format!("{name}.client.ini"))
}

fn is_companion_client_ini(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().ends_with(".client.ini"))
}

fn meta_path(state: &Path) -> PathBuf {
    accounts_dir(state).join(META_FILE)
}

fn active_path(state: &Path) -> PathBuf {
    accounts_dir(state).join(ACTIVE_FILE)
}

fn normalize_locate(locate: Option<&str>) -> Option<String> {
    let s = locate?.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.to_ascii_uppercase())
    }
}

fn read_meta(state: &Path) -> BTreeMap<String, String> {
    let Ok(text) = fs::read_to_string(meta_path(state)) else {
        return BTreeMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let (k, v) = line.split_once('\t')?;
            let (k, v) = (k.trim(), v.trim());
            (!k.is_empty() && !v.is_empty()).then(|| (k.to_string(), v.to_ascii_uppercase()))
        })
        .collect()
}

fn write_meta(state: &Path, meta: &BTreeMap<String, String>) -> Result<()> {
    let mut out = String::new();
    for (k, v) in meta {
        out.push_str(k);
        out.push('\t');
        out.push_str(v);
        out.push('\n');
    }
    update::replace(&meta_path(state), out.as_bytes())
}

fn read_active_hint(state: &Path) -> Option<String> {
    fs::read_to_string(active_path(state))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn write_active_hint(state: &Path, name: &str) -> Result<()> {
    update::replace(&active_path(state), name.as_bytes())
}

/// Lists all saved profiles in the flat pool (never filtered or hidden by `Locate`).
pub fn list(state: &Path, game: &Path) -> Result<Vec<ProfileInfo>> {
    let dir = accounts_dir(state);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let meta = read_meta(state);
    let active_hint = read_active_hint(state);
    let current_bytes = fs::read(game.join("res/Account.ini")).ok().filter(|b| !b.is_empty());

    let mut names: Vec<(String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let path = entry?.path();
        if !path.is_file() || is_companion_client_ini(&path) {
            continue;
        }
        let is_ini = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("ini"));
        if !is_ini {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        names.push((stem.to_string(), path));
    }
    names.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));

    let mut matching: Vec<usize> = Vec::new();
    let mut profiles: Vec<ProfileInfo> = Vec::with_capacity(names.len());
    for (idx, (name, path)) in names.into_iter().enumerate() {
        if let Some(ref cur) = current_bytes {
            if fs::read(&path).is_ok_and(|b| &b == cur) {
                matching.push(idx);
            }
        }
        profiles.push(ProfileInfo {
            last_used_locate: meta.get(&name).cloned(),
            is_active: false,
            has_client_ini: client_ini_profile_path(state, &name).is_file(),
            name,
        });
    }

    if !matching.is_empty() {
        let chosen = active_hint
            .as_deref()
            .and_then(|hint| {
                matching
                    .iter()
                    .copied()
                    .find(|&i| profiles[i].name.eq_ignore_ascii_case(hint))
            })
            .unwrap_or(matching[0]);
        profiles[chosen].is_active = true;
    }

    Ok(profiles)
}

/// Snapshots the current `<game>/res/Account.ini` verbatim into `<state>/accounts/<name>.ini`.
pub fn save_current(state: &Path, game: &Path, name: &str, locate: Option<&str>) -> Result<ProfileInfo> {
    save_current_with_options(state, game, name, locate, false)
}

/// Snapshots `<game>/res/Account.ini` verbatim, and optionally saves `<game>/client.ini`
/// alongside it as `<state>/accounts/<name>.client.ini`.
pub fn save_current_with_options(
    state: &Path,
    game: &Path,
    name: &str,
    locate: Option<&str>,
    include_client_ini: bool,
) -> Result<ProfileInfo> {
    let clean = validate_name(name)?;
    let src = game.join("res/Account.ini");
    let bytes = fs::read(&src).map_err(|_| {
        anyhow::anyhow!("No saved account found in res/Account.ini. Log in with 'Remember Account' first.")
    })?;
    ensure!(
        !bytes.is_empty(),
        "No saved account found in res/Account.ini. Log in with 'Remember Account' first."
    );

    fs::create_dir_all(accounts_dir(state))?;
    update::replace(&profile_path(state, &clean), &bytes)?;

    let companion = client_ini_profile_path(state, &clean);
    if include_client_ini {
        let client_bytes = fs::read(game.join("client.ini"))
            .map_err(|_| anyhow::anyhow!("client.ini not found in game folder."))?;
        update::replace(&companion, &client_bytes)?;
    } else if companion.is_file() {
        let _ = fs::remove_file(&companion);
    }

    let mut meta = read_meta(state);
    let loc = normalize_locate(locate);
    if let Some(ref l) = loc {
        meta.insert(clean.clone(), l.clone());
        write_meta(state, &meta)?;
    }
    write_active_hint(state, &clean)?;

    Ok(ProfileInfo {
        last_used_locate: meta.get(&clean).cloned().or(loc),
        has_client_ini: include_client_ini,
        name: clean,
        is_active: true,
    })
}

/// Atomically swaps `<state>/accounts/<name>.ini` into `<game>/res/Account.ini` (and syncs
/// `<game>/res/Account_<lang>.ini` when `locate` is one of `US`/`DE`/`FR`/`ES`).
/// If a companion `<name>.client.ini` snapshot exists, it is also restored verbatim.
pub fn select(state: &Path, game: &Path, name: &str, locate: Option<&str>) -> Result<ProfileInfo> {
    let clean = validate_name(name)?;
    let src = profile_path(state, &clean);
    let bytes = fs::read(&src).with_context(|| format!("Account profile '{clean}' not found"))?;

    let res_dir = game.join("res");
    fs::create_dir_all(&res_dir)?;
    update::replace(&res_dir.join("Account.ini"), &bytes)?;

    let companion = client_ini_profile_path(state, &clean);
    let has_client_ini = companion.is_file();
    if has_client_ini {
        let client_bytes = fs::read(&companion)
            .with_context(|| format!("client.ini snapshot for '{clean}' could not be read"))?;
        update::replace(&game.join("client.ini"), &client_bytes)?;
    }

    let loc = normalize_locate(locate);
    if let Some(ref l) = loc {
        let lower = l.to_ascii_lowercase();
        if matches!(lower.as_str(), "us" | "de" | "fr" | "es") {
            update::replace(&res_dir.join(format!("Account_{lower}.ini")), &bytes)?;
        }
    }

    let mut meta = read_meta(state);
    if let Some(ref l) = loc {
        meta.insert(clean.clone(), l.clone());
        write_meta(state, &meta)?;
    }
    write_active_hint(state, &clean)?;

    Ok(ProfileInfo {
        last_used_locate: meta.get(&clean).cloned().or(loc),
        has_client_ini,
        name: clean,
        is_active: true,
    })
}

/// Renames a saved profile atomically and updates its metadata and active hint.
pub fn rename(state: &Path, old_name: &str, new_name: &str) -> Result<()> {
    let old = validate_name(old_name)?;
    let new = validate_name(new_name)?;
    let old_path = profile_path(state, &old);
    ensure!(old_path.is_file(), "Account profile '{old}' not found.");

    if old.eq_ignore_ascii_case(&new) && old == new {
        return Ok(());
    }
    let dir = accounts_dir(state);
    if !old.eq_ignore_ascii_case(&new) && dir.is_dir() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if !is_companion_client_ini(&path)
                && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ini"))
            {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if stem.eq_ignore_ascii_case(&new) {
                        bail!("Account profile '{new}' already exists.");
                    }
                }
            }
        }
    }

    fs::rename(&old_path, profile_path(state, &new))
        .with_context(|| format!("cannot rename '{old}' to '{new}'"))?;

    let old_client = client_ini_profile_path(state, &old);
    if old_client.is_file() {
        let _ = fs::rename(&old_client, client_ini_profile_path(state, &new));
    }

    let mut meta = read_meta(state);
    if let Some(v) = meta.remove(&old) {
        meta.insert(new.clone(), v);
        write_meta(state, &meta)?;
    }
    if read_active_hint(state).is_some_and(|h| h.eq_ignore_ascii_case(&old)) {
        write_active_hint(state, &new)?;
    }
    Ok(())
}

/// Reads the `Locate` value (uppercased) from `<game_dir>/client.ini` without altering Big5 bytes.
pub fn read_client_locate(game_dir: &Path) -> Option<String> {
    let raw = fs::read(game_dir.join("client.ini")).ok()?;
    let text = String::from_utf8_lossy(&raw);
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("//") || t.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            if k.trim() == "Locate" {
                let val = v.trim().to_ascii_uppercase();
                return (!val.is_empty()).then_some(val);
            }
        }
    }
    None
}

/// Deletes a saved profile from the flat pool and clears its metadata.
pub fn delete(state: &Path, name: &str) -> Result<()> {
    let clean = validate_name(name)?;
    let path = profile_path(state, &clean);
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!("Account profile '{clean}' not found."),
        Err(e) => return Err(e).with_context(|| format!("cannot delete '{clean}'")),
    }
    let mut meta = read_meta(state);
    if meta.remove(&clean).is_some() {
        write_meta(state, &meta)?;
    }
    let companion = client_ini_profile_path(state, &clean);
    if companion.is_file() {
        let _ = fs::remove_file(&companion);
    }
    if read_active_hint(state).is_some_and(|h| h.eq_ignore_ascii_case(&clean)) {
        let _ = fs::remove_file(active_path(state));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("akos_accounts_{tag}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(d.join("game/res")).unwrap();
        fs::create_dir_all(d.join("state")).unwrap();
        d
    }

    #[test]
    fn rejects_invalid_profile_names() {
        for bad in ["", "   ", "../bad", "a/b", r"a\b", "a:b", "meta", "ACTIVE", "Account", ".hidden", "trail."] {
            assert!(validate_name(bad).is_err(), "expected '{bad}' to be rejected");
        }
        assert!(validate_name("Main_1").is_ok());
        assert!(validate_name("Alt 2 (DPS)").is_ok());
    }

    #[test]
    fn verbatim_bytes_and_flat_pool_switching() {
        let root = temp_root("swap");
        let (game, state) = (root.join("game"), root.join("state"));
        let res = game.join("res");

        let main_bytes: &[u8] = b"[Account]\r\nUser=\xa4\xa4\xa4\xe5\r\nBlob=\x00\xff\x01\x7f\r\n";
        let alt_bytes: &[u8] = b"[Account]\r\nUser=alt1\r\nBlob=\xfe\x00\x02\r\n";

        fs::write(res.join("Account.ini"), main_bytes).unwrap();
        save_current(&state, &game, "Main", Some("US")).unwrap();

        fs::write(res.join("Account.ini"), alt_bytes).unwrap();
        save_current(&state, &game, "Alt1", Some("FR")).unwrap();

        // Non-blocking Locate metadata: listing under DE still returns both profiles.
        let listed = list(&state, &game).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "Alt1");
        assert!(listed[0].is_active);
        assert_eq!(listed[0].last_used_locate.as_deref(), Some("FR"));
        assert_eq!(listed[1].name, "Main");
        assert!(!listed[1].is_active);
        assert_eq!(listed[1].last_used_locate.as_deref(), Some("US"));

        // Switch back to Main while Locate is FR -> preserves raw bytes and syncs Account_fr.ini.
        select(&state, &game, "Main", Some("FR")).unwrap();
        assert_eq!(fs::read(res.join("Account.ini")).unwrap(), main_bytes);
        assert_eq!(fs::read(res.join("Account_fr.ini")).unwrap(), main_bytes);

        let listed2 = list(&state, &game).unwrap();
        assert!(listed2.iter().find(|p| p.name == "Main").unwrap().is_active);
        assert_eq!(
            listed2.iter().find(|p| p.name == "Main").unwrap().last_used_locate.as_deref(),
            Some("FR")
        );

        // Rename & delete.
        rename(&state, "Main", "Primary").unwrap();
        let listed3 = list(&state, &game).unwrap();
        assert!(listed3.iter().find(|p| p.name == "Primary").unwrap().is_active);
        assert!(!listed3.iter().any(|p| p.name == "Main"));

        delete(&state, "Alt1").unwrap();
        let listed4 = list(&state, &game).unwrap();
        assert_eq!(listed4.len(), 1);
        assert_eq!(listed4[0].name, "Primary");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn save_current_rejects_missing_or_empty_account_ini() {
        let root = temp_root("empty");
        let (game, state) = (root.join("game"), root.join("state"));
        assert!(save_current(&state, &game, "Main", Some("US")).is_err());
        fs::write(game.join("res/Account.ini"), b"").unwrap();
        assert!(save_current(&state, &game, "Main", Some("US")).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_locate_from_big5_client_ini() {
        let root = temp_root("locate");
        let game = root.join("game");
        let raw: &[u8] = b"[Other]\r\n// \xa4\xa4\xa4\xe5 Locate=FR\r\nLocate=us\r\n";
        fs::write(game.join("client.ini"), raw).unwrap();
        assert_eq!(read_client_locate(&game).as_deref(), Some("US"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn saves_restores_renames_and_deletes_companion_client_ini() {
        let root = temp_root("companion");
        let (game, state) = (root.join("game"), root.join("state"));
        let res = game.join("res");

        let main_acct = b"[Account]\r\nUser=main\r\n";
        let alt_acct = b"[Account]\r\nUser=alt\r\n";
        let main_cfg = b"[Option]\r\nScreenWidth=1920\r\nScreenHeight=1080\r\n";
        let alt_cfg = b"[Option]\r\nScreenWidth=1280\r\nScreenHeight=720\r\n";

        fs::write(res.join("Account.ini"), main_acct).unwrap();
        fs::write(game.join("client.ini"), main_cfg).unwrap();
        let p_main = save_current_with_options(&state, &game, "Main", Some("US"), true).unwrap();
        assert!(p_main.has_client_ini);

        fs::write(res.join("Account.ini"), alt_acct).unwrap();
        fs::write(game.join("client.ini"), alt_cfg).unwrap();
        let p_alt = save_current_with_options(&state, &game, "Alt", Some("US"), false).unwrap();
        assert!(!p_alt.has_client_ini);

        // Companion .client.ini must never appear as its own profile.
        let listed = list(&state, &game).unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().find(|p| p.name == "Main").unwrap().has_client_ini);
        assert!(!listed.iter().find(|p| p.name == "Alt").unwrap().has_client_ini);

        // Selecting Main restores main_cfg verbatim.
        select(&state, &game, "Main", Some("US")).unwrap();
        assert_eq!(fs::read(game.join("client.ini")).unwrap(), main_cfg);

        // Selecting Alt (no companion) leaves current client.ini untouched.
        fs::write(game.join("client.ini"), alt_cfg).unwrap();
        select(&state, &game, "Alt", Some("US")).unwrap();
        assert_eq!(fs::read(game.join("client.ini")).unwrap(), alt_cfg);

        // Rename carries over companion .client.ini.
        rename(&state, "Main", "Primary").unwrap();
        assert!(client_ini_profile_path(&state, "Primary").is_file());
        assert!(!client_ini_profile_path(&state, "Main").is_file());

        // Delete cleans up companion .client.ini.
        delete(&state, "Primary").unwrap();
        assert!(!client_ini_profile_path(&state, "Primary").is_file());

        let _ = fs::remove_dir_all(&root);
    }
}

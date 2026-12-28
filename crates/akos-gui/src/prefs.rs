//! Lightweight launcher preferences stored in `%LOCALAPPDATA%\AkosLauncher\launcher_prefs.txt`.

use std::path::Path;

const PREFS_FILE: &str = "launcher_prefs.txt";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LauncherPrefs {
    pub auto_update_game: bool,
    pub compact_before_scan: bool,
    pub read_only_logs: bool,
    pub show_client_fix_section: bool,
    pub check_client_fix_on_launch: bool,
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

pub fn load(state_dir: &Path) -> LauncherPrefs {
    let mut prefs = LauncherPrefs::default();
    let Ok(text) = std::fs::read_to_string(state_dir.join(PREFS_FILE)) else {
        return prefs;
    };
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let Some(b) = parse_bool(v) else {
            continue;
        };
        match k.trim() {
            "auto_update_game" => prefs.auto_update_game = b,
            "compact_before_scan" => prefs.compact_before_scan = b,
            "read_only_logs" => prefs.read_only_logs = b,
            "show_client_fix_section" => prefs.show_client_fix_section = b,
            "check_client_fix_on_launch" => prefs.check_client_fix_on_launch = b,
            _ => {}
        }
    }
    prefs
}

pub fn save(state_dir: &Path, prefs: &LauncherPrefs) -> std::io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    let body = format!(
        "auto_update_game={}\ncompact_before_scan={}\nread_only_logs={}\nshow_client_fix_section={}\ncheck_client_fix_on_launch={}\n",
        prefs.auto_update_game,
        prefs.compact_before_scan,
        prefs.read_only_logs,
        prefs.show_client_fix_section,
        prefs.check_client_fix_on_launch,
    );
    let tmp = state_dir.join(format!("{PREFS_FILE}.tmp"));
    let dst = state_dir.join(PREFS_FILE);
    std::fs::write(&tmp, body)?;
    std::fs::rename(tmp, dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_save_roundtrip_and_default() {
        let dir = std::env::temp_dir().join(format!("akos_prefs_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir), LauncherPrefs::default());

        let prefs = LauncherPrefs {
            auto_update_game: true,
            compact_before_scan: true,
            read_only_logs: true,
            show_client_fix_section: true,
            check_client_fix_on_launch: true,
        };
        save(&dir, &prefs).unwrap();
        assert_eq!(load(&dir), prefs);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

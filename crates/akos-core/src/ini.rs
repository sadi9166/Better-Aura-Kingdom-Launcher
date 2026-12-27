//! Reads and edits `client.ini` without disturbing anything else in it, plus official presets.
//! The file is Big5 text, so it is handled as raw bytes (one char per byte) and written back unchanged.
use std::collections::HashMap;
use std::path::Path;

pub const RESOLUTIONS: &[&str] = &[
    "1024x768",
    "1280x720",
    "1366x768",
    "1600x900",
    "1920x1080",
    "2560x1440",
    "3840x2160",
];

pub const LANGUAGES: &[&str] = &["US", "FR", "DE", "ES"];

// Exact preset values from Launcher.exe (FUN_00446a10, tables at 0x0051b1d0 and 0x0051dad8).
pub const VIDEO_LOW: &[(&str, &str)] = &[
    ("ViewRange", "1"),
    ("CharacterEffectNum", "10"),
    ("WeedRange", "2"),
    ("CharacterTexture", "1"),
    ("SceneShadow", "1"),
    ("PPRealTimeShadow", "0"),
    ("ShadowType", "4"),
    ("TerrainShadowShow", "1"),
    ("SceneTexture", "1"),
    ("PPMonochrome", "0"),
    ("PPSepia", "0"),
    ("PPDepthOfField", "0"),
    ("PPGodRay", "0"),
    ("OutlineShader", "0"),
    ("PPSSAO", "0"),
    ("BloomShader", "0"),
    ("FpsForegroundValue", "30"),
    ("BackLight", "0"),
    ("WaterReflectType", "0"),
    ("FXAA", "0"),
    ("HitShake", "2"),
];

pub const VIDEO_MED: &[(&str, &str)] = &[
    ("ViewRange", "3"),
    ("CharacterEffectNum", "15"),
    ("WeedRange", "3"),
    ("CharacterTexture", "1"),
    ("SceneShadow", "2"),
    ("PPRealTimeShadow", "1"),
    ("ShadowType", "0"),
    ("TerrainShadowShow", "0"),
    ("SceneTexture", "1"),
    ("PPMonochrome", "1"),
    ("PPSepia", "1"),
    ("PPDepthOfField", "0"),
    ("PPGodRay", "0"),
    ("OutlineShader", "0"),
    ("PPSSAO", "0"),
    ("BloomShader", "0"),
    ("FpsForegroundValue", "60"),
    ("BackLight", "1"),
    ("WaterReflectType", "1"),
    ("FXAA", "1"),
    ("HitShake", "2"),
];

pub const VIDEO_HIGH: &[(&str, &str)] = &[
    ("ViewRange", "4"),
    ("CharacterEffectNum", "20"),
    ("WeedRange", "4"),
    ("CharacterTexture", "1"),
    ("SceneShadow", "2"),
    ("PPRealTimeShadow", "1"),
    ("ShadowType", "0"),
    ("TerrainShadowShow", "0"),
    ("SceneTexture", "2"),
    ("PPMonochrome", "1"),
    ("PPSepia", "1"),
    ("PPDepthOfField", "0"),
    ("PPGodRay", "1"),
    ("OutlineShader", "0"),
    ("PPSSAO", "0"),
    ("BloomShader", "0"),
    ("FpsForegroundValue", "120"),
    ("BackLight", "1"),
    ("WaterReflectType", "1"),
    ("FXAA", "2"),
    ("HitShake", "2"),
];

pub const VIDEO_MAX: &[(&str, &str)] = &[
    ("ViewRange", "5"),
    ("CharacterEffectNum", "25"),
    ("WeedRange", "4"),
    ("CharacterTexture", "1"),
    ("SceneShadow", "2"),
    ("PPRealTimeShadow", "1"),
    ("ShadowType", "0"),
    ("TerrainShadowShow", "0"),
    ("SceneTexture", "2"),
    ("PPMonochrome", "1"),
    ("PPSepia", "1"),
    ("PPDepthOfField", "1"),
    ("PPGodRay", "1"),
    ("OutlineShader", "1"),
    ("PPSSAO", "1"),
    ("BloomShader", "1"),
    ("FpsForegroundValue", "120"),
    ("BackLight", "1"),
    ("WaterReflectType", "2"),
    ("FXAA", "2"),
    ("HitShake", "2"),
];

pub const AUDIO_DEFAULT: &[(&str, &str)] = &[
    ("BGMVolume", "0.5"),
    ("SoundVolume", "0.5"),
    ("SoundMute", "0"),
    ("BGMMute", "0"),
    ("SFXMute", "0"),
];

pub fn video_preset(name: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match name.trim().to_ascii_lowercase().as_str() {
        "low" => Some(VIDEO_LOW),
        "med" | "medium" => Some(VIDEO_MED),
        "high" => Some(VIDEO_HIGH),
        "max" | "default" => Some(VIDEO_MAX),
        _ => None,
    }
}

fn to_text(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}
fn to_bytes(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u8).collect()
}

/// "Key=Value" for a settings line: not a comment or section, key is plain ASCII.
fn split(line: &str) -> Option<(&str, &str)> {
    let t = line.trim_start();
    if t.starts_with("//") || t.starts_with('[') {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    let k = k.trim();
    (!k.is_empty() && k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .then_some((k, v.trim()))
}

pub fn read(path: &Path) -> Result<HashMap<String, String>, String> {
    let text = to_text(&std::fs::read(path).map_err(|e| format!("cannot read client.ini: {e}"))?);
    Ok(text
        .lines()
        .filter_map(split)
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect())
}

/// Changes the value of keys that already exist; everything else stays byte for byte.
pub fn save(path: &Path, changes: &HashMap<String, String>) -> Result<usize, String> {
    for (k, v) in changes {
        if !k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err(format!("bad setting name {k}"));
        }
        if !v
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-&:".contains(&c))
        {
            return Err(format!("bad value for {k}"));
        }
    }
    let raw = std::fs::read(path).map_err(|e| format!("cannot read client.ini: {e}"))?;
    let (mut out, mut n) = (String::new(), 0);
    for line in to_text(&raw).split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = &line[body.len()..];
        match split(body).and_then(|(k, _)| changes.get(k).map(|v| (k, v))) {
            Some((k, v)) => {
                let lead = &body[..body.len() - body.trim_start().len()];
                out.push_str(&format!("{lead}{k}={v}{ending}"));
                n += 1;
            }
            None => out.push_str(line),
        }
    }
    let backup = path.with_extension("ini.bak");
    std::fs::copy(path, &backup).map_err(|e| format!("cannot back up client.ini: {e}"))?;
    let tmp = path.with_extension("ini.tmp");
    std::fs::write(&tmp, to_bytes(&out)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(n)
}

pub fn has_tweaks_backup(game_dir: &Path) -> bool {
    game_dir.join("client.ini.tweaks.bak").is_file()
}

pub fn restore_tweaks_backup(game_dir: &Path) -> Result<(), String> {
    let bak = game_dir.join("client.ini.tweaks.bak");
    if !bak.is_file() {
        return Err("No tweaks backup (client.ini.tweaks.bak) found.".into());
    }
    let tmp = game_dir.join("client.ini.tmp");
    let dst = game_dir.join("client.ini");
    std::fs::copy(&bak, &tmp).map_err(|e| format!("cannot read backup: {e}"))?;
    std::fs::rename(&tmp, &dst).map_err(|e| format!("cannot restore client.ini: {e}"))?;
    Ok(())
}

/// Section-aware Big5-safe upsert for `client.ini`.
/// Creates a one-time `client.ini.tweaks.bak` if it does not already exist.
/// Existing keys are updated in-place; missing keys are inserted at the end of their section
/// (or the section is appended at EOF if absent).
pub fn upsert_in_sections(path: &Path, entries: &[(&str, &str, &str)]) -> Result<usize, String> {
    for &(_sec, k, v) in entries {
        if !k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err(format!("bad setting name {k}"));
        }
        if !v
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-&:".contains(&c))
        {
            return Err(format!("bad value for {k}"));
        }
    }
    let bak = path.with_file_name("client.ini.tweaks.bak");
    if !bak.is_file() && path.is_file() {
        std::fs::copy(path, &bak)
            .map_err(|e| format!("cannot create client.ini.tweaks.bak: {e}"))?;
    }
    let raw = std::fs::read(path).map_err(|e| format!("cannot read client.ini: {e}"))?;
    let text = to_text(&raw);

    let mut found: Vec<bool> = vec![false; entries.len()];
    let mut lines: Vec<String> = Vec::new();
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let ending = &line[body.len()..];
        let mut replaced = false;
        if let Some((k, _)) = split(body) {
            for (i, &(_sec, ek, ev)) in entries.iter().enumerate() {
                if k == ek {
                    let lead = &body[..body.len() - body.trim_start().len()];
                    lines.push(format!("{lead}{ek}={ev}{ending}"));
                    found[i] = true;
                    replaced = true;
                    break;
                }
            }
        }
        if !replaced {
            lines.push(line.to_string());
        }
    }

    // Collect missing entries grouped by target section.
    let mut missing: Vec<(&str, &str, &str)> = Vec::new();
    for (i, &e) in entries.iter().enumerate() {
        if !found[i] {
            missing.push(e);
        }
    }

    let mut updated = found.iter().filter(|&&b| b).count();
    for (sec, k, v) in missing {
        let mut in_target = false;
        let mut insert_at: Option<usize> = None;
        for (idx, line) in lines.iter().enumerate() {
            let t = line.trim();
            if t.starts_with('[') && t.ends_with(']') {
                if in_target {
                    insert_at = Some(idx);
                    break;
                }
                let name = t[1..t.len() - 1].trim();
                if name.eq_ignore_ascii_case(sec) {
                    in_target = true;
                }
            }
        }
        if let Some(pos) = insert_at {
            lines.insert(pos, format!("{k}={v}\r\n"));
        } else if in_target {
            if let Some(last) = lines.last_mut() {
                if !last.ends_with('\n') {
                    last.push_str("\r\n");
                }
            }
            lines.push(format!("{k}={v}\r\n"));
        } else {
            if let Some(last) = lines.last_mut() {
                if !last.ends_with('\n') {
                    last.push_str("\r\n");
                }
            }
            lines.push(format!("\r\n[{sec}]\r\n{k}={v}\r\n"));
        }
        updated += 1;
    }

    let out = lines.concat();
    let tmp = path.with_extension("ini.tmp");
    std::fs::write(&tmp, to_bytes(&out)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(updated)
}

/// Official default `client.ini` matching `Launcher.exe` (`FUN_004464f0` + `FUN_00449030`).
const DEFAULT_CLIENT_INI: &str = "\r\n\r\n[Server]\r\n\
Partition=1\r\n\
\r\n\r\n[Option]\r\n\
FullScreenMode=0\r\n\
ScreenWidth=1600\r\n\
ScreenHeight=900\r\n\
ScreenFrequency=60\r\n\
FXAA=2\r\n\
ViewCharacterRange=40\r\n\
ViewRange=5\r\n\
CharacterEffectNum=25\r\n\
ShadowType=0\r\n\
SceneShadow=2\r\n\
CharacterTexture=1\r\n\
SceneTexture=2\r\n\
WaterReflectType=2\r\n\
Gamma=0.000000\r\n\
PPMonochrome=1\r\n\
PPSepia=1\r\n\
PPDepthOfField=1\r\n\
PPGodRay=1\r\n\
PPSSAO=1\r\n\
PPRealTimeShadow=1\r\n\
OutlineShader=1\r\n\
BloomShader=1\r\n\
OcclusionQuery=1\r\n\
ColorGrading=1\r\n\
FpsForegroundValue=120\r\n\
FpsBackgroundValue=30\r\n\
Instancing=1\r\n\
PrecacheKFM=1\r\n\
UseMappedFile=0\r\n\
WeedRange=4\r\n\
OpenMP=1\r\n\
UITextureCaching=1\r\n\
BelowNormalLoading=0\r\n\
Direct3D=1\r\n\
ParticlesInstancing=0\r\n\
SoftParticles=0\r\n\
SubSample=2\r\n\
HitShake=2\r\n\
SceneObjectInstance=1\r\n\
DepthOfFieldMode=1\r\n\
TerrainShadowShow=0\r\n\
MemoryKillerSwitch=0\r\n\
FPSCheck=0\r\n\
BGMVolume=0.5\r\n\
SoundVolume=0.5\r\n\
SoundMute=0\r\n\
BGMMute=0\r\n\
SFXMute=0\r\n\
MouseSpeed=10\r\n\
UIEffect=0\r\n\
UILock=0\r\n\
\r\n[Channel]\r\n\
ChannelConfig=\r\n\
ChannelSize=\r\n\
ChannelOutTab=\r\n\
QuestTraceFrame=1\r\n\
ChannelVersion=0\r\n\
\r\n[MapOption]\r\n\
NotifyTip=1\r\n\
Account=\r\n\
\r\n[ToonShader]\r\n\
BackLight=1\r\n\
\r\n[Other]\r\n\
MountID=0\r\n\
SimplifyTip=0\r\n\
Locate=US\r\n";

/// Creates a default `client.ini` atomically if missing or empty.
/// Returns `Ok(true)` if created, `Ok(false)` if an existing non-empty file was left untouched.
pub fn ensure_default_client_ini(game_dir: &Path) -> Result<bool, String> {
    let path = game_dir.join("client.ini");
    if path.is_file() && std::fs::metadata(&path).is_ok_and(|m| m.len() > 0) {
        return Ok(false);
    }
    let tmp = game_dir.join("client.ini.tmp");
    std::fs::write(&tmp, DEFAULT_CLIENT_INI.as_bytes())
        .map_err(|e| format!("cannot write default client.ini: {e}"))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| format!("cannot create client.ini: {e}"))?;
    Ok(true)
}

/// Mirrors `Launcher.exe` (`FUN_004331a0` + `FUN_00433330`): when `Locate` changes between
/// `US`, `DE`, `FR`, `ES`, save the current `res/Account.ini` to `res/Account_<old>.ini`, then
/// load `res/Account_<new>.ini` into `res/Account.ini` (or truncate it if no saved file exists).
pub fn switch_language_accounts(
    game_dir: &Path,
    old_locate: &str,
    new_locate: &str,
) -> Result<(), String> {
    let old = old_locate.trim().to_ascii_lowercase();
    let new = new_locate.trim().to_ascii_lowercase();
    if old == new || !matches!(new.as_str(), "us" | "de" | "fr" | "es") {
        return Ok(());
    }
    let res = game_dir.join("res");
    if !res.is_dir() {
        return Ok(());
    }
    let active = res.join("Account.ini");
    if matches!(old.as_str(), "us" | "de" | "fr" | "es") && active.is_file() {
        let backup = res.join(format!("Account_{old}.ini"));
        std::fs::copy(&active, &backup)
            .map_err(|e| format!("cannot save {}: {e}", backup.display()))?;
    }
    let target = res.join(format!("Account_{new}.ini"));
    if target.is_file() {
        std::fs::copy(&target, &active)
            .map_err(|e| format!("cannot restore {}: {e}", active.display()))?;
    } else {
        std::fs::write(&active, &[])
            .map_err(|e| format!("cannot clear {}: {e}", active.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_game(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!("akos_ini_{tag}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(d.join("res")).unwrap();
        d
    }

    #[test]
    fn switches_and_restores_account_ini() {
        let game = temp_game("swap");
        let res = game.join("res");
        let us_bytes: &[u8] = b"[Account]\r\nName=\xa4\xa4\xa4\xe5\r\nRaw=\x00\xff\x01\r\n";
        let fr_bytes: &[u8] = b"[Account]\r\nName=fran\xe7ais\r\n";
        fs::write(res.join("Account.ini"), us_bytes).unwrap();
        fs::write(res.join("Account_fr.ini"), fr_bytes).unwrap();

        switch_language_accounts(&game, "US", "FR").unwrap();
        assert_eq!(fs::read(res.join("Account_us.ini")).unwrap(), us_bytes);
        assert_eq!(fs::read(res.join("Account.ini")).unwrap(), fr_bytes);

        // Switching to a language with no saved Account_de.ini truncates Account.ini
        switch_language_accounts(&game, "FR", "DE").unwrap();
        assert_eq!(fs::read(res.join("Account_fr.ini")).unwrap(), fr_bytes);
        assert_eq!(fs::read(res.join("Account.ini")).unwrap(), b"");

        // No-op when same language
        fs::write(res.join("Account.ini"), b"keep").unwrap();
        switch_language_accounts(&game, "DE", "de").unwrap();
        assert_eq!(fs::read(res.join("Account.ini")).unwrap(), b"keep");

        let _ = fs::remove_dir_all(&game);
    }

    #[test]
    fn noop_when_res_dir_missing() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let game =
            std::env::temp_dir().join(format!("akos_ini_nores_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&game).unwrap();
        assert!(switch_language_accounts(&game, "US", "FR").is_ok());
        let _ = fs::remove_dir_all(&game);
    }

    #[test]
    fn saves_resolution_in_big5_client_ini() {
        let game = temp_game("res");
        let path = game.join("client.ini");
        let orig: &[u8] = b"[Option]\r\n// \xa4\xa4\xa4\xe5\xb5\xf9\xb1\xb1\r\nFullScreenMode=0\r\nScreenWidth=1280\r\nScreenHeight=720\r\n";
        fs::write(&path, orig).unwrap();

        let mut changes = HashMap::new();
        changes.insert("ScreenWidth".to_string(), "1920".to_string());
        changes.insert("ScreenHeight".to_string(), "1080".to_string());
        let updated = save(&path, &changes).unwrap();
        assert_eq!(updated, 2);

        let expected: &[u8] = b"[Option]\r\n// \xa4\xa4\xa4\xe5\xb5\xf9\xb1\xb1\r\nFullScreenMode=0\r\nScreenWidth=1920\r\nScreenHeight=1080\r\n";
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(fs::read(game.join("client.ini.bak")).unwrap(), orig);

        // Roundtrip back to 1280x720 and confirm read() returns the updated values.
        let mut back = HashMap::new();
        back.insert("ScreenWidth".to_string(), "1280".to_string());
        back.insert("ScreenHeight".to_string(), "720".to_string());
        assert_eq!(save(&path, &back).unwrap(), 2);
        let parsed = read(&path).unwrap();
        assert_eq!(parsed.get("ScreenWidth").map(String::as_str), Some("1280"));
        assert_eq!(parsed.get("ScreenHeight").map(String::as_str), Some("720"));

        let _ = fs::remove_dir_all(&game);
    }

    #[test]
    fn video_presets_match_official() {
        assert_eq!(video_preset("Low").unwrap().len(), 21);
        assert_eq!(video_preset("Default"), video_preset("Max"));
        assert!(video_preset("unknown").is_none());
    }

    #[test]
    fn ensures_default_client_ini_without_overwriting() {
        let game = temp_game("default");
        let path = game.join("client.ini");
        assert!(!path.exists());

        assert!(ensure_default_client_ini(&game).unwrap());
        assert!(path.is_file());
        let parsed = read(&path).unwrap();
        assert_eq!(parsed.get("ScreenWidth").map(String::as_str), Some("1600"));
        assert_eq!(parsed.get("ScreenHeight").map(String::as_str), Some("900"));
        assert_eq!(parsed.get("Locate").map(String::as_str), Some("US"));
        assert_eq!(parsed.get("BGMVolume").map(String::as_str), Some("0.5"));

        // Existing non-empty file is preserved untouched.
        let custom = b"[Option]\r\nScreenWidth=1280\r\n";
        fs::write(&path, custom).unwrap();
        assert!(!ensure_default_client_ini(&game).unwrap());
        assert_eq!(fs::read(&path).unwrap(), custom);

        let _ = fs::remove_dir_all(&game);
    }

    #[test]
    fn upserts_existing_and_missing_keys_in_sections_preserving_big5() {
        let game = temp_game("upsert");
        let path = game.join("client.ini");
        let orig: &[u8] = b"[Option]\r\n// \xa4\xa4\xa4\xe5\r\nParticlesInstancing=0\r\n[Other]\r\nLocate=US\r\n";
        fs::write(&path, orig).unwrap();

        let n = upsert_in_sections(
            &path,
            &[
                ("Option", "ParticlesInstancing", "1"),
                ("Other", "ClearProcessWorking", "0"),
                ("Option", "NoSceneTexPreLoad", "1"),
            ],
        )
        .unwrap();
        assert_eq!(n, 3);
        assert!(has_tweaks_backup(&game));
        assert_eq!(fs::read(game.join("client.ini.tweaks.bak")).unwrap(), orig);

        let after = fs::read(&path).unwrap();
        let text = to_text(&after);
        assert!(text.contains("// \u{a4}\u{a4}\u{a4}\u{e5}\r\n"));
        let parsed = read(&path).unwrap();
        assert_eq!(parsed.get("ParticlesInstancing").map(String::as_str), Some("1"));
        assert_eq!(parsed.get("ClearProcessWorking").map(String::as_str), Some("0"));
        assert_eq!(parsed.get("NoSceneTexPreLoad").map(String::as_str), Some("1"));
        assert_eq!(parsed.get("Locate").map(String::as_str), Some("US"));

        // Second upsert must not overwrite the one-time backup.
        upsert_in_sections(&path, &[("Option", "ParticlesInstancing", "0")]).unwrap();
        assert_eq!(fs::read(game.join("client.ini.tweaks.bak")).unwrap(), orig);

        // Restoring backup recovers the original bytes verbatim.
        restore_tweaks_backup(&game).unwrap();
        assert_eq!(fs::read(&path).unwrap(), orig);

        let _ = fs::remove_dir_all(&game);
    }
}

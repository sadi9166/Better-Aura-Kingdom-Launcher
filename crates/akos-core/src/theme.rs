//! Shared theme catalog and persistence for Better Aura Kingdom Launcher.
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpriteSet {
    SetA,
    SetB,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub is_official: bool,
    pub sprite_set: SpriteSet,
    pub width: u32,
    pub height: u32,
}

pub const DEFAULT_THEME: &str = "celestial-midnight";

pub const THEMES: &[ThemeMeta] = &[
    ThemeMeta {
        id: "official-sorcerer",
        name: "Classic Sorcerer",
        subtitle: "2014 · 1013×636 · Set A",
        is_official: true,
        sprite_set: SpriteSet::SetA,
        width: 1013,
        height: 636,
    },
    ThemeMeta {
        id: "official-astraea",
        name: "Eidolon: Astraea",
        subtitle: "2015 · 1013×636 · Set B",
        is_official: true,
        sprite_set: SpriteSet::SetB,
        width: 1013,
        height: 636,
    },
    ThemeMeta {
        id: "official-serena",
        name: "Eidolon: Serena",
        subtitle: "2016 · 1013×636 · Set A",
        is_official: true,
        sprite_set: SpriteSet::SetA,
        width: 1013,
        height: 636,
    },
    ThemeMeta {
        id: "official-dante",
        name: "Eidolon: Dante",
        subtitle: "2018 · 1013×636 · Set A",
        is_official: true,
        sprite_set: SpriteSet::SetA,
        width: 1013,
        height: 636,
    },
    ThemeMeta {
        id: "official-tyr",
        name: "Eidolon: Tyr",
        subtitle: "2018 · 956×600 · Set B",
        is_official: true,
        sprite_set: SpriteSet::SetB,
        width: 956,
        height: 600,
    },
    ThemeMeta {
        id: "official-chibi",
        name: "Chibi Grenadier & Star Caller",
        subtitle: "2020 (Live) · 956×600 · Set B",
        is_official: true,
        sprite_set: SpriteSet::SetB,
        width: 956,
        height: 600,
    },
    ThemeMeta {
        id: "official-whipmaster",
        name: "Whipmaster",
        subtitle: "2021 · 956×600 · Set B",
        is_official: true,
        sprite_set: SpriteSet::SetB,
        width: 956,
        height: 600,
    },
    ThemeMeta {
        id: "celestial-midnight",
        name: "Midnight",
        subtitle: "Crisp twilight slate with warm gold accents.",
        is_official: false,
        sprite_set: SpriteSet::None,
        width: 1013,
        height: 636,
    },
    ThemeMeta {
        id: "celestial-oled",
        name: "OLED",
        subtitle: "Pure true-black background with hairline gold borders.",
        is_official: false,
        sprite_set: SpriteSet::None,
        width: 1013,
        height: 636,
    },
    ThemeMeta {
        id: "celestial-light",
        name: "Light",
        subtitle: "Clean ivory & slate light mode with warm gold accents.",
        is_official: false,
        sprite_set: SpriteSet::None,
        width: 1013,
        height: 636,
    },
];

pub fn normalize_theme(raw: &str) -> &str {
    let t = raw.trim();
    if t == "official" {
        "official-chibi"
    } else {
        t
    }
}

pub fn find_theme(raw: &str) -> Option<&'static ThemeMeta> {
    let id = normalize_theme(raw);
    THEMES.iter().find(|t| t.id == id)
}

pub fn load_theme(state_dir: &Path) -> &'static str {
    let path = state_dir.join("theme.txt");
    if let Ok(raw) = std::fs::read_to_string(path) {
        if let Some(meta) = find_theme(&raw) {
            return meta.id;
        }
    }
    DEFAULT_THEME
}

pub fn save_theme(state_dir: &Path, raw: &str) -> Result<&'static str, String> {
    let meta = find_theme(raw).ok_or_else(|| format!("Unknown theme: {}", raw.trim()))?;
    std::fs::create_dir_all(state_dir)
        .map_err(|e| format!("Cannot create state folder: {e}"))?;
    std::fs::write(state_dir.join("theme.txt"), meta.id)
        .map_err(|e| format!("Cannot save theme.txt: {e}"))?;
    Ok(meta.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_and_find() {
        assert_eq!(normalize_theme("official"), "official-chibi");
        assert_eq!(normalize_theme("  celestial-oled "), "celestial-oled");
        assert_eq!(THEMES.len(), 10);
        assert!(find_theme("official").unwrap().is_official);
        assert_eq!(find_theme("official").unwrap().id, "official-chibi");
        assert!(!find_theme("celestial-oled").unwrap().is_official);
        assert!(find_theme("does-not-exist").is_none());
    }

    #[test]
    fn load_and_save_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "akos_theme_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert_eq!(load_theme(&dir), DEFAULT_THEME);
        assert_eq!(save_theme(&dir, "official").unwrap(), "official-chibi");
        assert_eq!(load_theme(&dir), "official-chibi");
        assert_eq!(save_theme(&dir, "celestial-light").unwrap(), "celestial-light");
        assert_eq!(load_theme(&dir), "celestial-light");
        assert!(save_theme(&dir, "nope").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

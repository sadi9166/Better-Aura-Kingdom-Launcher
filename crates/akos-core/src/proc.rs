//! Is the game (or the official launcher) running? Exact image-name match, so that
//! our own `akos-launcher.exe` can never be mistaken for `launcher.exe`.

const WATCHED: [&str; 2] = ["game.bin", "launcher.exe"];

pub fn image_matches(name: &str) -> bool {
    WATCHED.contains(&name.trim().trim_matches('"').to_lowercase().as_str())
}

/// True if the current process executable is literally named `launcher.exe`.
pub fn running_as_official_launcher() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .is_some_and(|n| n == "launcher.exe")
}

#[cfg(windows)]
pub fn running() -> bool {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(0x0800_0000)
        .output();
    match out {
        // If we cannot tell, assume it is running: refusing to write is the safe answer.
        Err(_) => true,
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .lines()
            .any(|l| l.split("\",\"").next().is_some_and(image_matches)),
    }
}

#[cfg(not(windows))]
pub fn running() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_names_only() {
        assert!(image_matches("\"Launcher.exe"));
        assert!(image_matches("game.bin"));
        assert!(!image_matches("akos-launcher.exe"));
        assert!(!image_matches("mylauncher.exe"));
    }

    #[test]
    fn not_running_as_official_launcher() {
        assert!(!running_as_official_launcher());
    }
}

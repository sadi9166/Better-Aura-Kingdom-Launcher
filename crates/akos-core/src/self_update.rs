//! GitHub Releases self-updater for Better Aura Kingdom Launcher.
//!
//! Checks `releases/latest` (stable tags only), stages and SHA-256 verifies
//! `akos-launcher.exe` (and `akos.exe` when present) under `<state_dir>/updates/<version>/`,
//! and performs an atomic rename-to-`.old` swap on Windows.

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/sadi9166/Better-Aura-Kingdom-Launcher/releases/latest";

const LAUNCHER_ASSET: &str = "akos-launcher.exe";
const CLI_ASSET: &str = "akos.exe";
const LAUNCHER_CANDIDATES: [&str; 2] = ["BAKLauncher.exe", "akos-launcher.exe"];
const CLI_CANDIDATES: [&str; 2] = ["bakl.exe", "akos.exe"];
const CHECKSUMS_ASSET: &str = "SHA256SUMS.txt";
const VERIFIED_MARKER: &str = "verified.ok";
const PREFS_FILE: &str = "update_prefs.json";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateMode {
    #[default]
    Notify,
    AutoDownload,
    Manual,
}

impl UpdateMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "notify" => Some(Self::Notify),
            "auto-download" => Some(Self::AutoDownload),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct UpdatePrefs {
    #[serde(default)]
    pub mode: UpdateMode,
    #[serde(default)]
    pub skipped_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub html_url: String,
    pub body: String,
    pub launcher_url: Option<String>,
    pub cli_url: Option<String>,
    pub checksums_url: Option<String>,
    #[serde(default)]
    pub launcher_asset_name: Option<String>,
    #[serde(default)]
    pub cli_asset_name: Option<String>,
    #[serde(default)]
    pub assets: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub update_available: bool,
    pub skipped: bool,
    pub latest: Option<ReleaseInfo>,
    pub staged_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedUpdate {
    pub version: String,
    pub dir: PathBuf,
    pub launcher_path: PathBuf,
    pub cli_path: Option<PathBuf>,
}

/// Parses a strict stable semver string (`MAJOR.MINOR.PATCH` with optional leading `v`/`V`).
/// Rejects prerelease (`-alpha`) and build (`+meta`) suffixes.
pub fn parse_stable_semver(s: &str) -> Option<(u64, u64, u64)> {
    let trimmed = s.trim();
    let bare = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    if bare.contains('-') || bare.contains('+') {
        return None;
    }
    let mut parts = bare.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Returns `true` if `latest` and `current` are both valid stable semvers and `latest > current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_stable_semver(latest), parse_stable_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Parses optional `# gui=<filename>` and `# cli=<filename>` header directives
/// inside `SHA256SUMS.txt` so future executable renames work automatically.
/// Rejects values containing path separators or `..` traversal.
pub fn parse_sha256sums_manifest(text: &str) -> (Option<String>, Option<String>) {
    let mut gui = None;
    let mut cli = None;
    let safe_name = |s: &str| {
        let t = s.trim();
        (!t.is_empty()
            && !t.contains('/')
            && !t.contains('\\')
            && !t.contains("..")
            && t.to_ascii_lowercase().ends_with(".exe"))
        .then(|| t.to_string())
    };
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix('#') else {
            continue;
        };
        let Some((k, v)) = rest.trim().split_once('=') else {
            continue;
        };
        match k.trim().to_ascii_lowercase().as_str() {
            "gui" => gui = safe_name(v),
            "cli" => cli = safe_name(v),
            _ => {}
        }
    }
    (gui, cli)
}

/// Parses `SHA256SUMS.txt` lines (`<64-hex>  <filename>` or `<64-hex> *<filename>`),
/// returning a map of lowercase filename -> lowercase 64-char hex digest.
pub fn parse_sha256sums(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut iter = trimmed.split_whitespace();
        let Some(hash_raw) = iter.next() else {
            continue;
        };
        let Some(name_raw) = iter.next() else {
            continue;
        };
        if hash_raw.len() != 64 || !hash_raw.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let name = name_raw.strip_prefix('*').unwrap_or(name_raw).trim();
        if !name.is_empty() {
            map.insert(name.to_ascii_lowercase(), hash_raw.to_ascii_lowercase());
        }
    }
    map
}

/// Computes the lowercase 64-char hex SHA-256 digest of a file using 64 KiB chunks.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file =
        fs::File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .with_context(|| format!("Cannot read {}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Parses GitHub's `/releases/latest` JSON payload.
/// Returns `Ok(None)` for drafts, prereleases, or non-stable semver tags.
pub fn parse_github_release(json: &str) -> Result<Option<ReleaseInfo>> {
    let gh: GhRelease = serde_json::from_str(json).context("Invalid GitHub release JSON")?;
    if gh.draft || gh.prerelease {
        return Ok(None);
    }
    let Some((maj, min, pat)) = parse_stable_semver(&gh.tag_name) else {
        return Ok(None);
    };
    let version = format!("{maj}.{min}.{pat}");

    let mut launcher_url = None;
    let mut launcher_asset_name = None;
    let mut launcher_rank = usize::MAX;
    let mut cli_url = None;
    let mut cli_asset_name = None;
    let mut cli_rank = usize::MAX;
    let mut checksums_url = None;
    let mut assets_list = Vec::with_capacity(gh.assets.len());
    for asset in gh.assets {
        let lower = asset.name.to_ascii_lowercase();
        assets_list.push((asset.name.clone(), asset.browser_download_url.clone()));
        if let Some(rank) = LAUNCHER_CANDIDATES
            .iter()
            .position(|c| c.eq_ignore_ascii_case(&lower))
        {
            if rank < launcher_rank {
                launcher_rank = rank;
                launcher_asset_name = Some(LAUNCHER_CANDIDATES[rank].to_string());
                launcher_url = Some(asset.browser_download_url);
            }
        } else if let Some(rank) = CLI_CANDIDATES
            .iter()
            .position(|c| c.eq_ignore_ascii_case(&lower))
        {
            if rank < cli_rank {
                cli_rank = rank;
                cli_asset_name = Some(CLI_CANDIDATES[rank].to_string());
                cli_url = Some(asset.browser_download_url);
            }
        } else if lower == CHECKSUMS_ASSET.to_ascii_lowercase() {
            checksums_url = Some(asset.browser_download_url);
        }
    }

    Ok(Some(ReleaseInfo {
        tag_name: gh.tag_name,
        version,
        html_url: gh.html_url,
        body: gh.body.unwrap_or_default(),
        launcher_url,
        cli_url,
        checksums_url,
        launcher_asset_name,
        cli_asset_name,
        assets: assets_list,
    }))
}

pub fn load_prefs(state_dir: &Path) -> UpdatePrefs {
    let path = state_dir.join(PREFS_FILE);
    let Ok(text) = fs::read_to_string(path) else {
        return UpdatePrefs::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_prefs(state_dir: &Path, prefs: &UpdatePrefs) -> Result<()> {
    fs::create_dir_all(state_dir)
        .with_context(|| format!("Cannot create state folder {}", state_dir.display()))?;
    let target = state_dir.join(PREFS_FILE);
    let tmp = state_dir.join(format!("{PREFS_FILE}.tmp"));
    let json = serde_json::to_string_pretty(prefs).context("Cannot serialize update prefs")?;
    {
        let mut f = fs::File::create(&tmp)
            .with_context(|| format!("Cannot write {}", tmp.display()))?;
        f.write_all(json.as_bytes())
            .with_context(|| format!("Cannot write {}", tmp.display()))?;
        f.flush().ok();
    }
    fs::rename(&tmp, &target).with_context(|| {
        format!(
            "Cannot replace {} with {}",
            target.display(),
            tmp.display()
        )
    })?;
    Ok(())
}

fn update_dir(state_dir: &Path, version: &str) -> PathBuf {
    state_dir.join("updates").join(version)
}

fn staged_version_if_ready(state_dir: &Path, version: &str) -> Option<String> {
    let dir = update_dir(state_dir, version);
    let sums_path = dir.join(CHECKSUMS_ASSET);
    if !dir.join(VERIFIED_MARKER).is_file() || !sums_path.is_file() {
        return None;
    }
    let header_gui = fs::read_to_string(&sums_path)
        .ok()
        .and_then(|t| parse_sha256sums_manifest(&t).0);
    let has_launcher = header_gui
        .as_deref()
        .is_some_and(|n| dir.join(n).is_file())
        || LAUNCHER_CANDIDATES.iter().any(|n| dir.join(n).is_file());
    has_launcher.then(|| version.to_string())
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .build()
}

fn user_agent(version: &str) -> String {
    format!("Better-Aura-Kingdom-Launcher/{version}")
}

/// Checks GitHub Releases for the latest stable version.
pub fn check_latest(current_version: &str, state_dir: &Path) -> Result<UpdateCheckResult> {
    let agent = http_agent();
    let resp = agent
        .get(RELEASES_LATEST_URL)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", &user_agent(current_version))
        .call();

    let body = match resp {
        Ok(r) => r
            .into_string()
            .context("Failed to read GitHub release response")?,
        Err(ureq::Error::Status(404, _)) => {
            bail!("No public releases found on GitHub yet.");
        }
        Err(ureq::Error::Status(code, _)) => {
            bail!("GitHub returned HTTP {code} while checking for updates.");
        }
        Err(e) => {
            return Err(anyhow!("Could not reach GitHub: {e}"));
        }
    };

    let mut latest = parse_github_release(&body)?;
    let prefs = load_prefs(state_dir);

    if let Some(ref mut rel) = latest {
        if is_newer(&rel.version, current_version) {
            if let Some(ref sums_url) = rel.checksums_url {
                if let Ok(sums_resp) = agent
                    .get(sums_url)
                    .set("User-Agent", &user_agent(current_version))
                    .call()
                {
                    if let Ok(sums_text) = sums_resp.into_string() {
                        let (gui_opt, cli_opt) = parse_sha256sums_manifest(&sums_text);
                        if let Some(gui_name) = gui_opt {
                            if let Some((actual_name, url)) = rel
                                .assets
                                .iter()
                                .find(|(n, _)| n.eq_ignore_ascii_case(&gui_name))
                            {
                                rel.launcher_asset_name = Some(actual_name.clone());
                                rel.launcher_url = Some(url.clone());
                            }
                        }
                        if let Some(cli_name) = cli_opt {
                            if let Some((actual_name, url)) = rel
                                .assets
                                .iter()
                                .find(|(n, _)| n.eq_ignore_ascii_case(&cli_name))
                            {
                                rel.cli_asset_name = Some(actual_name.clone());
                                rel.cli_url = Some(url.clone());
                            }
                        }
                    }
                }
            }
        }
    }

    let (update_available, skipped, staged_version) = match &latest {
        Some(rel) => {
            let newer = is_newer(&rel.version, current_version);
            let is_skipped = prefs
                .skipped_version
                .as_deref()
                .map(|s| parse_stable_semver(s) == parse_stable_semver(&rel.version))
                .unwrap_or(false);
            let staged = if newer {
                staged_version_if_ready(state_dir, &rel.version)
            } else {
                None
            };
            (newer, is_skipped, staged)
        }
        None => (false, false, None),
    };

    Ok(UpdateCheckResult {
        current_version: current_version.to_string(),
        update_available,
        skipped,
        latest,
        staged_version,
    })
}

fn download_file_verified(
    agent: &ureq::Agent,
    url: &str,
    dest: &Path,
    expected_sha256: &str,
    ua: &str,
) -> Result<()> {
    let part = dest.with_extension("exe.part");
    let _ = fs::remove_file(&part);

    let resp = agent
        .get(url)
        .set("User-Agent", ua)
        .call()
        .map_err(|e| anyhow!("Download failed for {}: {e}", dest.display()))?;

    let mut reader = resp.into_reader();
    let write_res = (|| -> Result<()> {
        let mut out = fs::File::create(&part)
            .with_context(|| format!("Cannot create {}", part.display()))?;
        std::io::copy(&mut reader, &mut out)
            .with_context(|| format!("Failed writing {}", part.display()))?;
        out.flush()
            .with_context(|| format!("Failed flushing {}", part.display()))?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&part);
        return Err(e);
    }

    let actual = match sha256_file(&part) {
        Ok(h) => h,
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
    };
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        let _ = fs::remove_file(&part);
        bail!(
            "SHA-256 mismatch for {}: expected {expected_sha256}, got {actual}",
            dest.file_name().unwrap_or_default().to_string_lossy()
        );
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest).with_context(|| {
        format!(
            "Cannot move verified file {} to {}",
            part.display(),
            dest.display()
        )
    })?;
    Ok(())
}

/// Downloads `SHA256SUMS.txt`, `akos-launcher.exe`, and optionally `akos.exe` into
/// `<state_dir>/updates/<version>/`, verifying SHA-256 hashes before marking ready.
pub fn download_and_verify(release: &ReleaseInfo, state_dir: &Path) -> Result<StagedUpdate> {
    let launcher_url = release
        .launcher_url
        .as_deref()
        .ok_or_else(|| anyhow!("Release {} is missing {LAUNCHER_ASSET}.", release.tag_name))?;
    let checksums_url = release
        .checksums_url
        .as_deref()
        .ok_or_else(|| anyhow!("Release {} is missing {CHECKSUMS_ASSET}.", release.tag_name))?;

    let dir = update_dir(state_dir, &release.version);
    fs::create_dir_all(&dir)
        .with_context(|| format!("Cannot create update staging folder {}", dir.display()))?;

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .build();
    let ua = user_agent(&release.version);

    let sums_text = agent
        .get(checksums_url)
        .set("User-Agent", &ua)
        .call()
        .map_err(|e| anyhow!("Failed to download {CHECKSUMS_ASSET}: {e}"))?
        .into_string()
        .context("Failed to read SHA256SUMS.txt")?;

    let launcher_name = release
        .launcher_asset_name
        .as_deref()
        .unwrap_or(LAUNCHER_ASSET);
    let cli_name = release.cli_asset_name.as_deref().unwrap_or(CLI_ASSET);

    let sums = parse_sha256sums(&sums_text);
    let expected_launcher = sums
        .get(&launcher_name.to_ascii_lowercase())
        .ok_or_else(|| anyhow!("{CHECKSUMS_ASSET} does not contain an entry for {launcher_name}"))?;

    let sums_path = dir.join(CHECKSUMS_ASSET);
    fs::write(&sums_path, sums_text.as_bytes())
        .with_context(|| format!("Cannot save {}", sums_path.display()))?;

    let launcher_path = dir.join(launcher_name);
    download_file_verified(&agent, launcher_url, &launcher_path, expected_launcher, &ua)?;

    let cli_path = match (release.cli_url.as_deref(), sums.get(&cli_name.to_ascii_lowercase())) {
        (Some(url), Some(expected_cli)) => {
            let dest = dir.join(cli_name);
            download_file_verified(&agent, url, &dest, expected_cli, &ua)?;
            Some(dest)
        }
        _ => None,
    };

    fs::write(dir.join(VERIFIED_MARKER), release.version.as_bytes())
        .with_context(|| "Cannot write update verification marker")?;

    Ok(StagedUpdate {
        version: release.version.clone(),
        dir,
        launcher_path,
        cli_path,
    })
}

fn verify_staged_file(path: &Path, sums: &HashMap<String, String>, key: &str) -> Result<()> {
    let expected = sums
        .get(&key.to_ascii_lowercase())
        .ok_or_else(|| anyhow!("{CHECKSUMS_ASSET} is missing entry for {key}"))?;
    let actual = sha256_file(path)?;
    if !actual.eq_ignore_ascii_case(expected) {
        bail!("Staged {key} failed SHA-256 verification: expected {expected}, got {actual}");
    }
    Ok(())
}

fn swap_binary(target: &Path, staged: &Path) -> std::io::Result<()> {
    let file_name = target
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid target path"))?
        .to_string_lossy();
    let old_path = target.with_file_name(format!("{file_name}.old"));

    if old_path.exists() {
        let _ = fs::remove_file(&old_path);
    }

    let had_existing = target.exists();
    if had_existing {
        fs::rename(target, &old_path)?;
    }

    if let Err(e) = fs::copy(staged, target) {
        if had_existing {
            let _ = fs::rename(&old_path, target);
        }
        return Err(e);
    }
    Ok(())
}

/// Re-verifies staged files against `SHA256SUMS.txt` and atomically swaps `current_exe`
/// (migrating to `BAKLauncher.exe` when staged) and sibling CLI binary (`bakl.exe` / `akos.exe`).
pub fn apply_staged_update(version: &str, state_dir: &Path, current_exe: &Path) -> Result<PathBuf> {
    let dir = update_dir(state_dir, version);
    let sums_path = dir.join(CHECKSUMS_ASSET);

    let sums_text = fs::read_to_string(&sums_path)
        .with_context(|| format!("Staged checksums missing at {}", sums_path.display()))?;
    let sums = parse_sha256sums(&sums_text);
    let (hdr_gui, hdr_cli) = parse_sha256sums_manifest(&sums_text);

    let launcher_name = hdr_gui
        .filter(|n| dir.join(n).is_file())
        .or_else(|| {
            LAUNCHER_CANDIDATES
                .iter()
                .copied()
                .find(|n| dir.join(n).is_file())
                .map(str::to_string)
        })
        .ok_or_else(|| anyhow!("No staged launcher binary found in {}", dir.display()))?;
    let launcher_staged = dir.join(&launcher_name);

    let cli_name = hdr_cli
        .filter(|n| dir.join(n).is_file())
        .or_else(|| {
            CLI_CANDIDATES
                .iter()
                .copied()
                .find(|n| dir.join(n).is_file())
                .map(str::to_string)
        });

    verify_staged_file(&launcher_staged, &sums, &launcher_name)?;
    if let Some(ref cname) = cli_name {
        verify_staged_file(&dir.join(cname), &sums, cname)?;
    }

    let install_dir = current_exe.parent();
    let cur_name = current_exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    let next_exe = if let (Some(idir), false) = (install_dir, cur_name.eq_ignore_ascii_case(&launcher_name)) {
        let old_path = current_exe.with_file_name(format!("{cur_name}.old"));
        if old_path.exists() {
            let _ = fs::remove_file(&old_path);
        }
        let target_new = idir.join(&launcher_name);
        if let Err(e) = fs::rename(current_exe, &old_path) {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                bail!(
                    "Cannot update {} because the folder is read-only or protected. Please download the new release manually from GitHub Releases.",
                    current_exe.display()
                );
            }
            return Err(anyhow!("Failed to back up {}: {e}", current_exe.display()));
        }
        if let Err(e) = fs::copy(&launcher_staged, &target_new) {
            let _ = fs::rename(&old_path, current_exe);
            return Err(anyhow!("Failed to install {}: {e}", target_new.display()));
        }
        target_new
    } else {
        if let Err(e) = swap_binary(current_exe, &launcher_staged) {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                bail!(
                    "Cannot update {} because the folder is read-only or protected. Please download the new release manually from GitHub Releases.",
                    current_exe.display()
                );
            }
            return Err(anyhow!(
                "Failed to replace {}: {e}",
                current_exe.display()
            ));
        }
        current_exe.to_path_buf()
    };

    if let (Some(idir), Some(ref cname)) = (install_dir, cli_name) {
        let cli_staged = dir.join(cname);
        let cli_target = idir.join(cname);
        // If the CLI binary is currently running/locked by another process, leave it untouched.
        let _ = swap_binary(&cli_target, &cli_staged);
        // Keep legacy akos.exe updated if present so existing desktop shortcuts keep working.
        if !cname.eq_ignore_ascii_case(CLI_ASSET) {
            let legacy_cli = idir.join(CLI_ASSET);
            if legacy_cli.is_file() {
                let _ = swap_binary(&legacy_cli, &cli_staged);
            }
        }
    }

    Ok(next_exe)
}

/// Best-effort cleanup of any `*.exe.old` backups created during a previous self-update.
pub fn cleanup_old_binaries(current_exe: &Path) {
    let Some(dir) = current_exe.parent() else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".exe.old"))
        {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "akos_self_update_{label}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_stable_semver("1.1.0"), Some((1, 1, 0)));
        assert_eq!(parse_stable_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_stable_semver("V2.0.10"), Some((2, 0, 10)));
        assert_eq!(parse_stable_semver("v1.2.3-beta.1"), None);
        assert_eq!(parse_stable_semver("1.2.3+build.5"), None);
        assert_eq!(parse_stable_semver("1.2"), None);
        assert_eq!(parse_stable_semver("abc"), None);

        assert!(is_newer("v1.1.1", "1.1.0"));
        assert!(is_newer("v1.2.0", "1.1.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("v1.1.0", "1.1.0"));
        assert!(!is_newer("v1.0.9", "1.1.0"));
        assert!(!is_newer("v2.0.0-rc.1", "1.1.0"));
    }

    #[test]
    fn sha256sums_parsing() {
        let text = "\
# comment
ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789  akos-launcher.exe
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *akos.exe

badline
";
        let map = parse_sha256sums(text);
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get("akos-launcher.exe").map(String::as_str),
            Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
        );
        assert_eq!(
            map.get("akos.exe").map(String::as_str),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
    }

    #[test]
    fn github_release_json_parsing() {
        let draft = r#"{"tag_name":"v1.2.0","draft":true,"prerelease":false,"assets":[]}"#;
        assert_eq!(parse_github_release(draft).unwrap(), None);

        let pre = r#"{"tag_name":"v1.2.0","draft":false,"prerelease":true,"assets":[]}"#;
        assert_eq!(parse_github_release(pre).unwrap(), None);

        let ok = r#"{
            "tag_name": "v1.2.0",
            "html_url": "https://github.com/sadi9166/Better-Aura-Kingdom-Launcher/releases/tag/v1.2.0",
            "body": "Notes",
            "draft": false,
            "prerelease": false,
            "assets": [
                {"name": "akos-launcher.exe", "browser_download_url": "https://example/launcher"},
                {"name": "AKOS.EXE", "browser_download_url": "https://example/cli"},
                {"name": "SHA256SUMS.txt", "browser_download_url": "https://example/sums"}
            ]
        }"#;
        let rel = parse_github_release(ok).unwrap().unwrap();
        assert_eq!(rel.version, "1.2.0");
        assert_eq!(rel.launcher_url.as_deref(), Some("https://example/launcher"));
        assert_eq!(rel.cli_url.as_deref(), Some("https://example/cli"));
        assert_eq!(rel.checksums_url.as_deref(), Some("https://example/sums"));
    }

    #[test]
    fn prefs_roundtrip() {
        let state = temp_dir("prefs");
        assert_eq!(load_prefs(&state), UpdatePrefs::default());

        let prefs = UpdatePrefs {
            mode: UpdateMode::AutoDownload,
            skipped_version: Some("1.2.0".to_string()),
        };
        save_prefs(&state, &prefs).unwrap();
        assert_eq!(load_prefs(&state), prefs);

        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn apply_staged_update_swaps_and_verifies() {
        let root = temp_dir("swap");
        let state = root.join("state");
        let install = root.join("install");
        fs::create_dir_all(&install).unwrap();

        let cur_launcher = install.join(LAUNCHER_ASSET);
        let cur_cli = install.join(CLI_ASSET);
        fs::write(&cur_launcher, b"old-launcher").unwrap();
        fs::write(&cur_cli, b"old-cli").unwrap();

        let staged = update_dir(&state, "1.2.0");
        fs::create_dir_all(&staged).unwrap();
        let new_launcher = staged.join(LAUNCHER_ASSET);
        let new_cli = staged.join(CLI_ASSET);
        fs::write(&new_launcher, b"new-launcher-bytes").unwrap();
        fs::write(&new_cli, b"new-cli-bytes").unwrap();

        let h_launcher = sha256_file(&new_launcher).unwrap();
        let h_cli = sha256_file(&new_cli).unwrap();
        fs::write(
            staged.join(CHECKSUMS_ASSET),
            format!("{h_launcher}  {LAUNCHER_ASSET}\n{h_cli}  {CLI_ASSET}\n"),
        )
        .unwrap();

        // Corrupt hash must fail without touching current binaries.
        let bad_sums = format!("{}  {LAUNCHER_ASSET}\n{h_cli}  {CLI_ASSET}\n", "0".repeat(64));
        fs::write(staged.join(CHECKSUMS_ASSET), bad_sums).unwrap();
        assert!(apply_staged_update("1.2.0", &state, &cur_launcher).is_err());
        assert_eq!(fs::read(&cur_launcher).unwrap(), b"old-launcher");
        assert_eq!(fs::read(&cur_cli).unwrap(), b"old-cli");

        // Valid hash swaps both binaries and writes .old backups.
        fs::write(
            staged.join(CHECKSUMS_ASSET),
            format!("{h_launcher}  {LAUNCHER_ASSET}\n{h_cli}  {CLI_ASSET}\n"),
        )
        .unwrap();
        apply_staged_update("1.2.0", &state, &cur_launcher).unwrap();
        assert_eq!(fs::read(&cur_launcher).unwrap(), b"new-launcher-bytes");
        assert_eq!(fs::read(&cur_cli).unwrap(), b"new-cli-bytes");
        assert_eq!(
            fs::read(install.join("akos-launcher.exe.old")).unwrap(),
            b"old-launcher"
        );
        assert_eq!(
            fs::read(install.join("akos.exe.old")).unwrap(),
            b"old-cli"
        );

        cleanup_old_binaries(&cur_launcher);
        assert!(!install.join("akos-launcher.exe.old").exists());
        assert!(!install.join("akos.exe.old").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_github_release_prefers_new_names_and_falls_back() {
        let both = r#"{
            "tag_name": "v2.5.0",
            "html_url": "https://example/r",
            "body": "",
            "draft": false,
            "prerelease": false,
            "assets": [
                {"name": "akos-launcher.exe", "browser_download_url": "https://example/old-l"},
                {"name": "BAKLauncher.exe", "browser_download_url": "https://example/new-l"},
                {"name": "akos.exe", "browser_download_url": "https://example/old-c"},
                {"name": "bakl.exe", "browser_download_url": "https://example/new-c"},
                {"name": "SHA256SUMS.txt", "browser_download_url": "https://example/sums"}
            ]
        }"#;
        let rel = parse_github_release(both).unwrap().unwrap();
        assert_eq!(rel.launcher_asset_name.as_deref(), Some("BAKLauncher.exe"));
        assert_eq!(rel.launcher_url.as_deref(), Some("https://example/new-l"));
        assert_eq!(rel.cli_asset_name.as_deref(), Some("bakl.exe"));
        assert_eq!(rel.cli_url.as_deref(), Some("https://example/new-c"));
    }

    #[test]
    fn apply_staged_update_migrates_legacy_exe_to_baklauncher() {
        let root = temp_dir("migrate");
        let state = root.join("state");
        let install = root.join("install");
        fs::create_dir_all(&install).unwrap();

        let cur_launcher = install.join("akos-launcher.exe");
        let cur_cli = install.join("akos.exe");
        fs::write(&cur_launcher, b"old-launcher").unwrap();
        fs::write(&cur_cli, b"old-cli").unwrap();

        let staged = update_dir(&state, "2.5.0");
        fs::create_dir_all(&staged).unwrap();
        let new_l = staged.join("BAKLauncher.exe");
        let new_c = staged.join("bakl.exe");
        fs::write(&new_l, b"new-bak-launcher").unwrap();
        fs::write(&new_c, b"new-bak-cli").unwrap();
        let hl = sha256_file(&new_l).unwrap();
        let hc = sha256_file(&new_c).unwrap();
        fs::write(
            staged.join(CHECKSUMS_ASSET),
            format!("{hl}  BAKLauncher.exe\n{hc}  bakl.exe\n"),
        )
        .unwrap();

        let next = apply_staged_update("2.5.0", &state, &cur_launcher).unwrap();
        assert_eq!(next, install.join("BAKLauncher.exe"));
        assert_eq!(fs::read(&next).unwrap(), b"new-bak-launcher");
        assert_eq!(fs::read(install.join("bakl.exe")).unwrap(), b"new-bak-cli");
        // Legacy akos.exe is also updated for existing desktop shortcuts.
        assert_eq!(fs::read(&cur_cli).unwrap(), b"new-bak-cli");
        assert!(install.join("akos-launcher.exe.old").is_file());

        cleanup_old_binaries(&next);
        assert!(!install.join("akos-launcher.exe.old").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sha256sums_manifest_header_resolves_arbitrary_future_rename() {
        let txt = "# gui=CustomLauncher.exe\n# cli=custom-cli.exe\n# bad=../evil.exe\n";
        assert_eq!(
            parse_sha256sums_manifest(txt),
            (
                Some("CustomLauncher.exe".to_string()),
                Some("custom-cli.exe".to_string())
            )
        );
        assert_eq!(
            parse_sha256sums_manifest("# gui=../traversal.exe\n# cli=dir/bad.exe\n"),
            (None, None)
        );

        let root = temp_dir("future_rename");
        let state = root.join("state");
        let install = root.join("install");
        fs::create_dir_all(&install).unwrap();

        let cur_launcher = install.join("BAKLauncher.exe");
        fs::write(&cur_launcher, b"old-bak").unwrap();

        let staged = update_dir(&state, "3.0.0");
        fs::create_dir_all(&staged).unwrap();
        let new_l = staged.join("CustomLauncher.exe");
        let new_c = staged.join("custom-cli.exe");
        fs::write(&new_l, b"future-gui").unwrap();
        fs::write(&new_c, b"future-cli").unwrap();
        let hl = sha256_file(&new_l).unwrap();
        let hc = sha256_file(&new_c).unwrap();
        fs::write(
            staged.join(CHECKSUMS_ASSET),
            format!(
                "# gui=CustomLauncher.exe\n# cli=custom-cli.exe\n{hl}  CustomLauncher.exe\n{hc}  custom-cli.exe\n"
            ),
        )
        .unwrap();

        let next = apply_staged_update("3.0.0", &state, &cur_launcher).unwrap();
        assert_eq!(next, install.join("CustomLauncher.exe"));
        assert_eq!(fs::read(&next).unwrap(), b"future-gui");
        assert_eq!(fs::read(install.join("custom-cli.exe")).unwrap(), b"future-cli");
        assert!(install.join("BAKLauncher.exe.old").is_file());

        cleanup_old_binaries(&next);
        assert!(!install.join("BAKLauncher.exe.old").exists());
        let _ = fs::remove_dir_all(&root);
    }
}

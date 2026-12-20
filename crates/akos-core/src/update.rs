//! Update planning and application.
//!
//! Safety model: nothing in the game folder changes until every download has been fetched and
//! validated into the staging folder and every new file (`*.akos-tmp`) has been fully built next
//! to its target. The commit is then a series of same-volume renames, preceded by a backup and a
//! PENDING marker (both in the *state* folder, never relative to the working directory) so that a
//! crash is rolled back by `recover`. `pkg.idx` is renamed last: it is what commits the update.

use crate::idx::{self, pkg_name, Index, Rec, Sp, PKG_LIMIT, RECORD};
use crate::net::Source;
use crate::{package, proc, verify, Event, Sink};
use anyhow::{bail, ensure, Context, Result};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const TMP: &str = "akos-tmp";
const KEEP_BACKUPS: usize = 3;

pub struct Config {
    pub game: PathBuf,
    pub state: PathBuf,
    pub threads: usize,
    /// Refuse to write while the game or official launcher runs. Only tests turn this off.
    pub check_running: bool,
}

#[derive(Clone, Debug)]
pub struct Item {
    /// Path as written in the server list (backslashes, original case).
    pub path: String,
    /// True if it goes into a pkg, false if it is a loose file.
    pub pack: bool,
    pub size: u32,
    pub crc: u32,
}

#[derive(Debug)]
pub struct Plan {
    pub version: String,
    pub items: Vec<Item>,
    /// The server has a different Launcher.exe.
    pub launcher_update: bool,
    /// Number of entries in `deletions_list`.
    pub deletions: usize,
    /// Validated paths from `delfilelist.txt` (empty if already recorded in `delFileHistory.txt`).
    pub deletions_list: Vec<String>,
    /// CRC-32C of the fetched `delfilelist.txt` when it has not yet been applied.
    pub deletions_crc: Option<u32>,
}

#[derive(Debug)]
pub struct Outcome {
    pub applied: usize,
    pub failed: Vec<(String, String)>,
    pub backup: Option<PathBuf>,
}

fn pool(n: usize) -> Result<rayon::ThreadPool> {
    Ok(rayon::ThreadPoolBuilder::new().num_threads(n).build()?)
}

fn is_sound(key: &str) -> bool {
    key.ends_with(".wav") || key.ends_with(".ogg") // the official launcher skips their CRC
}

fn safe_path(p: &str) -> bool {
    !p.is_empty() && !p.split(['\\', '/']).any(|c| c == "..") && !p.contains(':') && !p.starts_with(['\\', '/'])
}

fn on_disk(game: &Path, p: &str) -> PathBuf {
    game.join(p.replace('\\', "/"))
}

pub(crate) fn tmp_of(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".");
    s.push(TMP);
    PathBuf::from(s)
}

/// Returns true if `delFileHistory.txt` already contains `crc` (written as `<crc>l\r\n`).
pub fn history_has_crc(text: &str, crc: u32) -> bool {
    text.lines().any(|line| {
        let digits: String = line.trim().chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse::<u32>().ok() == Some(crc)
    })
}

/// Parses `delfilelist.txt`, skipping blank lines and `"0"` sentinel lines, validating each path.
pub fn parse_delfilelist(raw: &[u8]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for line in String::from_utf8_lossy(raw).lines() {
        let t = line.trim();
        if t.is_empty() || t == "0" {
            continue;
        }
        ensure!(safe_path(t), "unsafe path in delfilelist.txt: {t}");
        out.push(t.to_string());
    }
    Ok(out)
}

const LIST_NAMES: [&str; 5] = [
    "FileList",
    "TranslateFileList_US",
    "TranslateFileList_FR",
    "TranslateFileList_DE",
    "TranslateFileList_ES",
];

/// Server list: key (lower-case path) -> (path, size, crc).
pub type Listed = BTreeMap<String, (String, u32, u32)>;

fn parse_list_lines(text: &[u8], listed: &mut Listed) -> Result<()> {
    for line in String::from_utf8_lossy(text).lines().skip(1) {
        // name:timestamp:size:crc -- the name may itself contain ':' only in theory, so split from the right
        let f: Vec<&str> = line.trim().rsplitn(4, ':').collect();
        if f.len() != 4 {
            continue;
        }
        ensure!(safe_path(f[3]), "unsafe path in list: {}", f[3]);
        listed.insert(f[3].to_lowercase(), (f[3].to_string(), f[1].parse()?, f[0].parse()?));
    }
    Ok(())
}

fn load_lists(src: &dyn Source, ver: &str) -> Result<Listed> {
    let mut listed = Listed::new();
    for name in LIST_NAMES {
        let raw = match src.fetch(&format!("{ver}/_GameData{name}.txt")) {
            Ok(r) => r,
            Err(_) if name != "FileList" => continue, // not every server publishes every language
            Err(e) => return Err(e.context(name.to_string())),
        };
        let text = package::open(&raw, "")?.plain;
        parse_list_lines(&text, &mut listed)?;
    }
    Ok(listed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LooseIssue {
    Missing,
    Corrupted,
}

#[derive(Debug, Clone)]
pub struct LooseFailure {
    pub path: String,
    pub kind: LooseIssue,
    pub detail: String,
}

#[derive(Debug)]
pub struct LooseReport {
    pub total: usize,
    pub failures: Vec<LooseFailure>,
    pub secs: f64,
}

/// Verifies all non-skipped loose files listed in `listed` against size and CRC-32C
/// (skipping CRC on `.wav`/`.ogg`, matching the official launcher).
/// Uses a single I/O thread on rotational HDDs.
pub fn verify_loose(cfg: &Config, listed: &Listed, ev: Sink) -> Result<LooseReport> {
    let start = std::time::Instant::now();
    ev(Event::Stage("Verifying loose files…"));
    let loose: Vec<&String> = listed
        .iter()
        .filter(|(k, (path, _, _))| *k != "launcher.exe" && !is_skipped(path) && !is_packed(path))
        .map(|(k, _)| k)
        .collect();
    let total = loose.len();
    let io_threads = if crate::io::sequential_pkg_io(crate::io::detect_drive(&cfg.game)) {
        1
    } else {
        cfg.threads
    };
    let done = AtomicUsize::new(0);
    let last_tick = std::sync::atomic::AtomicU64::new(0);
    let failures: Vec<LooseFailure> = pool(io_threads)?.install(|| {
        loose
            .par_iter()
            .filter_map(|&k| {
                let (path, size, crc) = &listed[k];
                let res = loose_state(&on_disk(&cfg.game, path), *size, *crc, is_sound(k));
                let d = done.fetch_add(1, Relaxed) + 1;
                let now = start.elapsed().as_millis() as u64;
                let l = last_tick.load(Relaxed);
                if d == total || (now >= l + 100 && last_tick.compare_exchange(l, now, Relaxed, Relaxed).is_ok()) {
                    ev(Event::Progress { done: d, total });
                    ev(Event::File(path));
                }
                match res {
                    Disk::Good => None,
                    Disk::Missing => Some(LooseFailure {
                        path: path.clone(),
                        kind: LooseIssue::Missing,
                        detail: "missing on disk".into(),
                    }),
                    Disk::Bad => Some(LooseFailure {
                        path: path.clone(),
                        kind: LooseIssue::Corrupted,
                        detail: format!("size/CRC mismatch (expected {size} bytes, crc {crc:08x})"),
                    }),
                }
            })
            .collect()
    });
    for f in &failures {
        ev(Event::Failed { path: &f.path, why: &f.detail });
    }
    Ok(LooseReport { total, failures, secs: start.elapsed().as_secs_f64() })
}

/// Fetches the live manifest from the patch server and verifies all non-skipped loose files.
/// Fails cleanly if the server is unreachable (matching the official launcher's online-only behavior).
pub fn verify_loose_live(cfg: &Config, src: &dyn Source, ev: Sink) -> Result<LooseReport> {
    let version = String::from_utf8(src.fetch("CompressionGameData/version.txt")?)?
        .trim()
        .to_string();
    ensure!(!version.is_empty() && version.bytes().all(|c| c.is_ascii_digit()), "unexpected version.txt");
    let listed = load_lists(src, &version)?;
    verify_loose(cfg, &listed, ev)
}

#[derive(PartialEq)]
enum Disk {
    Good,
    Bad,
    Missing,
}

fn loose_state(path: &Path, size: u32, crc: u32, skip_crc: bool) -> Disk {
    let Ok(meta) = fs::metadata(path) else { return Disk::Missing };
    if meta.len() != size as u64 {
        return Disk::Bad;
    }
    if skip_crc {
        return Disk::Good;
    }
    let Ok(mut f) = fs::File::open(path) else { return Disk::Bad };
    let (mut buf, mut c) = (vec![0u8; 1 << 20], 0u32);
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => c = crc32c::crc32c_append(c, &buf[..n]),
            Err(_) => return Disk::Bad,
        }
    }
    if c == crc { Disk::Good } else { Disk::Bad }
}

/// Directories that the official launcher keeps loose on disk (never packed).
/// From `Launcher.exe` (`FUN_0043b840`, map at `this + 0x1ac`).
const LOOSE_DIRS: &[&str] = &[
    r"\bgm",
    r"\data\miles",
    r"\data\shader",
    r"\data\shader\dx9",
    r"\microsoft.vc80.crt",
    r"\shaders",
    r"\shaders\dx9 shaders",
    r"\shaders\dx9 shaders\generated",
    r"\shaders\dx9 shaders\generated\nistandardmaterial",
    r"\shaders\nistandardmaterial",
    r"\sound",
    r"\font",
    r"\ui",
    r"\movies",
    r"\xtrap",
    r"\avital",
    r"\uidata\fonts",
    r"\bearer",
    r"\iconengines",
    r"\imageformats",
    r"\platforms",
    r"\position",
    r"\printsupport",
    r"\res",
    r"\resources",
    r"\styles",
    r"\translations",
    r"\res\drawable\video",
    r"\res\drawable\video\runingcat_png",
    r"\res\drawable-de",
    r"\res\drawable-en",
    r"\res\drawable-fr",
    r"\res\drawable-id",
    r"\res\drawable-ja",
    r"\res\drawable-ko",
    r"\res\drawable-pt",
    r"\res\drawable-th",
    r"\res\drawable-vi",
    r"\res\drawable-zh-rcn",
    r"\connects",
    r"\xlsdksetup",
    r"\xigncode",
];

/// Directories ignored by the official launcher (`FUN_0043b840`, map at `this + 0x1ec`).
const SKIP_DIRS: &[&str] = &[r"\shaders", r"\xtrap"];

/// Specific files ignored by the official launcher (`FUN_0043b840`, map at `this + 0x1cc`).
const SKIP_FILES: &[&str] = &[
    "gamedatafilelist.txt",
    "_launcher.exe",
    "launcher.exe",
    "mustdata.txt",
];

/// Normalizes a client-relative path to lowercase with `\` separators and splits `(dir, filename)`,
/// where `dir` has no leading or trailing `\`.
fn split_norm(path: &str) -> (String, String) {
    let norm = path.replace('/', "\\").to_lowercase();
    let trimmed = norm.trim_matches('\\');
    match trimmed.rfind('\\') {
        Some(i) => (trimmed[..i].to_string(), trimmed[i + 1..].to_string()),
        None => (String::new(), trimmed.to_string()),
    }
}

/// True if the official launcher ignores this path during update checks (`FUN_0043a2d0`).
pub fn is_skipped(path: &str) -> bool {
    let (dir, name) = split_norm(path);
    let full = if dir.is_empty() { name.clone() } else { format!("{dir}\\{name}") };
    if SKIP_FILES.contains(&full.as_str()) {
        return true;
    }
    if !dir.is_empty() && SKIP_DIRS.contains(&format!("\\{dir}").as_str()) {
        return true;
    }
    false
}

/// True if the official launcher stores this path inside `pkg/*.pkg`, false if loose on disk.
/// From `Launcher.exe` (`FUN_0043b840` + `FUN_0043a2d0`).
pub fn is_packed(path: &str) -> bool {
    let (dir, name) = split_norm(path);
    if name == "map.nif" {
        return true;
    }
    if dir.is_empty() {
        return false;
    }
    !LOOSE_DIRS.contains(&format!("\\{dir}").as_str())
}

/// Compares the install with the server. `repair` holds lower-case paths known to be damaged.
pub fn plan(cfg: &Config, src: &dyn Source, repair: &HashSet<String>, ev: Sink) -> Result<Plan> {
    ev(Event::Stage("Comparing files…"));
    let version = String::from_utf8(src.fetch("CompressionGameData/version.txt")?)?.trim().to_string();
    ensure!(!version.is_empty() && version.bytes().all(|c| c.is_ascii_digit()), "unexpected version.txt");
    let listed = load_lists(src, &version)?;

    let (deletions_list, deletions_crc) = match src.fetch(&format!("{version}/delfilelist.txt")) {
        Ok(raw) => {
            let crc = crc32c::crc32c(&raw);
            let hist = fs::read_to_string(cfg.game.join("delFileHistory.txt")).unwrap_or_default();
            if history_has_crc(&hist, crc) {
                (Vec::new(), None)
            } else {
                let list = parse_delfilelist(&raw)?;
                if list.is_empty() { (Vec::new(), None) } else { (list, Some(crc)) }
            }
        }
        Err(_) => (Vec::new(), None),
    };
    let deletions = deletions_list.len();

    let idx = Index::parse(fs::read(cfg.game.join("pkg/pkg.idx")).context("cannot read pkg.idx")?)?;
    let by_key: HashMap<String, usize> = idx.iter().enumerate().map(|(i, r)| (r.key(), i)).collect();

    // Check all non-skipped loose files (plus launcher.exe to warn about upstream updates) in parallel.
    let others: Vec<&String> = listed
        .iter()
        .filter(|(k, (path, _, _))| *k == "launcher.exe" || (!is_skipped(path) && !is_packed(path)))
        .map(|(k, _)| k)
        .collect();
    let done = AtomicUsize::new(0);
    let io_threads = if crate::io::sequential_pkg_io(crate::io::detect_drive(&cfg.game)) {
        1
    } else {
        cfg.threads
    };
    let state: HashMap<&String, Disk> = pool(io_threads)?.install(|| {
        others
            .par_iter()
            .map(|&k| {
                let (path, size, crc) = &listed[k];
                let s = loose_state(&on_disk(&cfg.game, path), *size, *crc, is_sound(k));
                let d = done.fetch_add(1, Relaxed) + 1;
                if d % 64 == 0 {
                    ev(Event::Progress { done: d, total: others.len() });
                }
                (k, s)
            })
            .collect()
    });

    let mut items = Vec::new();
    let mut launcher_update = false;
    let is_official_bin = proc::running_as_official_launcher();
    for (k, (path, size, crc)) in &listed {
        if k == "launcher.exe" {
            if state.get(k) != Some(&Disk::Good) {
                launcher_update = true;
                // Since our binary is akos-launcher.exe, Launcher.exe is not locked on disk:
                // update it as a normal loose fallback (never spawning -noreborn) so the next
                // check reports 0 files needed instead of a stuck Update button.
                if !is_official_bin {
                    items.push(Item { path: path.clone(), pack: false, size: *size, crc: *crc });
                }
            }
            continue;
        }
        if is_skipped(path) {
            continue;
        }
        let pack = is_packed(path);
        if pack {
            let needs_update = match by_key.get(k) {
                Some(&i) => {
                    let r = idx.rec(i);
                    r.size() as u32 != *size || r.crc() != *crc || repair.contains(k)
                }
                None => true,
            };
            if needs_update {
                items.push(Item { path: path.clone(), pack: true, size: *size, crc: *crc });
            }
        } else if state[k] != Disk::Good {
            items.push(Item { path: path.clone(), pack: false, size: *size, crc: *crc });
        }
    }
    if launcher_update {
        if is_official_bin {
            ev(Event::Note("Running as Launcher.exe; skipping self-overwrite."));
        } else {
            ev(Event::Note("A new official Launcher.exe is available and will be updated as a fallback (never executed automatically)."));
        }
    }
    if deletions > 0 {
        ev(Event::Note(&format!("{deletions} files scheduled for deletion from delfilelist.txt.")));
    }
    Ok(Plan { version, items, launcher_update, deletions, deletions_list, deletions_crc })
}

// ---- repair list (paths found damaged by a scan) ----

fn repair_file(state: &Path) -> PathBuf {
    state.join("repair.txt")
}

pub fn load_repair(state: &Path) -> HashSet<String> {
    fs::read_to_string(repair_file(state)).map(|t| t.lines().map(str::to_lowercase).collect()).unwrap_or_default()
}

pub fn save_repair(state: &Path, paths: &[String]) -> Result<()> {
    fs::create_dir_all(state)?;
    if paths.is_empty() {
        let _ = fs::remove_file(repair_file(state));
        return Ok(());
    }
    fs::write(repair_file(state), paths.join("\n"))?;
    Ok(())
}

// ---- crash recovery ----

pub(crate) fn pending_file(state: &Path) -> PathBuf {
    state.join("PENDING")
}

pub fn pending(cfg: &Config) -> bool {
    pending_file(&cfg.state).exists()
}

/// Writes through a temporary file so the target is never left half written.
pub(crate) fn replace(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let tmp = tmp_of(path);
    let mut f = fs::File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    fs::rename(&tmp, path).with_context(|| format!("cannot replace {}", path.display()))
}

/// Manifest: first line = game folder, then `old <rel>` (backed up) or `new <rel>` (did not exist).
pub(crate) fn rollback(backup: &Path) -> Result<()> {
    let m = fs::read_to_string(backup.join("manifest.txt"))?;
    let mut lines = m.lines();
    let game = PathBuf::from(lines.next().context("empty manifest")?);
    for l in lines {
        let (kind, rel) = l.split_once(' ').context("bad manifest")?;
        let target = game.join(rel);
        if kind == "old" {
            replace(&target, &fs::read(backup.join("files").join(rel))?)?;
        } else if target.exists() {
            fs::remove_file(&target)?;
        }
    }
    Ok(())
}

/// Restores the files of an interrupted update. Returns true if something was restored.
pub fn recover(cfg: &Config) -> Result<bool> {
    let p = pending_file(&cfg.state);
    if !p.exists() {
        return Ok(false);
    }
    ensure!(!(cfg.check_running && proc::running()), "an update was interrupted; close the game and the official launcher, then try again");
    rollback(Path::new(fs::read_to_string(&p)?.trim()))?;
    fs::remove_file(&p)?;
    Ok(true)
}

// ---- apply ----

struct Staged {
    record: Vec<u8>,
    file: PathBuf,
}

struct PkgWriter {
    file: fs::File,
    len: usize,
}

fn open_writer(pkgdir: &Path, n: u32, extend_live: bool) -> Result<PkgWriter> {
    let live = pkgdir.join(pkg_name(n));
    let tmp = tmp_of(&live);
    if extend_live && live.exists() {
        fs::copy(&live, &tmp)?;
    } else {
        fs::File::create(&tmp)?;
    }
    let file = fs::OpenOptions::new().append(true).open(&tmp)?;
    let len = file.metadata()?.len() as usize;
    Ok(PkgWriter { file, len })
}

fn remove_tmps(game: &Path, rels: &[String]) {
    for r in rels {
        let _ = fs::remove_file(tmp_of(&game.join(r)));
    }
}

/// Downloads, validates, builds and commits. Call `recover` first; `plan` must be fresh.
pub fn apply(cfg: &Config, src: &dyn Source, plan: &Plan, ev: Sink) -> Result<Outcome> {
    ensure!(!pending(cfg), "an interrupted update has not been recovered yet");
    if plan.items.is_empty() && plan.deletions_list.is_empty() {
        return Ok(Outcome { applied: 0, failed: vec![], backup: None });
    }
    let game = &cfg.game;
    let pkgdir = game.join("pkg");

    // 1. Download + validate into staging (bounded memory: one file per worker thread).
    let staging = cfg.state.join("staging");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;
    let got: Vec<Result<Staged>> = if plan.items.is_empty() {
        Vec::new()
    } else {
        ev(Event::Stage("Downloading updates…"));
        let finished = AtomicUsize::new(0);
        let total = plan.items.len();
        pool(cfg.threads)?.install(|| {
            plan.items
                .par_iter()
                .enumerate()
                .map(|(i, it)| {
                    let r = (|| -> Result<Staged> {
                        let cut = it.path.rfind('\\').map_or(0, |i| i + 1);
                        let rel = format!("{}/{}_{}", plan.version, it.path[..cut].replace('\\', "/"), &it.path[cut..]);
                        let pkg = package::open(&src.fetch(&rel)?, &it.path)?;
                        ensure!(
                            pkg.plain.len() == it.size as usize && crc32c::crc32c(&pkg.plain) == it.crc,
                            "does not match the server list"
                        );
                        let file = staging.join(format!("{i}.bin"));
                        fs::write(&file, if it.pack { &pkg.stored } else { &pkg.plain })?;
                        Ok(Staged { record: pkg.record, file })
                    })();
                    ev(Event::Progress { done: finished.fetch_add(1, Relaxed) + 1, total });
                    r
                })
                .collect()
        })
    };
    let failed: Vec<(String, String)> = plan
        .items
        .iter()
        .zip(&got)
        .filter_map(|(it, g)| g.as_ref().err().map(|e| (it.path.clone(), format!("{e:#}"))))
        .collect();
    for (p, why) in &failed {
        ev(Event::Failed { path: p, why });
    }

    // 2. Build every new file next to its target.
    ev(Event::Stage("Preparing updates…"));
    let idx = Index::parse(fs::read(pkgdir.join("pkg.idx"))?)?;
    let mut sp = Sp::parse(&fs::read(pkgdir.join("pkg.sp"))?)?;
    let by_key: HashMap<String, usize> = idx.iter().enumerate().map(|(i, r)| (r.key(), i)).collect();
    let mut cur = sp.newest().context("empty pkg.sp")?;
    let mut writer: Option<PkgWriter> = None;
    let mut touched: Vec<u32> = Vec::new();
    let mut next_id = idx.max_id() + 1;
    let (mut removed, mut added): (HashSet<usize>, Vec<Vec<u8>>) = (HashSet::new(), Vec::new());
    let mut loose: Vec<String> = Vec::new();
    let mut delete_loose: Vec<String> = Vec::new();
    let mut applied = 0usize;

    // Official order (FUN_0043a020): process delfilelist.txt before applying new/updated files.
    // For each line: remove from pkg.idx first (marking pkg.sp dirty); else delete loose file if
    // it exists on disk; else silently ignore.
    for path in &plan.deletions_list {
        let lower = path.to_lowercase();
        if let Some(&i) = by_key.get(&lower) {
            if removed.insert(i) {
                if let Some(entry) = sp.0.get_mut(&idx.rec(i).pkg()) {
                    entry.1 = 1;
                }
            }
        } else if on_disk(game, path).is_file() {
            delete_loose.push(path.replace('\\', "/"));
        }
    }
    let record_history = plan.deletions_crc.filter(|_| failed.is_empty());

    let build = (|| -> Result<()> {
        for (it, g) in plan.items.iter().zip(&got) {
            let Ok(st) = g else { continue };
            let lower = it.path.to_lowercase();
            if !it.pack {
                if !failed.is_empty() && (lower == "packver.txt" || lower == "updatedate.txt") {
                    continue; // leave the version markers alone until everything else succeeded
                }
                let rel = it.path.replace('\\', "/");
                let tmp = tmp_of(&game.join(&rel));
                if let Some(p) = tmp.parent() {
                    fs::create_dir_all(p)?;
                }
                fs::copy(&st.file, &tmp)?;
                loose.push(rel);
                applied += 1;
                continue;
            }
            if let Some(&i) = by_key.get(&lower) {
                removed.insert(i);
                sp.0.get_mut(&idx.rec(i).pkg()).context("pkg missing from pkg.sp")?.1 = 1;
            }
            if writer.is_none() {
                writer = Some(open_writer(&pkgdir, cur, true)?);
                touched.push(cur);
            }
            if writer.as_ref().unwrap().len >= PKG_LIMIT {
                writer.as_ref().unwrap().file.sync_all()?;
                cur += 1;
                ensure!(!pkgdir.join(pkg_name(cur)).exists(), "{} already exists", pkg_name(cur));
                writer = Some(open_writer(&pkgdir, cur, false)?);
                touched.push(cur);
            }
            let w = writer.as_mut().unwrap();
            let data = fs::read(&st.file)?;
            let cut = it.path.rfind('\\').map_or(0, |i| i + 1);
            let (dir, file) = it.path.split_at(cut);
            ensure!(dir.len() < 260 && file.len() < 260, "name too long: {}", it.path);
            let mut r = vec![0u8; RECORD];
            for (o, v) in [(0, next_id), (4, w.len as u32), (0x0C, data.len() as u32), (0x248, cur)] {
                idx::put(&mut r, o, v);
            }
            for range in [0x10..0x14, 0x18..0x1C, 0x20..0x3C] {
                r[range.clone()].copy_from_slice(&st.record[range]);
            }
            r[0x3C..0x3C + file.len()].copy_from_slice(file.as_bytes());
            r[0x140..0x140 + dir.len()].copy_from_slice(dir.as_bytes());
            w.file.write_all(&data)?;
            w.len += data.len();
            sp.0.entry(cur).or_insert((0, 0)).0 = w.len as u32;
            added.push(r);
            next_id += 1;
            applied += 1;
        }
        if let Some(ref w) = writer {
            w.file.sync_all()?;
        }
        Ok(())
    })();

    let packed = !added.is_empty();
    let idx_changed = packed || !removed.is_empty();
    let mut targets: Vec<String> = loose.clone();
    if packed {
        targets.extend(touched.iter().map(|n| format!("pkg/{}", pkg_name(*n))));
    }
    if idx_changed {
        targets.push("pkg/pkg.sp".into());
        targets.push("pkg/pkg.idx".into());
    }
    let mut backup_rels: Vec<String> = targets.clone();
    backup_rels.extend(delete_loose.iter().cloned());
    if record_history.is_some() {
        backup_rels.push("delFileHistory.txt".into());
    }

    let cleanup = |targets: &[String]| {
        remove_tmps(game, targets);
        for n in &touched {
            let _ = fs::remove_file(tmp_of(&pkgdir.join(pkg_name(*n))));
        }
        let _ = fs::remove_dir_all(&staging);
    };
    if let Err(e) = build {
        cleanup(&targets);
        return Err(e.context("could not prepare the update; the game was not changed"));
    }
    if idx_changed {
        let new_idx = idx.build(&removed, &added);
        let (a, b) = (pkgdir.join("pkg.idx"), pkgdir.join("pkg.sp"));
        let write = |p: &Path, d: &[u8]| -> Result<()> {
            let mut f = fs::File::create(tmp_of(p))?;
            f.write_all(d)?;
            Ok(f.sync_all()?)
        };
        if let Err(e) = write(&a, &new_idx).and_then(|_| write(&b, &sp.to_bytes())) {
            cleanup(&targets);
            return Err(e.context("could not prepare the index; the game was not changed"));
        }
    }
    if applied == 0 && !idx_changed && delete_loose.is_empty() && record_history.is_none() {
        cleanup(&targets);
        return Ok(Outcome { applied: 0, failed, backup: None });
    }

    // 3. Commit: back up, mark pending, rename into place, re-verify what was added.
    ev(Event::Stage("Writing updates…"));
    if cfg.check_running && proc::running() {
        cleanup(&targets);
        bail!("close the game and the official launcher first");
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let backup = cfg.state.join("backups").join(format!("{}-{stamp}", plan.version));
    let game_abs = std::path::absolute(game)?;
    let mut manifest = format!("{}\n", game_abs.display());
    for rel in &backup_rels {
        let from = game.join(rel);
        if from.exists() {
            let to = backup.join("files").join(rel);
            fs::create_dir_all(to.parent().unwrap())?;
            fs::copy(&from, &to)?;
            manifest += &format!("old {rel}\n");
        } else {
            manifest += &format!("new {rel}\n");
        }
    }
    fs::create_dir_all(&cfg.state)?;
    replace(&backup.join("manifest.txt"), manifest.as_bytes())?;
    replace(&pending_file(&cfg.state), std::path::absolute(&backup)?.to_string_lossy().as_bytes())?;

    let commit = || -> Result<()> {
        for rel in &delete_loose {
            match fs::remove_file(game.join(rel)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e).with_context(|| format!("cannot delete {rel}")),
            }
        }
        for rel in &targets {
            let to = game.join(rel);
            fs::rename(tmp_of(&to), &to).with_context(|| format!("cannot replace {}", to.display()))?;
        }
        if let Some(crc) = record_history {
            let hist_path = game.join("delFileHistory.txt");
            let mut hist = fs::read_to_string(&hist_path).unwrap_or_default();
            if !hist.is_empty() && !hist.ends_with('\n') {
                hist.push_str("\r\n");
            }
            hist.push_str(&format!("{crc}l\r\n"));
            replace(&hist_path, hist.as_bytes())?;
        }
        if packed {
            ev(Event::Stage("Verifying written files…"));
            let mut by_pkg: BTreeMap<u32, Vec<&Vec<u8>>> = BTreeMap::new();
            for r in &added {
                by_pkg.entry(idx::get(r, 0x248)).or_default().push(r);
            }
            let mut out = Vec::new();
            for (n, recs) in by_pkg {
                let bytes = fs::read(pkgdir.join(pkg_name(n)))?;
                for r in recs {
                    verify::check_entry(&bytes, Rec(r), &mut out)
                        .map_err(|e| anyhow::anyhow!("{} failed verification after writing: {e}", Rec(r).path()))?;
                }
            }
        }
        Ok(())
    };
    if let Err(e) = commit() {
        let undone = rollback(&backup);
        remove_tmps(game, &targets);
        let _ = fs::remove_dir_all(&staging);
        undone.context("rollback failed too; run the launcher again to retry the restore")?;
        let _ = fs::remove_file(pending_file(&cfg.state));
        return Err(e.context("update failed and was rolled back"));
    }
    fs::remove_file(pending_file(&cfg.state))?;
    cleanup(&[]);
    prune_backups(&cfg.state.join("backups"));
    if loose.iter().any(|r| r.eq_ignore_ascii_case("launcher.exe")) {
        ev(Event::Note("Official Launcher.exe was updated upstream; if anything behaves unexpectedly, check for protocol changes."));
    }
    Ok(Outcome { applied, failed, backup: Some(backup) })
}

pub(crate) fn prune_backups(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut all: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    all.sort_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok());
    while all.len() > KEEP_BACKUPS {
        let _ = fs::remove_dir_all(all.remove(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_or_loose_matches_official() {
        assert!(!is_packed(r"bearer\qgenericbearer.dll"));
        assert!(!is_packed(r"data\MILES\mss32.dll"));
        assert!(is_packed(r"data\db\US\T_CardPVPFight.ini"));
        assert!(!is_packed("packver.txt"));
        assert!(is_packed("map.nif"));
        assert!(is_packed(r"sound\map.nif"));
        assert!(is_packed(r"biology\texture\M79699.dds"));
        assert!(!is_packed(r"platforms\qwindows.dll"));
        assert!(!is_packed(r"res\drawable-zh-rCN\logo.png"));
        assert!(!is_packed(r"XignCode\x3.xem"));
    }

    #[test]
    fn skip_rules_match_official() {
        assert!(is_skipped(r"shaders\foo.fx"));
        assert!(is_skipped(r"XTrap\a.dll"));
        assert!(is_skipped("Launcher.exe"));
        assert!(is_skipped("_Launcher.exe"));
        assert!(is_skipped("mustdata.txt"));
        assert!(is_skipped("GameDataFileList.txt"));
        assert!(!is_skipped(r"shaders\dx9 shaders\foo.fx"));
        assert!(!is_skipped(r"bearer\qgenericbearer.dll"));
    }

    #[test]
    fn history_crc_matching() {
        assert!(history_has_crc("12345l\r\n99999l\r\n", 12345));
        assert!(history_has_crc("4294967295\n", u32::MAX));
        assert!(!history_has_crc("123456l\r\n", 12345));
        assert!(!history_has_crc("", 0));
    }

    #[test]
    fn delfilelist_removes_pkg_and_loose_and_records_history() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("akos_del_{}_{nanos}", std::process::id()));
        let game = root.join("game");
        let state = root.join("state");
        fs::create_dir_all(game.join("pkg")).unwrap();

        // Build minimal pkg.idx with 2 records (one to delete, one to keep).
        let mut raw_idx = vec![0u8; idx::HEADER];
        raw_idx[260..269].copy_from_slice(b"PackVer01");
        let make_rec = |id: u32, dir: &str, name: &str, pkg: u32| {
            let mut r = vec![0u8; RECORD];
            idx::put(&mut r, 0, id);
            idx::put(&mut r, 0x248, pkg);
            idx::put(&mut r, 0x24C, 2);
            r[0x3C..0x3C + name.len()].copy_from_slice(name.as_bytes());
            r[0x140..0x140 + dir.len()].copy_from_slice(dir.as_bytes());
            r
        };
        raw_idx.extend_from_slice(&make_rec(1, "data\\", "delme.ini", 1));
        raw_idx.extend_from_slice(&make_rec(2, "data\\", "keep.ini", 1));
        fs::write(game.join("pkg/pkg.idx"), &raw_idx).unwrap();
        let sp_bytes: Vec<u8> = [1u32, 100, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        fs::write(game.join("pkg/pkg.sp"), &sp_bytes).unwrap();
        fs::write(game.join("pkg/pkg001.pkg"), vec![0u8; 100]).unwrap();
        fs::write(game.join("old_loose.txt"), b"bye").unwrap();

        let del_bytes = b"0\r\ndata\\delme.ini\r\nold_loose.txt\r\nmissing\\nope.txt\r\n";
        let crc = crc32c::crc32c(del_bytes);
        let list = parse_delfilelist(del_bytes).unwrap();
        assert_eq!(list.len(), 3);

        let cfg = Config { game: game.clone(), state, threads: 1, check_running: false };
        let plan = Plan {
            version: "2026122001".into(),
            items: vec![],
            launcher_update: false,
            deletions: list.len(),
            deletions_list: list,
            deletions_crc: Some(crc),
        };
        struct NoNet;
        impl Source for NoNet {
            fn fetch(&self, _: &str) -> Result<Vec<u8>> { anyhow::bail!("unexpected fetch") }
        }
        apply(&cfg, &NoNet, &plan, &crate::silent).unwrap();

        let new_idx = Index::parse(fs::read(game.join("pkg/pkg.idx")).unwrap()).unwrap();
        assert_eq!(new_idx.len(), 1);
        assert_eq!(new_idx.rec(0).name(), "keep.ini");
        let new_sp = Sp::parse(&fs::read(game.join("pkg/pkg.sp")).unwrap()).unwrap();
        assert_eq!(new_sp.0[&1].1, 1); // marked dirty
        assert!(!game.join("old_loose.txt").exists());
        let hist = fs::read_to_string(game.join("delFileHistory.txt")).unwrap();
        assert!(history_has_crc(&hist, crc));

        let _ = fs::remove_dir_all(&root);
    }
}

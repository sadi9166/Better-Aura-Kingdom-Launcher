//! Full CRC-32C verification of every pkg entry, in parallel. Read-only.

use crate::idx::{pkg_name, Index, Rec, Sp};
use crate::{inflate, Event, Sink};
use anyhow::{Context, Result};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

pub struct Failure {
    pub path: String,
    pub detail: String,
}

pub struct Report {
    pub total: usize,
    pub failures: Vec<Failure>,
    pub bytes: u64,
    pub secs: f64,
}

/// Ok(()) if the entry unpacks to the size and CRC-32C recorded in the index.
pub fn check_entry(pkg: &[u8], r: Rec<'_>, out: &mut Vec<u8>) -> Result<(), String> {
    let blob = r
        .offset()
        .checked_add(r.packed())
        .and_then(|end| pkg.get(r.offset()..end))
        .ok_or("entry lies outside the pkg file")?;
    if blob.len() < 3 || (blob[0] != 0x88 && blob[0] != 0x78) {
        return Err(format!("unexpected header {:02x?}", &blob[..blob.len().min(2)]));
    }
    inflate::inflate(&blob[2..], r.size(), out)?;
    let crc = crc32c::crc32c(out);
    if crc != r.crc() {
        return Err(format!("CRC mismatch: index {:08x}, data {:08x}", r.crc(), crc));
    }
    Ok(())
}

pub fn verify(pkg_dir: &Path, threads: usize, ev: Sink) -> Result<Report> {
    let start = Instant::now();
    let idx_path = pkg_dir.join("pkg.idx");
    let idx = Index::parse(std::fs::read(&idx_path).with_context(|| format!("cannot read {}", idx_path.display()))?)?;

    let mut groups: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, r) in idx.iter().enumerate() {
        if !r.is_blank() {
            groups.entry(r.pkg()).or_default().push(i);
        }
    }
    let total: usize = groups.values().map(Vec::len).sum();

    let drive = crate::io::detect_drive(pkg_dir);
    let sequential_reads = threads == 1 || (threads == 0 && crate::io::sequential_pkg_io(drive));
    if sequential_reads {
        ev(Event::Note("Rotational drive detected; reading PKGs sequentially while verifying entries in parallel."));
    }

    let (done, bytes, last_tick) = (AtomicUsize::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build()?;
    let check_group = |(&n, entries): (&u32, &Vec<usize>)| {
        let pkg = std::fs::read(pkg_dir.join(pkg_name(n)));
        entries
            .par_iter()
            .map_init(Vec::new, |out, &i| {
                let r = idx.rec(i);
                let result = match &pkg {
                    Ok(p) => check_entry(p, r, out),
                    Err(e) => Err(format!("cannot read pkg: {e}")),
                };
                let d = done.fetch_add(1, Relaxed) + 1;
                let now = start.elapsed().as_millis() as u64;
                let l = last_tick.load(Relaxed);
                if now >= l + 100 && last_tick.compare_exchange(l, now, Relaxed, Relaxed).is_ok() {
                    ev(Event::Progress { done: d, total });
                    ev(Event::File(&r.path()));
                }
                match result {
                    Ok(()) => {
                        bytes.fetch_add(r.size() as u64, Relaxed);
                        None
                    }
                    Err(why) => Some(Failure {
                        path: r.path(),
                        detail: format!("pkg{:03} @{} flags {:#x}: {why}", r.pkg(), r.offset(), r.flags()),
                    }),
                }
            })
            .flatten()
            .collect::<Vec<_>>()
    };
    let failures: Vec<Failure> = pool.install(|| {
        if sequential_reads {
            groups.iter().flat_map(check_group).collect()
        } else {
            groups.par_iter().flat_map(check_group).collect()
        }
    });
    ev(Event::Progress { done: total, total });
    for f in &failures {
        ev(Event::Failed { path: &f.path, why: &f.detail });
    }
    Ok(Report { total, failures, bytes: bytes.load(Relaxed), secs: start.elapsed().as_secs_f64() })
}

/// Returns stray `.pkg` files in `pkg_dir` not referenced by `pkg.sp` or `pkg.idx`
/// (always preserving `pkg.pkg` and ignoring `.akos-tmp` staging files).
/// Matches `Launcher.exe` (`FUN_0041a070`).
pub fn find_stray_pkgs(pkg_dir: &Path) -> Result<Vec<PathBuf>> {
    let idx = Index::parse(std::fs::read(pkg_dir.join("pkg.idx")).context("cannot read pkg.idx")?)?;
    let sp = Sp::parse(&std::fs::read(pkg_dir.join("pkg.sp")).context("cannot read pkg.sp")?)?;
    let mut valid: HashSet<String> = HashSet::new();
    valid.insert("pkg.pkg".into());
    for &n in sp.0.keys() {
        valid.insert(pkg_name(n).to_lowercase());
    }
    for r in idx.iter() {
        if !r.is_blank() {
            valid.insert(pkg_name(r.pkg()).to_lowercase());
        }
    }
    let mut strays = Vec::new();
    for entry in std::fs::read_dir(pkg_dir)? {
        let path = entry?.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let lower = name.to_lowercase();
        if lower.ends_with(".pkg") && !valid.contains(&lower) {
            strays.push(path);
        }
    }
    strays.sort();
    Ok(strays)
}

/// Deletes stray `.pkg` files reported by `find_stray_pkgs`.
pub fn clean_stray_pkgs(pkg_dir: &Path) -> Result<Vec<PathBuf>> {
    let strays = find_stray_pkgs(pkg_dir)?;
    let mut removed = Vec::new();
    for p in strays {
        match std::fs::remove_file(&p) {
            Ok(()) => removed.push(p),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("cannot delete stray {}", p.display())),
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::idx::{put, HEADER, RECORD};
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn finds_and_cleans_stray_pkgs() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("akos_stray_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();

        let mut raw = vec![0u8; HEADER];
        raw[260..269].copy_from_slice(b"PackVer01");
        let mut r = vec![0u8; RECORD];
        put(&mut r, 0, 1);
        put(&mut r, 0x248, 1);
        r[0x3C] = b'a';
        raw.extend_from_slice(&r);
        fs::write(dir.join("pkg.idx"), raw).unwrap();
        let sp: Vec<u8> = [1u32, 10, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        fs::write(dir.join("pkg.sp"), sp).unwrap();
        fs::write(dir.join("pkg.pkg"), b"").unwrap();
        fs::write(dir.join("pkg001.pkg"), b"").unwrap();
        fs::write(dir.join("pkg999.pkg"), b"").unwrap();
        fs::write(dir.join("pkg002.pkg.akos-tmp"), b"").unwrap();

        let found = find_stray_pkgs(&dir).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("pkg999.pkg"));

        let removed = clean_stray_pkgs(&dir).unwrap();
        assert_eq!(removed.len(), 1);
        assert!(dir.join("pkg.pkg").exists());
        assert!(dir.join("pkg001.pkg").exists());
        assert!(!dir.join("pkg999.pkg").exists());
        assert!(dir.join("pkg002.pkg.akos-tmp").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}

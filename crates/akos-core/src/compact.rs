//! Sequential PKG compaction to reclaim dead space flagged in `pkg.sp`.
//!
//! `Launcher.exe` never compacts PKGs; it leaves dead bytes in place when files are replaced or
//! deleted and only marks `pkg.sp[n].dirty = 1`. This module rewrites only dirty or bloated PKGs
//! **one at a time sequentially** (friendly to HDDs while staying fast on SSDs), keeping `pkg.sp`
//! contiguous `1..=N`, updating only each moved record's offset (`+0x04`), and committing through
//! the same backup + `PENDING` + `pkg.idx`-last + post-verify + rollback protocol as `update`.

use crate::idx::{self, pkg_name, Index, Rec, Sp, HEADER};
use crate::{proc, update, verify, Event, Sink};
use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct CompactPlan {
    pub dirty_pkgs: Vec<u32>,
    pub empty_pkgs: usize,
    pub bloated_only: usize,
    pub total_disk_bytes: u64,
    pub total_live_bytes: u64,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct CompactOutcome {
    pub compacted_pkgs: usize,
    pub reclaimed_bytes: u64,
    pub backup: Option<PathBuf>,
}

/// Inspects `pkg.idx`, `pkg.sp`, and on-disk `.pkg` sizes to find PKGs with reclaimable dead space.
pub fn plan(game: &Path) -> Result<CompactPlan> {
    plan_with_threshold(game, 0)
}

/// Like `plan`, but only selects PKGs whose reclaimable waste is at least `min_waste_bytes`.
pub fn plan_with_threshold(game: &Path, min_waste_bytes: u64) -> Result<CompactPlan> {
    let pkgdir = game.join("pkg");
    let idx = Index::parse(fs::read(pkgdir.join("pkg.idx")).context("cannot read pkg.idx")?)?;
    let sp = Sp::parse(&fs::read(pkgdir.join("pkg.sp")).context("cannot read pkg.sp")?)?;

    let mut live_by_pkg: BTreeMap<u32, u64> = BTreeMap::new();
    for r in idx.iter() {
        if !r.is_blank() {
            *live_by_pkg.entry(r.pkg()).or_default() += r.packed() as u64;
        }
    }

    let mut dirty_pkgs = Vec::new();
    let mut empty_pkgs = 0usize;
    let mut bloated_only = 0usize;
    let mut total_disk_bytes = 0u64;
    let mut total_live_bytes = 0u64;
    let mut reclaimable_bytes = 0u64;

    for (&n, &(_sp_size, dirty)) in &sp.0 {
        let disk_len = fs::metadata(pkgdir.join(pkg_name(n)))
            .map(|m| m.len())
            .unwrap_or(0);
        let live_bytes = live_by_pkg.get(&n).copied().unwrap_or(0);
        let waste = disk_len.saturating_sub(live_bytes);
        total_disk_bytes += disk_len;
        total_live_bytes += live_bytes;
        let candidate = if min_waste_bytes == 0 {
            dirty != 0 || waste > 0
        } else {
            (dirty != 0 || waste > 0) && waste >= min_waste_bytes
        };
        if candidate {
            dirty_pkgs.push(n);
            if live_bytes == 0 {
                empty_pkgs += 1;
            }
            if dirty == 0 && waste > 0 {
                bloated_only += 1;
            }
            reclaimable_bytes += waste;
        }
    }

    Ok(CompactPlan {
        dirty_pkgs,
        empty_pkgs,
        bloated_only,
        total_disk_bytes,
        total_live_bytes,
        reclaimable_bytes,
    })
}

/// Rewrites every dirty/bloated PKG sequentially into `*.akos-tmp`, backs up affected files,
/// renames atomically with `pkg.idx` last, post-verifies every compacted entry, and rolls back on
/// any failure.
pub fn apply(cfg: &update::Config, ev: Sink) -> Result<CompactOutcome> {
    apply_with_threshold(cfg, 0, ev)
}

/// Like `apply`, but only compacts PKGs whose reclaimable waste is at least `min_waste_bytes`.
pub fn apply_with_threshold(cfg: &update::Config, min_waste_bytes: u64, ev: Sink) -> Result<CompactOutcome> {
    ensure!(!update::pending(cfg), "an interrupted update has not been recovered yet");
    if cfg.check_running && proc::running() {
        bail!("close the game and the official launcher first");
    }

    let p = plan_with_threshold(&cfg.game, min_waste_bytes)?;
    if p.dirty_pkgs.is_empty() {
        return Ok(CompactOutcome { compacted_pkgs: 0, reclaimed_bytes: 0, backup: None });
    }

    let game = &cfg.game;
    let pkgdir = game.join("pkg");
    let idx = Index::parse(fs::read(pkgdir.join("pkg.idx")).context("cannot read pkg.idx")?)?;
    let mut sp = Sp::parse(&fs::read(pkgdir.join("pkg.sp")).context("cannot read pkg.sp")?)?;

    // Mutable copy of all records in original index order.
    let mut records: Vec<Vec<u8>> = idx.iter().map(|r| r.0.to_vec()).collect();
    let mut indices_by_pkg: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, r) in records.iter().enumerate() {
        let rec = Rec(r);
        if !rec.is_blank() {
            indices_by_pkg.entry(rec.pkg()).or_default().push(i);
        }
    }

    let mut targets: Vec<String> = p.dirty_pkgs.iter().map(|n| format!("pkg/{}", pkg_name(*n))).collect();
    targets.push("pkg/pkg.sp".into());
    targets.push("pkg/pkg.idx".into());

    let cleanup = |targets: &[String]| {
        for rel in targets {
            let _ = fs::remove_file(update::tmp_of(&game.join(rel)));
        }
    };

    ev(Event::Stage("Compacting PKG files…"));
    let total = p.dirty_pkgs.len();
    let mut reclaimed_bytes = 0u64;

    let build = (|| -> Result<()> {
        for (step, &n) in p.dirty_pkgs.iter().enumerate() {
            let name = pkg_name(n);
            ev(Event::File(&name));
            ev(Event::Progress { done: step, total });

            let live_path = pkgdir.join(&name);
            let tmp_path = update::tmp_of(&live_path);
            let old_len = fs::metadata(&live_path).map(|m| m.len()).unwrap_or(0);

            let mut idxs = indices_by_pkg.remove(&n).unwrap_or_default();
            idxs.sort_by_key(|&i| Rec(&records[i]).offset());

            let mut out_file = fs::File::create(&tmp_path)
                .with_context(|| format!("cannot create {}", tmp_path.display()))?;
            let mut new_offset = 0usize;

            if !idxs.is_empty() {
                let src = fs::read(&live_path)
                    .with_context(|| format!("cannot read {}", live_path.display()))?;
                for &i in &idxs {
                    let old_off = Rec(&records[i]).offset();
                    let packed = Rec(&records[i]).packed();
                    let slice = old_off
                        .checked_add(packed)
                        .and_then(|end| src.get(old_off..end))
                        .with_context(|| {
                            format!("{} lies outside {name} (@{old_off}+{packed})", Rec(&records[i]).path())
                        })?;
                    out_file.write_all(slice)?;
                    idx::put(&mut records[i], 0x04, new_offset as u32);
                    new_offset += packed;
                }
            }
            out_file.sync_all()?;
            sp.0.insert(n, (new_offset as u32, 0));
            reclaimed_bytes += old_len.saturating_sub(new_offset as u64);
        }
        ev(Event::Progress { done: total, total });

        let mut new_idx = Vec::with_capacity(HEADER + records.len() * idx::RECORD);
        new_idx.extend_from_slice(idx.header());
        for r in &records {
            new_idx.extend_from_slice(r);
        }
        let write_tmp = |path: &Path, data: &[u8]| -> Result<()> {
            let mut f = fs::File::create(update::tmp_of(path))?;
            f.write_all(data)?;
            Ok(f.sync_all()?)
        };
        write_tmp(&pkgdir.join("pkg.sp"), &sp.to_bytes())?;
        write_tmp(&pkgdir.join("pkg.idx"), &new_idx)?;
        Ok(())
    })();

    if let Err(e) = build {
        cleanup(&targets);
        return Err(e.context("compaction failed while preparing; the game was not changed"));
    }

    // Commit atomically: backup, PENDING marker, rename with pkg.idx last, post-verify, rollback on error.
    ev(Event::Stage("Writing compacted PKGs…"));
    if cfg.check_running && proc::running() {
        cleanup(&targets);
        bail!("close the game and the official launcher first");
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs();
    let backup = cfg.state.join("backups").join(format!("compact-{stamp}"));
    let game_abs = std::path::absolute(game)?;
    let mut manifest = format!("{}\n", game_abs.display());
    for rel in &targets {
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
    update::replace(&backup.join("manifest.txt"), manifest.as_bytes())?;
    update::replace(&update::pending_file(&cfg.state), std::path::absolute(&backup)?.to_string_lossy().as_bytes())?;

    let commit = || -> Result<()> {
        for rel in &targets {
            let to = game.join(rel);
            fs::rename(update::tmp_of(&to), &to)
                .with_context(|| format!("cannot replace {}", to.display()))?;
        }
        ev(Event::Stage("Verifying compacted PKGs…"));
        let mut out = Vec::new();
        for &n in &p.dirty_pkgs {
            let live_path = pkgdir.join(pkg_name(n));
            let live_entries: Vec<&Vec<u8>> = records
                .iter()
                .filter(|r| !Rec(r).is_blank() && Rec(r).pkg() == n)
                .collect();
            if live_entries.is_empty() {
                continue;
            }
            let bytes = fs::read(&live_path)?;
            for r in live_entries {
                verify::check_entry(&bytes, Rec(r), &mut out).map_err(|e| {
                    anyhow::anyhow!("{} failed verification after compaction: {e}", Rec(r).path())
                })?;
            }
        }
        Ok(())
    };

    if let Err(e) = commit() {
        let undone = update::rollback(&backup);
        cleanup(&targets);
        undone.context("rollback failed too; run the launcher again to retry the restore")?;
        let _ = fs::remove_file(update::pending_file(&cfg.state));
        return Err(e.context("compaction failed and was rolled back"));
    }
    fs::remove_file(update::pending_file(&cfg.state))?;
    update::prune_backups(&cfg.state.join("backups"));

    Ok(CompactOutcome { compacted_pkgs: p.dirty_pkgs.len(), reclaimed_bytes, backup: Some(backup) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// Stored-block deflate (BTYPE=00, BFINAL=1) with 64KB zlib header `88 1C`.
    fn deflate_stored(plain: &[u8]) -> Vec<u8> {
        let len = plain.len() as u16;
        let mut out = vec![0x88, 0x1C, 0x01]; // zlib header + final stored block
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(plain);
        out
    }

    fn make_rec(id: u32, offset: usize, packed: usize, crc: u32, size: usize, pkg: u32, dir: &str, name: &str, pos: usize) -> Vec<u8> {
        let mut r = vec![0u8; idx::RECORD];
        idx::put(&mut r, 0x00, id);
        idx::put(&mut r, 0x04, offset as u32);
        idx::put(&mut r, 0x08, pos as u32);
        idx::put(&mut r, 0x0C, packed as u32);
        idx::put(&mut r, 0x10, crc);
        idx::put(&mut r, 0x38, size as u32);
        idx::put(&mut r, 0x248, pkg);
        idx::put(&mut r, 0x24C, 2);
        r[0x3C..0x3C + name.len()].copy_from_slice(name.as_bytes());
        r[0x140..0x140 + dir.len()].copy_from_slice(dir.as_bytes());
        r
    }

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("akos_compact_{tag}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(d.join("game/pkg")).unwrap();
        d
    }

    #[test]
    fn compacts_dirty_pkg_and_preserves_verification() {
        let root = temp_root("live");
        let game = root.join("game");
        let state = root.join("state");
        let p1 = b"hello aura kingdom";
        let p2 = b"second entry payload!";
        let b1 = deflate_stored(p1);
        let b2 = deflate_stored(p2);

        // Layout: [b1][64 bytes dead space][b2]
        let dead = vec![0xAAu8; 64];
        let mut pkg1 = Vec::new();
        pkg1.extend_from_slice(&b1);
        pkg1.extend_from_slice(&dead);
        let off2 = pkg1.len();
        pkg1.extend_from_slice(&b2);
        fs::write(game.join("pkg/pkg001.pkg"), &pkg1).unwrap();

        let mut raw_idx = vec![0u8; HEADER];
        raw_idx[260..269].copy_from_slice(b"PackVer01");
        raw_idx.extend_from_slice(&make_rec(1, 0, b1.len(), crc32c::crc32c(p1), p1.len(), 1, "data\\", "one.txt", HEADER));
        raw_idx.extend_from_slice(&make_rec(2, off2, b2.len(), crc32c::crc32c(p2), p2.len(), 1, "data\\", "two.txt", HEADER + idx::RECORD));
        fs::write(game.join("pkg/pkg.idx"), &raw_idx).unwrap();
        let sp: Vec<u8> = [1u32, pkg1.len() as u32, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
        fs::write(game.join("pkg/pkg.sp"), &sp).unwrap();

        let p = plan(&game).unwrap();
        assert_eq!(p.dirty_pkgs, vec![1]);
        assert_eq!(p.reclaimable_bytes, 64);

        let cfg = update::Config { game: game.clone(), state, threads: 1, check_running: false };
        let out = apply(&cfg, &crate::silent).unwrap();
        assert_eq!(out.compacted_pkgs, 1);
        assert_eq!(out.reclaimed_bytes, 64);
        assert!(!update::pending(&cfg));

        let new_len = fs::metadata(game.join("pkg/pkg001.pkg")).unwrap().len();
        assert_eq!(new_len, (b1.len() + b2.len()) as u64);
        let new_sp = Sp::parse(&fs::read(game.join("pkg/pkg.sp")).unwrap()).unwrap();
        assert_eq!(new_sp.0[&1], (new_len as u32, 0));

        let rep = verify::verify(&game.join("pkg"), 1, &crate::silent).unwrap();
        assert_eq!(rep.total, 2);
        assert!(rep.failures.is_empty());

        let after = plan(&game).unwrap();
        assert!(after.dirty_pkgs.is_empty());
        assert_eq!(after.reclaimable_bytes, 0);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn compacts_empty_dirty_pkg_to_zero_bytes() {
        let root = temp_root("empty");
        let game = root.join("game");
        let state = root.join("state");

        fs::write(game.join("pkg/pkg001.pkg"), vec![0x55u8; 128]).unwrap();
        let mut raw_idx = vec![0u8; HEADER];
        raw_idx[260..269].copy_from_slice(b"PackVer01");
        fs::write(game.join("pkg/pkg.idx"), &raw_idx).unwrap();
        let sp: Vec<u8> = [1u32, 128, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
        fs::write(game.join("pkg/pkg.sp"), &sp).unwrap();

        let cfg = update::Config { game: game.clone(), state, threads: 1, check_running: false };
        let out = apply(&cfg, &crate::silent).unwrap();
        assert_eq!(out.compacted_pkgs, 1);
        assert_eq!(out.reclaimed_bytes, 128);
        assert_eq!(fs::metadata(game.join("pkg/pkg001.pkg")).unwrap().len(), 0);
        let new_sp = Sp::parse(&fs::read(game.join("pkg/pkg.sp")).unwrap()).unwrap();
        assert_eq!(new_sp.0[&1], (0, 0));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn threshold_filters_small_waste_and_preserves_trailing_empty_pkg() {
        let root = temp_root("threshold");
        let game = root.join("game");
        let state = root.join("state");

        let p1 = b"live payload";
        let b1 = deflate_stored(p1);
        let mut pkg1 = b1.clone();
        pkg1.extend_from_slice(&vec![0xBBu8; 32]); // 32 bytes waste (below threshold)
        fs::write(game.join("pkg/pkg001.pkg"), &pkg1).unwrap();
        fs::write(game.join("pkg/pkg002.pkg"), vec![0xCCu8; 256]).unwrap(); // trailing empty pkg

        let mut raw_idx = vec![0u8; HEADER];
        raw_idx[260..269].copy_from_slice(b"PackVer01");
        raw_idx.extend_from_slice(&make_rec(1, 0, b1.len(), crc32c::crc32c(p1), p1.len(), 1, "data\\", "one.txt", HEADER));
        fs::write(game.join("pkg/pkg.idx"), &raw_idx).unwrap();
        let sp: Vec<u8> = [1u32, pkg1.len() as u32, 1, 2, 256, 0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        fs::write(game.join("pkg/pkg.sp"), &sp).unwrap();

        let p = plan_with_threshold(&game, 100).unwrap();
        assert_eq!(p.dirty_pkgs, vec![2]);
        assert_eq!(p.empty_pkgs, 1);
        assert_eq!(p.bloated_only, 1);
        assert_eq!(p.reclaimable_bytes, 256);

        let cfg = update::Config { game: game.clone(), state, threads: 1, check_running: false };
        let out = apply_with_threshold(&cfg, 100, &crate::silent).unwrap();
        assert_eq!(out.compacted_pkgs, 1);
        assert_eq!(out.reclaimed_bytes, 256);

        // pkg001 untouched; trailing empty pkg002 stays contiguous in pkg.sp at 0 bytes
        assert_eq!(fs::metadata(game.join("pkg/pkg001.pkg")).unwrap().len(), pkg1.len() as u64);
        assert_eq!(fs::metadata(game.join("pkg/pkg002.pkg")).unwrap().len(), 0);
        let new_sp = Sp::parse(&fs::read(game.join("pkg/pkg.sp")).unwrap()).unwrap();
        assert_eq!(new_sp.0.len(), 2);
        assert_eq!(new_sp.0[&2], (0, 0));

        let _ = fs::remove_dir_all(&root);
    }
}

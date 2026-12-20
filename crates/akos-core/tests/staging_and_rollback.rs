//! Integration tests covering staged updates with `#` download failures, `delfilelist.txt`
//! execution & `delFileHistory.txt` deferral, interrupted-update rollback recovery, and
//! threshold-filtered PKG compaction with disk-savings verification.

use akos_core::idx::{self, Index, Sp, HEADER, RECORD};
use akos_core::net::Source;
use akos_core::update::{self, Config, Item, Plan};
use akos_core::{compact, silent, verify};
use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Stored-block deflate (BTYPE=00, BFINAL=1) with 64KB zlib header `88 1C`.
fn deflate_stored(plain: &[u8]) -> Vec<u8> {
    let len = plain.len() as u16;
    let mut out = vec![0x88, 0x1C, 0x01];
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&(!len).to_le_bytes());
    out.extend_from_slice(plain);
    out
}

fn make_record(
    id: u32,
    offset: usize,
    packed: usize,
    crc: u32,
    size: usize,
    pkg: u32,
    dir: &str,
    name: &str,
    pos: usize,
    counter: u32,
) -> Vec<u8> {
    let mut r = vec![0u8; RECORD];
    idx::put(&mut r, 0x00, id);
    idx::put(&mut r, 0x04, offset as u32);
    idx::put(&mut r, 0x08, pos as u32);
    idx::put(&mut r, 0x0C, packed as u32);
    idx::put(&mut r, 0x10, crc);
    idx::put(&mut r, 0x38, size as u32);
    idx::put(&mut r, 0x248, pkg);
    idx::put(&mut r, 0x24C, counter);
    r[0x3C..0x3C + name.len()].copy_from_slice(name.as_bytes());
    r[0x140..0x140 + dir.len()].copy_from_slice(dir.as_bytes());
    r
}

fn make_download(path: &str, plain: &[u8]) -> Vec<u8> {
    let stored = deflate_stored(plain);
    let cut = path.rfind('\\').map_or(0, |i| i + 1);
    let (dir, name) = path.split_at(cut);
    let crc = crc32c::crc32c(plain);
    let mut raw = vec![0u8; HEADER];
    raw[260..269].copy_from_slice(b"PackVer01");
    let rec = make_record(1, 0, stored.len(), crc, plain.len(), 0, dir, name, HEADER, 1);
    raw.extend_from_slice(&rec);
    raw.extend_from_slice(&stored);
    raw
}

fn temp_root(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("akos_stage_{tag}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(d.join("game/pkg")).unwrap();
    d
}

fn seed_two_entry_game(game: &Path) -> (Vec<u8>, Vec<u8>) {
    let p1 = b"keep me intact";
    let p2 = b"delete me via delfilelist";
    let b1 = deflate_stored(p1);
    let b2 = deflate_stored(p2);

    let mut pkg1 = Vec::new();
    pkg1.extend_from_slice(&b1);
    let off2 = pkg1.len();
    pkg1.extend_from_slice(&b2);
    fs::write(game.join("pkg/pkg001.pkg"), &pkg1).unwrap();

    let mut raw_idx = vec![0u8; HEADER];
    raw_idx[260..269].copy_from_slice(b"PackVer01");
    raw_idx.extend_from_slice(&make_record(
        1, 0, b1.len(), crc32c::crc32c(p1), p1.len(), 1, "data\\", "keep.txt", HEADER, 2,
    ));
    raw_idx.extend_from_slice(&make_record(
        2, off2, b2.len(), crc32c::crc32c(p2), p2.len(), 1, "data\\", "delme.txt", HEADER + RECORD, 2,
    ));
    fs::write(game.join("pkg/pkg.idx"), &raw_idx).unwrap();
    let sp: Vec<u8> = [1u32, pkg1.len() as u32, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    fs::write(game.join("pkg/pkg.sp"), &sp).unwrap();

    let old_packver = b"2026121001\r\n".to_vec();
    fs::write(game.join("packver.txt"), &old_packver).unwrap();
    fs::write(game.join("old_loose.txt"), b"remove me").unwrap();
    (raw_idx, old_packver)
}

struct MockSource(HashMap<String, Vec<u8>>);
impl Source for MockSource {
    fn fetch(&self, rel: &str) -> Result<Vec<u8>> {
        self.0.get(rel).cloned().ok_or_else(|| anyhow!("HTTP 404: {rel}"))
    }
}

#[test]
fn staged_update_with_hash_failure_and_delfilelist() {
    let root = temp_root("hash_and_del");
    let game = root.join("game");
    let state = root.join("state");
    let (_orig_idx, old_packver) = seed_two_entry_game(&game);

    let new_ver = "2026122001";
    let new_packver = b"2026122001\r\n";
    let hash_payload = b"costume mesh bytes";
    let ok_payload = b"brand new packed file";

    let mut files = HashMap::new();
    files.insert(format!("{new_ver}/_packver.txt"), make_download("packver.txt", new_packver));
    files.insert(
        format!("{new_ver}/char/model/_ok.nif"),
        make_download(r"char\model\ok.nif", ok_payload),
    );
    // Intentionally omit char/model/_#B2065.nif to simulate CDN refusal.

    let del_raw = b"0\r\ndata\\delme.txt\r\nold_loose.txt\r\nmissing\\file.txt\r\n";
    let del_crc = crc32c::crc32c(del_raw);
    let del_list = update::parse_delfilelist(del_raw).unwrap();

    let cfg = Config { game: game.clone(), state, threads: 2, check_running: false };
    let items = vec![
        Item { path: "packver.txt".into(), pack: false, size: new_packver.len() as u32, crc: crc32c::crc32c(new_packver) },
        Item { path: r"char\model\ok.nif".into(), pack: true, size: ok_payload.len() as u32, crc: crc32c::crc32c(ok_payload) },
        Item { path: r"char\model\#B2065.nif".into(), pack: true, size: hash_payload.len() as u32, crc: crc32c::crc32c(hash_payload) },
    ];
    let plan = Plan {
        version: new_ver.into(),
        items: items.clone(),
        launcher_update: false,
        deletions: del_list.len(),
        deletions_list: del_list.clone(),
        deletions_crc: Some(del_crc),
    };

    // Pass 1: `#B2065.nif` fails.
    let out = update::apply(&cfg, &MockSource(files.clone()), &plan, &silent).unwrap();
    assert_eq!(out.failed.len(), 1);
    assert!(out.failed[0].0.contains("#B2065.nif"));
    assert!(!update::pending(&cfg));
    // packver.txt must stay at old version while any download failed.
    assert_eq!(fs::read(game.join("packver.txt")).unwrap(), old_packver);
    // delFileHistory.txt must NOT be recorded yet while any download failed.
    assert!(!game.join("delFileHistory.txt").exists());
    // delfilelist.txt still removed pkg entry & loose file and ignored missing file.
    let idx_after = Index::parse(fs::read(game.join("pkg/pkg.idx")).unwrap()).unwrap();
    assert!(!idx_after.iter().any(|r| r.key() == r"data\delme.txt"));
    assert!(idx_after.iter().any(|r| r.key() == r"char\model\ok.nif"));
    assert!(!game.join("old_loose.txt").exists());
    let sp_after = Sp::parse(&fs::read(game.join("pkg/pkg.sp")).unwrap()).unwrap();
    assert_eq!(sp_after.0[&1].1, 1);

    // Pass 2: `#B2065.nif` succeeds; packver.txt & delFileHistory.txt must now commit cleanly.
    files.insert(
        format!("{new_ver}/char/model/_#B2065.nif"),
        make_download(r"char\model\#B2065.nif", hash_payload),
    );
    let out2 = update::apply(&cfg, &MockSource(files), &plan, &silent).unwrap();
    assert!(out2.failed.is_empty());
    assert_eq!(fs::read(game.join("packver.txt")).unwrap(), new_packver);
    let hist = fs::read_to_string(game.join("delFileHistory.txt")).unwrap();
    assert!(update::history_has_crc(&hist, del_crc));

    let rep = verify::verify(&game.join("pkg"), 1, &silent).unwrap();
    assert!(rep.failures.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn interrupted_update_recovers_via_rollback() {
    let root = temp_root("rollback");
    let game = root.join("game");
    let state = root.join("state");
    let (orig_idx, orig_packver) = seed_two_entry_game(&game);

    let new_ver = "2026122001";
    let new_packver = b"2026122001\r\n";
    let ok_payload = b"update payload";
    let mut files = HashMap::new();
    files.insert(format!("{new_ver}/_packver.txt"), make_download("packver.txt", new_packver));
    files.insert(
        format!("{new_ver}/char/model/_ok.nif"),
        make_download(r"char\model\ok.nif", ok_payload),
    );

    let cfg = Config { game: game.clone(), state: state.clone(), threads: 1, check_running: false };
    let plan = Plan {
        version: new_ver.into(),
        items: vec![
            Item { path: "packver.txt".into(), pack: false, size: new_packver.len() as u32, crc: crc32c::crc32c(new_packver) },
            Item { path: r"char\model\ok.nif".into(), pack: true, size: ok_payload.len() as u32, crc: crc32c::crc32c(ok_payload) },
        ],
        launcher_update: false,
        deletions: 0,
        deletions_list: vec![],
        deletions_crc: None,
    };

    let out = update::apply(&cfg, &MockSource(files), &plan, &silent).unwrap();
    let backup = out.backup.expect("backup must be created");

    // Simulate a crash mid-commit by corrupting targets and restoring the PENDING marker.
    fs::write(game.join("pkg/pkg.idx"), b"corrupted").unwrap();
    fs::write(game.join("packver.txt"), b"corrupted").unwrap();
    fs::write(state.join("PENDING"), backup.to_string_lossy().as_bytes()).unwrap();
    assert!(update::pending(&cfg));

    let recovered = update::recover(&cfg).unwrap();
    assert!(recovered);
    assert!(!update::pending(&cfg));
    assert_eq!(fs::read(game.join("pkg/pkg.idx")).unwrap(), orig_idx);
    assert_eq!(fs::read(game.join("packver.txt")).unwrap(), orig_packver);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn compact_on_disposable_snapshot_subset() {
    // Read-only sanity check against the real snapshot if present (zero copying).
    let before = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/before-2026121701");
    if before.join("pkg/pkg.idx").exists() {
        let snap_plan = compact::plan_with_threshold(&before, 1_048_576).unwrap();
        assert!(!snap_plan.dirty_pkgs.is_empty());
        assert!(snap_plan.reclaimable_bytes > 100 * 1_048_576);
    }

    // Disposable multi-PKG compaction verifying actual disk savings & post-verify.
    let root = temp_root("compact_multi");
    let game = root.join("game");
    let state = root.join("state");
    let live1 = b"live entry in pkg001";
    let b1 = deflate_stored(live1);
    let dead_big = vec![0xAAu8; 1_200_000];
    let mut pkg1 = b1.clone();
    pkg1.extend_from_slice(&dead_big);
    fs::write(game.join("pkg/pkg001.pkg"), &pkg1).unwrap();

    // Small-waste pkg002 (< 1 MB) must be skipped by threshold.
    let live2 = b"live entry in pkg002";
    let b2 = deflate_stored(live2);
    let mut pkg2 = b2.clone();
    pkg2.extend_from_slice(&vec![0xBBu8; 128]);
    fs::write(game.join("pkg/pkg002.pkg"), &pkg2).unwrap();

    // Empty 1.5 MB dirty pkg003 must shrink to 0 bytes.
    let empty_bytes = vec![0xCCu8; 1_500_000];
    fs::write(game.join("pkg/pkg003.pkg"), &empty_bytes).unwrap();

    let mut raw_idx = vec![0u8; HEADER];
    raw_idx[260..269].copy_from_slice(b"PackVer01");
    raw_idx.extend_from_slice(&make_record(1, 0, b1.len(), crc32c::crc32c(live1), live1.len(), 1, "data\\", "one.txt", HEADER, 2));
    raw_idx.extend_from_slice(&make_record(2, 0, b2.len(), crc32c::crc32c(live2), live2.len(), 2, "data\\", "two.txt", HEADER + RECORD, 2));
    fs::write(game.join("pkg/pkg.idx"), &raw_idx).unwrap();
    let sp: Vec<u8> = [
        1u32, pkg1.len() as u32, 1,
        2u32, pkg2.len() as u32, 1,
        3u32, empty_bytes.len() as u32, 1,
    ]
    .iter()
    .flat_map(|v| v.to_le_bytes())
    .collect();
    fs::write(game.join("pkg/pkg.sp"), &sp).unwrap();

    let disk_before: u64 = (1..=3)
        .map(|n| fs::metadata(game.join(format!("pkg/pkg{n:03}.pkg"))).unwrap().len())
        .sum();

    let cfg = Config { game: game.clone(), state, threads: 1, check_running: false };
    let out = compact::apply_with_threshold(&cfg, 1_048_576, &silent).unwrap();
    assert_eq!(out.compacted_pkgs, 2);
    assert_eq!(out.reclaimed_bytes, (dead_big.len() + empty_bytes.len()) as u64);

    let disk_after: u64 = (1..=3)
        .map(|n| fs::metadata(game.join(format!("pkg/pkg{n:03}.pkg"))).unwrap().len())
        .sum();
    assert_eq!(disk_before - disk_after, out.reclaimed_bytes);

    let rep = verify::verify(&game.join("pkg"), 1, &silent).unwrap();
    assert_eq!(rep.total, 2);
    assert!(rep.failures.is_empty());

    let after_plan = compact::plan_with_threshold(&game, 1_048_576).unwrap();
    assert!(after_plan.dirty_pkgs.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn loose_file_full_scan_and_repair() {
    let root = temp_root("loose_scan");
    let game = root.join("game");
    let state = root.join("state");
    seed_two_entry_game(&game);

    let ver = "2026122001";
    let dll_good = b"good bearer dll bytes";
    let dll_bad = b"corrupted bearer!!";
    let ui_good = b"missing ui file payload";
    let sound_good = b"wav bytes";
    let packver = b"2026122001\r\n";

    // Seed loose files: corrupt bearer\qgenericbearer.dll and omit ui\my #file.txt.
    fs::create_dir_all(game.join("bearer")).unwrap();
    fs::write(game.join("bearer/qgenericbearer.dll"), dll_bad).unwrap();
    fs::create_dir_all(game.join("sound")).unwrap();
    fs::write(game.join("sound/fx.wav"), sound_good).unwrap();
    fs::write(game.join("packver.txt"), packver).unwrap();

    // Build manifest listing the loose files plus one packed file (data\keep.txt).
    let list_text = format!(
        "5\r\n\
        data\\keep.txt:0:{}:{}\r\n\
        bearer\\qgenericbearer.dll:0:{}:{}\r\n\
        ui\\my #file.txt:0:{}:{}\r\n\
        sound\\fx.wav:0:{}:{}\r\n\
        packver.txt:0:{}:{}\r\n",
        b"keep me intact".len(),
        crc32c::crc32c(b"keep me intact"),
        dll_good.len(),
        crc32c::crc32c(dll_good),
        ui_good.len(),
        crc32c::crc32c(ui_good),
        sound_good.len(),
        0u32, // sound CRC intentionally skipped by official launcher
        packver.len(),
        crc32c::crc32c(packver),
    );

    let mut files = HashMap::new();
    files.insert("CompressionGameData/version.txt".into(), ver.as_bytes().to_vec());
    files.insert(
        format!("{ver}/_GameDataFileList.txt"),
        make_download("GameDataFileList.txt", list_text.as_bytes()),
    );
    files.insert(
        format!("{ver}/bearer/_qgenericbearer.dll"),
        make_download(r"bearer\qgenericbearer.dll", dll_good),
    );
    files.insert(
        format!("{ver}/ui/_my #file.txt"),
        make_download(r"ui\my #file.txt", ui_good),
    );
    let src = MockSource(files);
    let cfg = Config { game: game.clone(), state: state.clone(), threads: 2, check_running: false };

    // Online loose scan flags both the corrupted DLL and the missing UI file without caching manifests.
    let rep = update::verify_loose_live(&cfg, &src, &silent).unwrap();
    assert_eq!(rep.total, 4); // bearer, ui, sound, packver (data\keep.txt is packed)
    assert_eq!(rep.failures.len(), 2);
    let dll_fail = rep.failures.iter().find(|f| f.path == r"bearer\qgenericbearer.dll").unwrap();
    assert_eq!(dll_fail.kind, update::LooseIssue::Corrupted);
    let ui_fail = rep.failures.iter().find(|f| f.path == r"ui\my #file.txt").unwrap();
    assert_eq!(ui_fail.kind, update::LooseIssue::Missing);
    assert!(!state.join("manifest").exists());

    // Unreachable patch server must fail cleanly (no offline/cached fallback).
    assert!(update::verify_loose_live(&cfg, &MockSource(HashMap::new()), &silent).is_err());

    // Repair via standard plan + apply flow.
    let plan = update::plan(&cfg, &src, &Default::default(), &silent).unwrap();
    assert_eq!(plan.items.len(), 2);
    let out = update::apply(&cfg, &src, &plan, &silent).unwrap();
    assert_eq!(out.applied, 2);
    assert!(out.failed.is_empty());

    // Post-repair loose scan reports 0 failures and verbatim bytes on disk.
    let clean = update::verify_loose_live(&cfg, &src, &silent).unwrap();
    assert!(clean.failures.is_empty());
    assert_eq!(fs::read(game.join("bearer/qgenericbearer.dll")).unwrap(), dll_good);
    assert_eq!(fs::read(game.join("ui/my #file.txt")).unwrap(), ui_good);

    let _ = fs::remove_dir_all(&root);
}

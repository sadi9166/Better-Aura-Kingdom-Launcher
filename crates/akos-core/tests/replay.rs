//! Replays the real 2026121701 patch onto the saved "before" snapshot (hard-linked, so no copying)
//! and checks the result against the official launcher's output. Skipped when the fixtures are absent.
//! The 8 `#` files were never downloadable, so they must show up as failures, not as a crash.

use akos_core::idx::Index;
use akos_core::net::Source;
use akos_core::update::{self, Config, Item, Plan};
use akos_core::{package, silent, verify};
use anyhow::Result;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const VER: &str = "2026121701";

struct Saved(PathBuf);
impl Source for Saved {
    fn fetch(&self, rel: &str) -> Result<Vec<u8>> {
        let sub = rel.split_once('/').map_or(rel, |x| x.1);
        Ok(fs::read(self.0.join(sub))?)
    }
}

fn samples() -> Option<PathBuf> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
    p.join("before-2026121701/pkg/pkg.idx").exists().then_some(p)
}

#[test]
fn replay_matches_official() {
    let Some(s) = samples() else { return eprintln!("fixtures missing, skipped") };
    let (before, patch, official) = (s.join("before-2026121701/pkg"), s.join(format!("patch-{VER}")), s.join("official-backup"));
    let work = s.join("_replay_game");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(work.join("pkg")).unwrap();
    for e in fs::read_dir(&before).unwrap() {
        let e = e.unwrap();
        fs::hard_link(e.path(), work.join("pkg").join(e.file_name())).unwrap();
    }

    let list = package::open(&fs::read(patch.join("_GameDataFileList.txt")).unwrap(), "").unwrap().plain;
    let idx = Index::parse(fs::read(before.join("pkg.idx")).unwrap()).unwrap();
    let have: HashMap<String, (usize, u32)> = idx.iter().map(|r| (r.key(), (r.size(), r.crc()))).collect();
    let mut items = Vec::new();
    for line in String::from_utf8_lossy(&list).lines().skip(1) {
        let f: Vec<&str> = line.trim().rsplitn(4, ':').collect();
        if f.len() != 4 { continue }
        let (path, size, crc): (&str, u32, u32) = (f[3], f[1].parse().unwrap(), f[0].parse().unwrap());
        let changed = match have.get(&path.to_lowercase()) {
            Some(&(s, c)) => s as u32 != size || c != crc,
            None => {
                let cut = path.rfind('\\').map_or(0, |i| i + 1);
                patch.join(path[..cut].replace('\\', "/")).join(format!("_{}", &path[cut..])).exists() || path.contains('#')
            }
        };
        if changed { items.push(Item { path: path.into(), pack: true, size, crc }) }
    }
    // Files the official launcher kept loose (not in its index) are out of scope for this pkg replay.
    let official_idx = Index::parse(fs::read(official.join("pkg.idx")).unwrap()).unwrap();
    let official_keys: std::collections::HashSet<String> = official_idx.iter().map(|r| r.key()).collect();
    items.retain(|i| official_keys.contains(&i.path.to_lowercase()));
    let hash_files = items.iter().filter(|i| i.path.contains('#')).count();
    assert!(items.len() > 100 && hash_files > 0, "unexpected fixture ({} items)", items.len());

    let cfg = Config { game: work.clone(), state: work.join("_state"), threads: 4, check_running: false };
    let plan = Plan { version: VER.into(), items: items.clone(), launcher_update: false, deletions: 0, deletions_list: vec![], deletions_crc: None };
    let out = update::apply(&cfg, &Saved(patch), &plan, &silent).unwrap();
    assert_eq!(out.failed.len(), hash_files, "only the # files may fail: {:?}", out.failed);
    assert_eq!(out.applied, items.len() - hash_files);
    assert!(!update::pending(&cfg));

    // Every entry of the resulting install must verify.
    let rep = verify::verify(&work.join("pkg"), 0, &silent).unwrap();
    assert!(rep.failures.is_empty(), "{} failures, first: {:?}", rep.failures.len(), rep.failures.first().map(|f| (&f.path, &f.detail)));

    // Records must agree with the official launcher's for every file we applied.
    let ours = Index::parse(fs::read(work.join("pkg/pkg.idx")).unwrap()).unwrap();
    let theirs = Index::parse(fs::read(official.join("pkg.idx")).unwrap()).unwrap();
    let off: HashMap<String, _> = theirs.iter().map(|r| (r.key(), r)).collect();
    let mut compared = 0;
    for r in ours.iter() {
        if let Some(o) = off.get(&r.key()) {
            assert_eq!((r.size(), r.crc(), r.flags()), (o.size(), o.crc(), o.flags()), "{}", r.path());
            compared += 1;
        }
    }
    assert!(compared > 120_000, "compared only {compared}");
    // a failed *replacement* keeps its old record; only failed new files are missing
    let missing_new = items.iter().filter(|i| i.path.contains('#') && !have.contains_key(&i.path.to_lowercase())).count();
    assert_eq!(ours.len() + missing_new, theirs.len(), "record count: ours {} before {} items {} hash {} missing_new {} applied {}", ours.len(), idx.len(), items.len(), hash_files, missing_new, out.applied);

    let _ = fs::remove_dir_all(&work);
}

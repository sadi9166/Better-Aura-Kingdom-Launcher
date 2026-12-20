//! `pkg.idx` (292-byte header + 592-byte records) and `pkg.sp`.

use anyhow::{ensure, Result};
use std::collections::{BTreeMap, HashSet};

pub const HEADER: usize = 292;
pub const RECORD: usize = 592;
/// A new pkg file is started once the newest one has reached this size (observed in the official launcher).
pub const PKG_LIMIT: usize = 10_240_000;
const MAGIC_AT: usize = 260;
const MAGIC: &[u8] = b"PackVer01";

pub fn get(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
pub fn put(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
pub fn cstr(b: &[u8]) -> String {
    String::from_utf8_lossy(b.split(|&c| c == 0).next().unwrap_or(b)).into_owned()
}

/// True if `b` starts a PackVer01 header (also used for downloaded single-file packages).
pub fn has_magic(b: &[u8]) -> bool {
    b.len() >= HEADER && b[MAGIC_AT..].starts_with(MAGIC)
}

/// Read-only view of one 592-byte record.
#[derive(Clone, Copy)]
pub struct Rec<'a>(pub &'a [u8]);

impl<'a> Rec<'a> {
    pub fn id(&self) -> u32 { get(self.0, 0x00) }
    pub fn offset(&self) -> usize { get(self.0, 0x04) as usize }
    pub fn packed(&self) -> usize { get(self.0, 0x0C) as usize }
    pub fn crc(&self) -> u32 { get(self.0, 0x10) }
    pub fn flags(&self) -> u32 { get(self.0, 0x18) }
    pub fn size(&self) -> usize { get(self.0, 0x38) as usize }
    pub fn pkg(&self) -> u32 { get(self.0, 0x248) }
    pub fn counter(&self) -> u32 { get(self.0, 0x24C) }
    pub fn name(&self) -> String { cstr(&self.0[0x3C..0x140]) }
    pub fn dir(&self) -> String { cstr(&self.0[0x140..0x244]) }
    pub fn path(&self) -> String { self.dir() + &self.name() }
    /// Lower-cased path, the key used to match the server lists.
    pub fn key(&self) -> String { self.path().to_lowercase() }
    /// Unused/placeholder record.
    pub fn is_blank(&self) -> bool { self.id() == u32::MAX || self.0[0x3C] == 0 }
}

pub struct Index {
    raw: Vec<u8>,
}

impl Index {
    pub fn parse(raw: Vec<u8>) -> Result<Index> {
        ensure!(has_magic(&raw), "not a PackVer01 index");
        ensure!((raw.len() - HEADER) % RECORD == 0, "pkg.idx size is not a whole number of records (truncated?)");
        Ok(Index { raw })
    }
    pub fn header(&self) -> &[u8] { &self.raw[..HEADER] }
    pub fn len(&self) -> usize { (self.raw.len() - HEADER) / RECORD }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
    pub fn rec(&self, i: usize) -> Rec<'_> { Rec(&self.raw[HEADER + i * RECORD..HEADER + (i + 1) * RECORD]) }
    pub fn iter(&self) -> impl Iterator<Item = Rec<'_>> { self.raw[HEADER..].chunks_exact(RECORD).map(Rec) }
    pub fn max_id(&self) -> u32 { self.iter().map(|r| r.id()).filter(|&i| i != u32::MAX).max().unwrap_or(0) }

    /// New index bytes: surviving records in order, then `added`, with positions and the
    /// shared counter at +0x24C rewritten the way the official launcher does.
    pub fn build(&self, removed: &HashSet<usize>, added: &[Vec<u8>]) -> Vec<u8> {
        let total = self.len() - removed.len() + added.len();
        let counter = (self.rec(0).counter() as usize + total).wrapping_sub(self.len()) as u32;
        let mut out = self.header().to_vec();
        let kept = self.iter().enumerate().filter(|(i, _)| !removed.contains(i)).map(|(_, r)| r.0.to_vec());
        for (i, mut r) in kept.chain(added.iter().cloned()).enumerate() {
            put(&mut r, 8, (HEADER + RECORD * i) as u32);
            put(&mut r, 0x24C, counter);
            out.extend_from_slice(&r);
        }
        out
    }
}

/// `pkg.sp`: for every pkg number, (size, "has unused space" flag).
pub struct Sp(pub BTreeMap<u32, (u32, u32)>);

impl Sp {
    pub fn parse(raw: &[u8]) -> Result<Sp> {
        ensure!(raw.len() % 12 == 0 && !raw.is_empty(), "unexpected pkg.sp");
        Ok(Sp(raw.chunks_exact(12).map(|e| (get(e, 0), (get(e, 4), get(e, 8)))).collect()))
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|(&n, &(s, d))| [n, s, d]).flat_map(u32::to_le_bytes).collect()
    }
    pub fn newest(&self) -> Option<u32> { self.0.keys().next_back().copied() }
}

pub fn pkg_name(n: u32) -> String { format!("pkg{n:03}.pkg") }

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(n: usize) -> Vec<u8> {
        let mut raw = vec![0u8; HEADER];
        raw[MAGIC_AT..MAGIC_AT + MAGIC.len()].copy_from_slice(MAGIC);
        for i in 0..n {
            let mut r = vec![0u8; RECORD];
            put(&mut r, 0, i as u32 + 1);
            put(&mut r, 0x24C, 100);
            r[0x3C] = b'a' + i as u8;
            raw.extend_from_slice(&r);
        }
        raw
    }

    #[test]
    fn rejects_truncated() {
        let mut raw = sample(2);
        raw.pop();
        assert!(Index::parse(raw).is_err());
    }

    #[test]
    fn build_rewrites_positions_and_counter() {
        let idx = Index::parse(sample(3)).unwrap();
        let mut added = vec![0u8; RECORD];
        added[0x3C] = b'z';
        let out = Index::parse(idx.build(&HashSet::from([1]), &[added])).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out.rec(2).name(), "z");
        assert_eq!(get(out.rec(2).0, 8), (HEADER + 2 * RECORD) as u32);
        assert_eq!(out.rec(0).counter(), 100); // 3 removed 1 added 1 -> net 0
    }

    #[test]
    fn sp_roundtrip() {
        let raw: Vec<u8> = [1u32, 10, 0, 2, 20, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
        let sp = Sp::parse(&raw).unwrap();
        assert_eq!(sp.newest(), Some(2));
        assert_eq!(sp.to_bytes(), raw);
    }
}

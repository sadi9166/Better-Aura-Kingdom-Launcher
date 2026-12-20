//! Downloaded packages: a PackVer01 header, one 592-byte record, then the entry's stored bytes
//! (optionally ZipCrypto-encrypted with the key from the official launcher).

use crate::idx::{get, has_magic, HEADER, RECORD};
use crate::inflate;
use anyhow::{anyhow, ensure, Result};

/// ZipCrypto password the official launcher uses for `data\` files.
pub const KEY: &[u8] = b"holy_elf";

pub struct Package {
    /// The 592-byte index record shipped with the download.
    pub record: Vec<u8>,
    /// Bytes exactly as stored in a pkg (zlib stream, already decrypted).
    pub stored: Vec<u8>,
    /// Decompressed file contents.
    pub plain: Vec<u8>,
}

/// The official launcher decrypts when the path contains `\data\` or is a `map.nif`.
pub fn needs_key(path: &str) -> bool {
    let p = format!("\\{}", path.to_lowercase().replace('/', "\\"));
    p.contains("\\data\\") || p.ends_with("map.nif")
}

pub fn zipcrypto(data: &mut [u8], password: &[u8]) {
    fn crc(k: u32, c: u8) -> u32 {
        let mut x = (k ^ c as u32) & 255;
        for _ in 0..8 {
            x = if x & 1 != 0 { (x >> 1) ^ 0xEDB8_8320 } else { x >> 1 };
        }
        (k >> 8) ^ x
    }
    let mut k = [0x1234_5678u32, 0x2345_6789, 0x3456_7890];
    let update = |k: &mut [u32; 3], c: u8| {
        k[0] = crc(k[0], c);
        k[1] = k[1].wrapping_add(k[0] & 255).wrapping_mul(0x0808_8405).wrapping_add(1);
        k[2] = crc(k[2], (k[1] >> 24) as u8);
    };
    for &c in password {
        update(&mut k, c);
    }
    for b in data {
        let t = (k[2] & 0xFFFD) | 2;
        *b ^= ((t ^ 1).wrapping_mul(t) >> 8) as u8;
        update(&mut k, *b);
    }
}

fn attempt(body: &[u8], record: &[u8], decrypt: bool) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut stored = body.to_vec();
    if decrypt {
        zipcrypto(&mut stored, KEY);
    }
    ensure!(stored.len() > 2 && (stored[0] == 0x78 || stored[0] == 0x88), "not a zlib stream");
    let mut plain = Vec::new();
    inflate::inflate(&stored[2..], get(record, 0x38) as usize, &mut plain).map_err(|e| anyhow!(e))?;
    ensure!(crc32c::crc32c(&plain) == get(record, 0x10), "CRC mismatch");
    Ok((stored, plain))
}

/// Parses and fully validates a download (size and CRC against its own record).
/// The path rule picks encrypted/plain first; the other way is tried as a fallback, which is
/// safe because the CRC must match either way.
pub fn open(raw: &[u8], path: &str) -> Result<Package> {
    ensure!(raw.len() > HEADER + RECORD && has_magic(raw), "not a download package");
    let record = raw[HEADER..HEADER + RECORD].to_vec();
    let body = &raw[HEADER + RECORD..];
    let first = needs_key(path);
    let (stored, plain) = attempt(body, &record, first).or_else(|e| attempt(body, &record, !first).map_err(|_| e))?;
    Ok(Package { record, stored, plain })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_rule() {
        assert!(needs_key("data\\db\\US\\T_x.ini"));
        assert!(needs_key("Data/db/x.ini"));
        assert!(needs_key("scene\\foo\\map.nif"));
        assert!(!needs_key("biology\\texture\\a.dds"));
        assert!(!needs_key("metadata\\x.dds"));
    }

    #[test]
    fn zipcrypto_is_not_identity() {
        let mut a = *b"hello world";
        zipcrypto(&mut a, KEY);
        assert_ne!(&a, b"hello world");
    }
}

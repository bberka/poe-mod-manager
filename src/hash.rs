//! Hashing helpers: the PoE path hash (MurmurHash64A with seed 322417471)
//! and SHA-256 utilities.

use sha2::{Digest, Sha256};

const M: u64 = 0xc6a4a7935bd1e995;
const NEG: i64 = -4132994306676758123;
const EMPTY_HASH: u64 = 17594038612473627390;
const SEED: u64 = 322417471;

/// MurmurHash64A used by PoE2's `_.index.bin` for file and directory path hashes.
/// The input is the raw UTF-8 path as stored in the index (already lowercase).
/// A trailing '/' is ignored.
pub fn name_hash(utf8: &[u8]) -> u64 {
    if utf8.is_empty() {
        return EMPTY_HASH;
    }
    let mut b = utf8;
    if b[b.len() - 1] == b'/' {
        b = &b[..b.len() - 1];
    }
    let n = b.len();
    if n == 0 {
        return EMPTY_HASH;
    }
    let mut h = SEED ^ (n as u64).wrapping_mul(NEG as u64);
    let mut i = 0usize;
    while i + 8 <= n {
        let mut k = u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        k = k.wrapping_mul(M);
        k ^= k >> 47;
        k = k.wrapping_mul(NEG as u64);
        h ^= k;
        h = h.wrapping_mul(M);
        i += 8;
    }
    let r = n % 8;
    if r != 0 {
        let mut tail = [0u8; 8];
        tail[..r].copy_from_slice(&b[i..i + r]);
        let k = u64::from_le_bytes(tail);
        h ^= k;
        h = h.wrapping_mul(M);
    }
    h ^= h >> 47;
    h = h.wrapping_mul(M);
    h ^ (h >> 47)
}

/// Hash a game path the same way the index does (ASCII-lowercased UTF-8).
pub fn path_hash(path: &str) -> u64 {
    let lower = path.to_ascii_lowercase();
    name_hash(lower.as_bytes())
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn sha256_of_reader<R: std::io::Read>(mut r: R) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn sha256_file(path: &std::path::Path) -> std::io::Result<String> {
    let f = std::fs::File::open(path)?;
    sha256_of_reader(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_path_hash_matches_poe2_root_dir() {
        assert_eq!(name_hash(b""), EMPTY_HASH);
    }

    #[test]
    fn known_character_ot_hash() {
        // Verified against the real 1.0.0.4.3 _.index.bin
        assertEquals(path_hash("metadata/characters/character.ot"), 0x1308246a6abc47da);
    }

    fn assertEquals(a: u64, b: u64) {
        assert_eq!(a, b, "{a:#x} != {b:#x}");
    }
}

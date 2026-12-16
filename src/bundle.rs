//! Oodle-compressed "bundle" container, as used by PoE2's `Bundles2/*.bundle.bin`
//! and `Bundles2/_.index.bin`.
//!
//! File layout (little-endian):
//! ```text
//! 0   u32 uncompressed_size
//! 4   u32 compressed_size
//! 8   u32 head_size        (= 48 + 4*chunk_count)
//! 12  u32 compressor       (8 Kraken, 9 Mermaid, 11 Selkie, 12 Hydra, 13 Leviathan)
//! 16  u32 unknown          (always 1)
//! 20  u64 uncompressed_size (64-bit duplicate)
//! 28  u64 compressed_size   (64-bit duplicate)
//! 36  u32 chunk_count
//! 40  u32 chunk_size       (262144)
//! 44  u32 unknown[4]
//! 60  u32 comp_chunk_size[chunk_count]
//! ... compressed chunk data
//! ```

use crate::ooz;
use anyhow::{anyhow, bail, Context, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

pub const MIN_HEAD_SIZE: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleHeader {
    pub uncompressed_size: u32,
    pub compressed_size: u32,
    pub head_size: u32,
    pub compressor: u32,
    pub unknown: u32,
    pub uncompressed_size_long: u64,
    pub compressed_size_long: u64,
    pub chunk_count: u32,
    pub chunk_size: u32,
    pub unknown3: [u32; 4],
}

impl BundleHeader {
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.len() < MIN_HEAD_SIZE {
            bail!("bundle header too short ({} bytes)", data.len());
        }
        let rd = |o: usize| u32::from_le_bytes(data[o..o + 4].try_into().unwrap());
        let rq = |o: usize| u64::from_le_bytes(data[o..o + 8].try_into().unwrap());
        let h = BundleHeader {
            uncompressed_size: rd(0),
            compressed_size: rd(4),
            head_size: rd(8),
            compressor: rd(12),
            unknown: rd(16),
            uncompressed_size_long: rq(20),
            compressed_size_long: rq(28),
            chunk_count: rd(36),
            chunk_size: rd(40),
            unknown3: [rd(44), rd(48), rd(52), rd(56)],
        };
        if h.chunk_size == 0 || h.chunk_size > 1 << 24 {
            bail!("invalid chunk_size {} in bundle header", h.chunk_size);
        }
        let expected_head = 48u64.saturating_add(4u64.saturating_mul(h.chunk_count as u64));
        if h.head_size as u64 != expected_head {
            bail!(
                "unexpected head_size {} (chunk_count {} implies {})",
                h.head_size,
                h.chunk_count,
                expected_head
            );
        }
        Ok(h)
    }

    pub fn data_offset(&self) -> usize {
        12 + self.head_size as usize
    }

    pub fn chunk_sizes(&self, data: &[u8]) -> Result<Vec<u32>> {
        let off = self.data_offset();
        let mut out = Vec::with_capacity(self.chunk_count as usize);
        let start = 60usize;
        let end = start + 4 * self.chunk_count as usize;
        if end > data.len() || off > data.len() {
            bail!(
                "bundle truncated: need {} bytes for header/table, have {}",
                end.max(off),
                data.len()
            );
        }
        for i in 0..self.chunk_count as usize {
            out.push(u32::from_le_bytes(
                data[start + i * 4..start + i * 4 + 4].try_into().unwrap(),
            ));
        }
        Ok(out)
    }
}

#[derive(Debug, Clone)]
pub struct Bundle {
    pub header: BundleHeader,
    pub data: Vec<u8>,
}

fn decompress_chunk(src: &[u8], want: usize) -> Result<Vec<u8>> {
    let mut dst = vec![0u8; want];
    ooz::decompress(src, &mut dst).map_err(|e| anyhow!("{e}"))?;
    Ok(dst)
}

/// Read the complete bundle file bytes into header + decompressed payload.
pub fn read_bundle(file_bytes: &[u8]) -> Result<Bundle> {
    let header = BundleHeader::parse(file_bytes)?;
    let sizes = header.chunk_sizes(file_bytes)?;
    let total_compressed: u64 = sizes.iter().map(|&s| s as u64).sum();
    if total_compressed != header.compressed_size as u64 {
        bail!(
            "bundle compressed size mismatch: table sums to {}, header says {}",
            total_compressed,
            header.compressed_size
        );
    }
    let data_start = header.data_offset();
    let expected_len = data_start as u64 + total_compressed;
    if expected_len > file_bytes.len() as u64 {
        bail!(
            "bundle truncated: header wants {} bytes, file has {}",
            expected_len,
            file_bytes.len()
        );
    }
    let chunk_size = header.chunk_size as usize;
    let mut out = Vec::with_capacity(header.uncompressed_size as usize);
    let mut pos = data_start;
    for (i, &csz) in sizes.iter().enumerate() {
        let want = if i + 1 == sizes.len() {
            header.uncompressed_size as usize - chunk_size * (sizes.len() - 1)
        } else {
            chunk_size
        };
        let src = &file_bytes[pos..pos + csz as usize];
        pos += csz as usize;
        out.extend_from_slice(&decompress_chunk(src, want)?);
    }
    if out.len() != header.uncompressed_size as usize {
        bail!(
            "bundle decoded size {} != header {}",
            out.len(),
            header.uncompressed_size
        );
    }
    Ok(Bundle { header, data: out })
}

pub fn read_bundle_file(path: &Path) -> Result<Bundle> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    read_bundle(&bytes)
}

/// Re-encode a bundle payload into the on-disk bundle format.
/// `codec` is the Oodle compressor id; `level` is the Oodle compression level (-4..=10; 4 is normal).
pub fn encode_bundle(data: &[u8], codec: u32, level: i32) -> Result<Vec<u8>> {
    let chunk_size = 262144usize;
    let chunk_count = if data.is_empty() {
        0usize
    } else {
        (data.len() + chunk_size - 1) / chunk_size
    };
    let mut compressed_chunks: Vec<Vec<u8>> = Vec::with_capacity(chunk_count);
    for i in 0..chunk_count {
        let s = i * chunk_size;
        let e = (s + chunk_size).min(data.len());
        let part = &data[s..e];
        let c = ooz::compress(codec as i32, part, level)?;
        compressed_chunks.push(c);
    }
    let compressed_size: u64 = compressed_chunks.iter().map(|c| c.len() as u64).sum();
    let head_size = 48u32 + 4 * chunk_count as u32;
    let mut out = Vec::with_capacity(12 + head_size as usize + compressed_size as usize);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // 0
    out.extend_from_slice(&(compressed_size as u32).to_le_bytes()); // 4
    out.extend_from_slice(&head_size.to_le_bytes()); // 8
    out.extend_from_slice(&codec.to_le_bytes()); // 12
    out.extend_from_slice(&1u32.to_le_bytes()); // 16 unknown = 1
    out.extend_from_slice(&(data.len() as u64).to_le_bytes()); // 20
    out.extend_from_slice(&compressed_size.to_le_bytes()); // 28
    out.extend_from_slice(&(chunk_count as u32).to_le_bytes()); // 36
    out.extend_from_slice(&(chunk_size as u32).to_le_bytes()); // 40
    for _ in 0..4 {
        out.extend_from_slice(&0u32.to_le_bytes()); // 44..60
    }
    for c in &compressed_chunks {
        out.extend_from_slice(&(c.len() as u32).to_le_bytes());
    }
    for c in &compressed_chunks {
        out.write_all(c)?;
    }
    Ok(out)
}

/// A bundle file on disk opened for random chunk access (only touched chunks are read / decoded).
pub struct DiskBundle {
    pub header: BundleHeader,
    pub sizes: Vec<u32>,
    offsets: Vec<u64>,
    file: File,
}

impl DiskBundle {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("open bundle {}", path.display()))?;
        let mut head = [0u8; 60];
        file.read_exact(&mut head)?;
        let header = BundleHeader::parse(&head)?;
        let mut table = vec![0u8; 4 * header.chunk_count as usize];
        file.read_exact(&mut table)?;
        let sizes: Vec<u32> = table
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        let mut offsets = Vec::with_capacity(sizes.len() + 1);
        let mut p = header.data_offset() as u64;
        offsets.push(p);
        for s in &sizes {
            p += *s as u64;
            offsets.push(p);
        }
        Ok(Self {
            header,
            sizes,
            offsets,
            file,
        })
    }

    pub fn chunk_count(&self) -> usize {
        self.header.chunk_count as usize
    }

    pub fn chunk_len(&self, i: usize) -> usize {
        if i + 1 == self.chunk_count() {
            self.header.uncompressed_size as usize - self.header.chunk_size as usize * (self.chunk_count() - 1)
        } else {
            self.header.chunk_size as usize
        }
    }

    pub fn read_chunk(&mut self, i: usize) -> Result<Vec<u8>> {
        if i >= self.chunk_count() {
            bail!("chunk index {i} out of range ({})", self.chunk_count());
        }
        self.file.seek(SeekFrom::Start(self.offsets[i]))?;
        let mut comp = vec![0u8; self.sizes[i] as usize];
        self.file.read_exact(&mut comp)?;
        let want = self.chunk_len(i);
        let mut out = vec![0u8; want];
        ooz::decompress(&comp, &mut out).with_context(|| format!("decode chunk {i}"))?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_small() {
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let enc = encode_bundle(&data, ooz::CODEC_MERMAID as u32, 4).unwrap();
        let dec = read_bundle(&enc).unwrap();
        assert_eq!(dec.data, data);
    }
}

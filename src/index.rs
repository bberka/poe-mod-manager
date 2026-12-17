//! PoE2 `Bundles2/_.index.bin` model.
//!
//! The index file is itself an Oodle bundle. Once decompressed it contains:
//! ```text
//! u32 bundle_count
//!   per bundle: i32 name_len, [u8; name_len] name, i32 uncompressed_size
//! u32 file_count
//!   per file:   u64 path_hash, i32 bundle_index, i32 offset, u32 size
//! u32 dir_count
//!   per dir:    u64 path_hash, i32 offset, i32 size, i32 recursive_size
//! [u8] directory bundle (a nested Oodle bundle holding the compressed path tree)
//! ```
//! Paths are hashed with MurmurHash64A (see `hash::name_hash`); the directory
//! bundle is only needed to resolve hash -> path (we only do that for the
//! cached shader directories).

use crate::bundle::{self, DiskBundle};
use crate::hash;
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct BundleRec {
    pub name: String,
    pub size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileRec {
    pub bundle: u32,
    pub offset: u32,
    pub size: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct DirRec {
    pub hash: u64,
    pub offset: i32,
    pub size: i32,
    pub rec_size: i32,
}

#[derive(Clone)]
pub struct Index {
    pub bundles: Vec<BundleRec>,
    pub files: HashMap<u64, FileRec>,
    pub order: Vec<u64>,
    pub dirs: Vec<DirRec>,
    pub dir_data: Vec<u8>,
    /// Decompressed directory bundle payload (lazily decoded).
    pub dir_tree: Option<Vec<u8>>,
}

fn rd_i32(d: &[u8], p: usize) -> Result<i32> {
    if p + 4 > d.len() {
        bail!("index truncated at {p}");
    }
    Ok(i32::from_le_bytes(d[p..p + 4].try_into().unwrap()))
}
fn rd_u32(d: &[u8], p: usize) -> Result<u32> {
    if p + 4 > d.len() {
        bail!("index truncated at {p}");
    }
    Ok(u32::from_le_bytes(d[p..p + 4].try_into().unwrap()))
}
fn rd_u64(d: &[u8], p: usize) -> Result<u64> {
    if p + 8 > d.len() {
        bail!("index truncated at {p}");
    }
    Ok(u64::from_le_bytes(d[p..p + 8].try_into().unwrap()))
}

impl Index {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let mut p = 0usize;
        let nb = rd_i32(raw, p)?;
        p += 4;
        if nb < 0 || nb as usize > 1_000_000 {
            bail!("implausible bundle count {nb}");
        }
        let mut bundles = Vec::with_capacity(nb as usize);
        for _ in 0..nb {
            let len = rd_i32(raw, p)?;
            p += 4;
            if len < 0 || p + len as usize > raw.len() {
                bail!("invalid bundle name length {len}");
            }
            let name = String::from_utf8_lossy(&raw[p..p + len as usize]).into_owned();
            p += len as usize;
            let size = rd_u32(raw, p)?;
            p += 4;
            bundles.push(BundleRec { name, size });
        }
        let nf = rd_i32(raw, p)?;
        p += 4;
        if nf < 0 || nf as usize > 20_000_000 {
            bail!("implausible file count {nf}");
        }
        let mut files = HashMap::with_capacity(nf as usize);
        let mut order = Vec::with_capacity(nf as usize);
        for _ in 0..nf {
            let h = rd_u64(raw, p)?;
            let bi = rd_i32(raw, p + 8)?;
            let off = rd_i32(raw, p + 12)?;
            let size = rd_u32(raw, p + 16)?;
            p += 20;
            if bi < 0 || bi as usize >= bundles.len() {
                bail!("file record references bundle {bi} out of range");
            }
            files.insert(
                h,
                FileRec {
                    bundle: bi as u32,
                    offset: off as u32,
                    size,
                },
            );
            order.push(h);
        }
        let nd = rd_i32(raw, p)?;
        p += 4;
        if nd < 0 || nd as usize > 5_000_000 {
            bail!("implausible dir count {nd}");
        }
        let mut dirs = Vec::with_capacity(nd as usize);
        for _ in 0..nd {
            let hash = rd_u64(raw, p)?;
            let off = rd_i32(raw, p + 8)?;
            let size = rd_i32(raw, p + 12)?;
            let rec_size = rd_i32(raw, p + 16)?;
            p += 20;
            dirs.push(DirRec {
                hash,
                offset: off,
                size,
                rec_size,
            });
        }
        let dir_data = raw[p..].to_vec();
        Ok(Index {
            bundles,
            files,
            order,
            dirs,
            dir_data,
            dir_tree: None,
        })
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            16 + self.bundles.len() * 40
                + self.files.len() * 20
                + self.dirs.len() * 20
                + self.dir_data.len(),
        );
        out.extend_from_slice(&(self.bundles.len() as u32).to_le_bytes());
        for b in &self.bundles {
            out.extend_from_slice(&(b.name.len() as i32).to_le_bytes());
            out.extend_from_slice(b.name.as_bytes());
            out.extend_from_slice(&b.size.to_le_bytes());
        }
        out.extend_from_slice(&(self.order.len() as u32).to_le_bytes());
        for h in &self.order {
            let Some(f) = self.files.get(h) else { continue };
            out.extend_from_slice(&h.to_le_bytes());
            out.extend_from_slice(&(f.bundle as i32).to_le_bytes());
            out.extend_from_slice(&(f.offset as i32).to_le_bytes());
            out.extend_from_slice(&f.size.to_le_bytes());
        }
        out.extend_from_slice(&(self.dirs.len() as u32).to_le_bytes());
        for d in &self.dirs {
            out.extend_from_slice(&d.hash.to_le_bytes());
            out.extend_from_slice(&d.offset.to_le_bytes());
            out.extend_from_slice(&d.size.to_le_bytes());
            out.extend_from_slice(&d.rec_size.to_le_bytes());
        }
        out.extend_from_slice(&self.dir_data);
        out
    }

    pub fn bundle_index(&self, name: &str) -> Option<usize> {
        self.bundles.iter().position(|b| b.name == name)
    }

    pub fn get(&self, path: &str) -> Option<FileRec> {
        self.files.get(&hash::path_hash(path)).copied()
    }

    /// Remove a file record completely (both the map and the serialization order).
    pub fn remove_file(&mut self, h: u64) {
        self.files.remove(&h);
        self.order.retain(|&x| x != h);
    }

    /// Bundle indices whose names start with `prefix`.
    pub fn bundle_indices_with_prefix(&self, prefix: &str) -> Vec<u32> {
        self.bundles
            .iter()
            .enumerate()
            .filter(|(_, b)| b.name.starts_with(prefix))
            .map(|(i, _)| i as u32)
            .collect()
    }

    /// Decompress the nested directory bundle, caching it inside `self`.
    pub fn ensure_dir_tree(&mut self) -> Result<&[u8]> {
        if self.dir_tree.is_none() {
            let b = bundle::read_bundle(&self.dir_data)
                .context("decoding directory bundle (nested in index)")?;
            self.dir_tree = Some(b.data);
        }
        Ok(self.dir_tree.as_deref().unwrap())
    }

    fn dir_tree_bytes(&self) -> Result<std::borrow::Cow<'_, [u8]>> {
        if let Some(t) = &self.dir_tree {
            Ok(std::borrow::Cow::Borrowed(t))
        } else {
            let b = bundle::read_bundle(&self.dir_data)
                .context("decoding directory bundle (nested in index)")?;
            Ok(std::borrow::Cow::Owned(b.data))
        }
    }

    /// Resolve all file paths listed in one directory (mirrors LibBundle3's
    /// `Index.ParsePaths` path-rep decoding).
    pub fn dir_paths(&self, dir_path: &str) -> Result<Vec<String>> {
        let tree = self.dir_tree_bytes()?;
        let dh = hash::path_hash(dir_path);
        let d = self
            .dirs
            .iter()
            .find(|d| d.hash == dh)
            .with_context(|| format!("directory record not found for '{dir_path}'"))?;
        if d.offset < 0 || d.size < 0 || (d.offset as usize) + (d.size as usize) > tree.len() {
            bail!("directory record out of bounds for '{dir_path}'");
        }
        let start = d.offset as usize;
        let end = start + d.size as usize;
        let data = &tree[..];
        let mut list: Vec<Vec<u8>> = Vec::new();
        let mut flag = false;
        let mut out = Vec::new();
        let mut p = start;
        while p + 4 <= end {
            let raw = i32::from_le_bytes(data[p..p + 4].try_into().unwrap());
            p += 4;
            if raw == 0 {
                flag = !flag;
                if flag {
                    list.clear();
                }
                continue;
            }
            let idx = (raw - 1) as usize;
            let nul = data[p..end]
                .iter()
                .position(|&b| b == 0)
                .map(|x| p + x)
                .unwrap_or(end);
            let name = &data[p..nul];
            p = (nul + 1).min(end);
            if idx < list.len() {
                let mut full = list[idx].clone();
                full.extend_from_slice(name);
                if flag {
                    list.push(full);
                } else {
                    out.push(String::from_utf8_lossy(&full).into_owned());
                }
            } else if flag {
                list.push(name.to_vec());
            } else {
                out.push(String::from_utf8_lossy(name).into_owned());
            }
        }
        Ok(out)
    }

    /// Resolve every file path in the index (same algorithm as LibBundle3's
    /// `Index.ParsePaths`): walk every directory record and match the resulting
    /// name against the file hash table.
    pub fn all_paths(&self) -> Result<Vec<String>> {
        let tree = self.dir_tree_bytes()?;
        let data = &tree[..];
        let mut out: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
        for d in &self.dirs {
            if d.offset < 0 || d.size < 0 || (d.offset as usize) + (d.size as usize) > data.len() {
                continue;
            }
            let start = d.offset as usize;
            let end = start + d.size as usize;
            let mut list: Vec<Vec<u8>> = Vec::new();
            let mut flag = false;
            let mut p = start;
            while p + 4 <= end {
                let raw = i32::from_le_bytes(data[p..p + 4].try_into().unwrap());
                p += 4;
                if raw == 0 {
                    flag = !flag;
                    if flag {
                        list.clear();
                    }
                    continue;
                }
                let idx = (raw - 1) as usize;
                let nul = data[p..end]
                    .iter()
                    .position(|&b| b == 0)
                    .map(|x| p + x)
                    .unwrap_or(end);
                let name = &data[p..nul];
                p = (nul + 1).min(end);
                let full: Option<Vec<u8>> = if idx < list.len() {
                    let mut f = list[idx].clone();
                    f.extend_from_slice(name);
                    Some(f)
                } else if name.is_empty() {
                    None
                } else {
                    None
                };
                if let Some(f) = full {
                    if flag {
                        list.push(f);
                    } else {
                        let h = hash::name_hash(&lower_ascii(&f));
                        if self.files.contains_key(&h) && seen.insert(h) {
                            out.push(String::from_utf8_lossy(&f).into_owned());
                        }
                    }
                } else if flag {
                    list.push(name.to_vec());
                } else {
                    let h = hash::name_hash(&lower_ascii(name));
                    if self.files.contains_key(&h) && seen.insert(h) {
                        out.push(String::from_utf8_lossy(name).into_owned());
                    }
                }
            }
        }
        Ok(out)
    }
}

fn lower_ascii(b: &[u8]) -> Vec<u8> {
    b.iter().map(|c| c.to_ascii_lowercase()).collect()
}

/// Cached random access to the on-disk bundle files.

/// Cached random access to the on-disk bundle files.
pub struct GameBundles {
    pub bundles_dir: PathBuf,
    opened: HashMap<u32, DiskBundle>,
    chunks: HashMap<(u32, usize), Vec<u8>>,
}

impl GameBundles {
    pub fn new(bundles_dir: &Path) -> Self {
        Self {
            bundles_dir: bundles_dir.to_path_buf(),
            opened: HashMap::new(),
            chunks: HashMap::new(),
        }
    }

    fn open(&mut self, index: &Index, bundle_idx: u32) -> Result<&mut DiskBundle> {
        if !self.opened.contains_key(&bundle_idx) {
            let name = index
                .bundles
                .get(bundle_idx as usize)
                .with_context(|| format!("bundle index {bundle_idx} out of range"))?
                .name
                .clone();
            let path = self.bundles_dir.join(format!("{name}.bundle.bin"));
            let db = match DiskBundle::open(&path) {
                Ok(db) => db,
                // Test hook: read unmodified bundles from another install
                // (used by the fixture tests; normal runs never set this).
                Err(e) => {
                    let alt = std::env::var("POE2MM_BUNDLE_FALLBACK").ok().and_then(|d| {
                        let p = PathBuf::from(d).join(format!("{name}.bundle.bin"));
                        if p.is_file() {
                            DiskBundle::open(&p).ok()
                        } else {
                            None
                        }
                    });
                    match alt {
                        Some(db) => db,
                        None => {
                            return Err(e)
                                .with_context(|| format!("opening bundle '{}'", path.display()));
                        }
                    }
                }
            };
            self.opened.insert(bundle_idx, db);
        }
        Ok(self.opened.get_mut(&bundle_idx).unwrap())
    }

    pub fn read(&mut self, index: &Index, rec: &FileRec) -> Result<Vec<u8>> {
        if rec.size == 0 {
            return Ok(Vec::new());
        }
        let (chunk_size, chunk_count) = {
            let db = self.open(index, rec.bundle)?;
            (db.header.chunk_size as usize, db.chunk_count())
        };
        let start = rec.offset as usize;
        let end = start + rec.size as usize;
        let first = start / chunk_size;
        let last = (end - 1) / chunk_size;
        if last >= chunk_count {
            bail!(
                "file range {start}..{end} exceeds bundle {} ({} chunks)",
                rec.bundle,
                chunk_count
            );
        }
        let mut out = Vec::with_capacity(rec.size as usize);
        for ci in first..=last {
            let key = (rec.bundle, ci);
            if !self.chunks.contains_key(&key) {
                if self.chunks.len() > 96 {
                    self.chunks.clear();
                }
                let data = self.open(index, rec.bundle)?.read_chunk(ci)?;
                self.chunks.insert(key, data);
            }
            let chunk = &self.chunks[&key];
            let base = ci * chunk_size;
            let lo = start.saturating_sub(base);
            let hi = (end - base).min(chunk.len());
            out.extend_from_slice(&chunk[lo..hi]);
        }
        Ok(out)
    }

    pub fn forget(&mut self) {
        self.chunks.clear();
    }
}

/// The on-disk index file inside `Bundles2`.
pub fn index_path(bundles_dir: &Path) -> PathBuf {
    bundles_dir.join("_.index.bin")
}

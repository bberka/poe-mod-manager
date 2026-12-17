//! Apply / detect / revert engine.
//!
//! Strategy (same idea as the original tool, but simpler):
//!  * Modified files are collected into one extra bundle `Bundles2/poe2mm/0.bundle.bin`
//!    that is appended to the bundle list of `_.index.bin`.
//!  * The `FileRec` entries of the edited paths are redirected to that bundle.
//!  * `state.json` remembers the original `FileRec`s so edits can be toggled off.
//!  * State detection reads the actual file bytes, so it always reflects the
//!    truth on disk (also after a game update that replaced the index).

use crate::bundle::{self, encode_bundle};
use crate::game::{bundles_dir, GameVersion, Settings};
use crate::hash;
use crate::index::{GameBundles, Index};
use crate::patches;
use crate::patches_extra;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const OUR_BUNDLE_PREFIX: &str = "poe2mm/";
const EDIT_BUNDLE_NAME: &str = "poe2mm/0";
const INDEX_CODEC: u32 = 9; // Mermaid, same as GGG uses for the index
const INDEX_LEVEL: i32 = 4;

// ---------------------------------------------------------------------------
// state
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct SavedRec {
    pub bundle: String,
    pub offset: u32,
    pub size: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct State {
    /// path_hash (hex) -> original FileRec before our tool redirected it
    #[serde(default)]
    pub saved: HashMap<String, SavedRec>,
    /// sha256 of _.index.bin right after we wrote it
    #[serde(default)]
    pub index_sig: String,
    /// last applied zoom
    #[serde(default)]
    pub zoom: f32,
    /// index file len/mtime we wrote (quick stale check)
    #[serde(default)]
    pub index_len: u64,
    /// Mod ids that were last applied — the profile `reapply` replays after a
    /// game patch. Independent from the UI checkboxes / zoom slider.
    #[serde(default)]
    pub applied_mods: Vec<String>,
    #[serde(default)]
    pub reverted: bool,
}

fn state_dir() -> PathBuf {
    crate::game::settings_path()
        .with_file_name("states")
}

fn state_path(game_dir: &Path) -> PathBuf {
    let key = hash::sha256_hex(game_dir.display().to_string().to_ascii_lowercase().as_bytes());
    state_dir().join(format!("{}.json", &key[..16]))
}

impl State {
    pub fn load(game_dir: &Path) -> Self {
        std::fs::read_to_string(state_path(game_dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, game_dir: &Path) {
        let p = state_path(game_dir);
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(s) = serde_json::to_string_pretty(&self) {
            let _ = std::fs::write(p, s);
        }
    }
}

// ---------------------------------------------------------------------------
// status detection
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum ModState {
    Applied,
    NotApplied,
    /// patcher could not find its target in this game version
    Unsupported(String),
}

#[derive(Clone, Debug)]
pub struct Status {
    pub game_dir: PathBuf,
    /// Which game this install is (PoE1 or PoE2), read from the index.
    pub version: GameVersion,
    pub game_running: bool,
    pub forcezoom: ModState,
    /// zoom factor currently present in the game (if applied)
    pub current_zoom: Option<f32>,
    pub monsterhp: ModState,
    pub minimapreveal: ModState,
    pub index_mtime: Option<std::time::SystemTime>,
}

/// Tell PoE1 and PoE2 apart from the index contents. PoE2 moved stat
/// descriptions to `data/statdescriptions/`, PoE1 still has them under
/// `metadata/statdescriptions/`; the old patcher uses the same split.
pub fn detect_version(index: &Index) -> GameVersion {
    if index
        .get("metadata/statdescriptions/stat_descriptions.csd")
        .is_some()
    {
        GameVersion::Poe1
    } else {
        GameVersion::Poe2
    }
}

pub fn version_for_install(game_dir: &Path) -> Result<GameVersion> {
    let bytes = std::fs::read(crate::index::index_path(&bundles_dir(game_dir)))
        .context("reading _.index.bin")?;
    let bundle = bundle::read_bundle(&bytes).context("decoding _.index.bin")?;
    Ok(detect_version(&Index::parse(&bundle.data).context("parsing index")?))
}

impl Status {
    pub fn state_of(&self, id: &str) -> &ModState {
        match id {
            patches::ID_FORCEZOOM => &self.forcezoom,
            patches::ID_MONSTERHP => &self.monsterhp,
            patches::ID_MINIMAP => &self.minimapreveal,
            _ => &ModState::NotApplied,
        }
    }
}

pub fn decode_utf16(b: &[u8]) -> String {
    let mut units = Vec::with_capacity(b.len() / 2);
    for c in b.chunks_exact(2) {
        units.push(u16::from_le_bytes([c[0], c[1]]));
    }
    String::from_utf16_lossy(&units)
}

fn encode_utf16(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 2);
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

/// Extract the zoom value from an already patched character.ot.
pub fn current_zoom_of(text: &str) -> Option<f32> {
    let re = regex::Regex::new(r"CreateCameraZoomNode\(1000000000\.0f,\s*1000000000\.0f,\s*([0-9.]+)f\)").ok()?;
    let c = re.captures(text)?;
    c[1].parse::<f32>().ok()
}

/// Read the index + files and determine what is currently applied.
pub fn inspect(game_dir: &Path) -> Result<Status> {
    let bdir = bundles_dir(game_dir);
    let idx_file = crate::index::index_path(&bdir);
    let idx_bytes = std::fs::read(&idx_file)
        .with_context(|| format!("reading {}", idx_file.display()))?;
    let index_mtime = std::fs::metadata(&idx_file).ok().and_then(|m| m.modified().ok());
    let b = bundle::read_bundle(&idx_bytes).context("decoding _.index.bin")?;
    let mut index = Index::parse(&b.data).context("parsing index")?;
    let mut bundles = GameBundles::new(&bdir);
    let version = detect_version(&index);

    // ---- forcezoom (checked on character.ot) ----
    let forcezoom = match read_index_file(&mut bundles, &index, patches::CHARACTER_OT) {
        Ok(bytes) => {
            let text = decode_utf16(&bytes);
            if text.contains(patches::SENTINEL_PREFIX_CHECK) {
                ModState::Applied
            } else {
                ModState::NotApplied
            }
        }
        Err(_) => ModState::Unsupported("character.ot not found".into()),
    };
    let current_zoom = read_index_file(&mut bundles, &index, patches::CHARACTER_OT)
        .ok()
        .and_then(|b| current_zoom_of(&decode_utf16(&b)));

    // ---- monsterhp ----
    let monsterhp = match read_index_file(&mut bundles, &index, patches::MONSTER_OT) {
        Ok(bytes) => {
            let text = decode_utf16(&bytes);
            if text.contains("base_maximum_life = 1")
                && text.contains("base_maximum_energy_shield = 1")
            {
                ModState::Applied
            } else {
                ModState::NotApplied
            }
        }
        Err(_) => ModState::Unsupported("monster.ot not found".into()),
    };

    // ---- minimapreveal ----
    let minimapreveal = match version {
        GameVersion::Poe1 => detect_minimap_source(&mut bundles, &index),
        GameVersion::Poe2 => {
            let _ = index.ensure_dir_tree();
            detect_minimap(&mut index, &mut bundles)
        }
    };

    Ok(Status {
        game_dir: game_dir.to_path_buf(),
        version,
        game_running: crate::game::install_running(game_dir),
        forcezoom,
        current_zoom,
        monsterhp,
        minimapreveal,
        index_mtime,
    })
}

fn read_index_file(bundles: &mut GameBundles, index: &Index, path: &str) -> Result<Vec<u8>> {
    let rec = index
        .get(path)
        .ok_or_else(|| anyhow!("'{path}' not present in game index"))?;
    bundles.read(index, &rec)
}

/// PoE1 minimap reveal status: read the two shader sources and check whether
/// the visibility edit is already in place.
fn detect_minimap_source(bundles: &mut GameBundles, index: &Index) -> ModState {
    let mut not_applied = false;
    for path in [
        patches::MINIMAP_VISIBILITY_FILE,
        patches::MINIMAP_BLENDING_FILE,
    ] {
        let Ok(bytes) = read_index_file(bundles, index, path) else {
            return ModState::Unsupported(format!("{path} not found"));
        };
        let text = latin1(&bytes);
        let res = if path == patches::MINIMAP_VISIBILITY_FILE {
            patches::edit_minimap_visibility(&text)
        } else {
            patches::edit_minimap_blending(&text, patches::POE1_MINIMAP_FILL, patches::POE1_MINIMAP_EDGE)
        };
        match res.1 {
            patches::Fit::AlreadyDone => {}
            patches::Fit::NoFit => {
                return ModState::Unsupported(format!("{path}: minimap shader has an unknown layout"));
            }
            patches::Fit::Edited => not_applied = true,
        }
    }
    if not_applied {
        ModState::NotApplied
    } else {
        ModState::Applied
    }
}

/// Decode bytes as Latin-1 (one byte per char). The shader sources are ASCII;
/// this keeps a byte-exact round trip for anything else.
pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

fn from_latin1(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u8).collect()
}

fn detect_minimap(index: &mut Index, bundles: &mut GameBundles) -> ModState {
    let manifests = patches::shader_manifests();
    let mut missing: Vec<String> = Vec::new();
    for m in &manifests {
        let dir_prefix = format!("cachedhlslshaders/{}", m.api);
        // try the known paths first (fast path)
        let r = detect_minimap_api(index, bundles, &dir_prefix, m);
        match r {
            Ok(done) => {
                if !done {
                    missing.push(format!("{}: original shader not found", m.api));
                }
            }
            Err(e) => missing.push(format!("{}: {e}", m.api)),
        }
    }
    if missing.is_empty() {
        ModState::Applied
    } else {
        // is any of it applied?
        let applied_any = any_replacement_present(index, bundles);
        if applied_any {
            ModState::Unsupported(missing.join("; "))
        } else {
            ModState::NotApplied
        }
    }
}

fn any_replacement_present(index: &mut Index, bundles: &mut GameBundles) -> bool {
    let manifests = patches::shader_manifests();
    let repl: Vec<&str> = manifests
        .iter()
        .flat_map(|m| m.entries.iter().map(|e| e.1.as_str()))
        .collect();
    for api in ["dx12", "vulkan"] {
        let dir = format!("cachedhlslshaders/{api}");
        if let Ok(paths) = index.dir_paths(&dir) {
            for p in paths {
                if let Some(rec) = index.get(&p) {
                    if let Ok(bytes) = bundles.read(index, &rec) {
                        let h = hash::sha256_hex(&bytes);
                        if repl.contains(&h.as_str()) {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Returns Ok(true) if both shader blobs of the api are in the replacement
/// state, Ok(false) if the original blobs are still present, Err otherwise.
fn detect_minimap_api(
    index: &mut Index,
    bundles: &mut GameBundles,
    dir: &str,
    manifest: &patches::ShaderManifest,
) -> Result<bool> {
    let mut seen_repl = 0usize;
    let mut seen_orig = 0usize;
    // Known path ids from the manifest notes (the path name is the original blob id).
    let known: Vec<(&str, &str, &str)> = match manifest.api {
        "dx12" => vec![
            (
                "cachedhlslshaders/dx12/be003a8a07397f70f09f33eb2583da22",
                manifest.entries[0].0.as_str(),
                manifest.entries[0].1.as_str(),
            ),
            (
                "cachedhlslshaders/dx12/74820b4303857ebab1ed0f0d413215fb",
                manifest.entries[1].0.as_str(),
                manifest.entries[1].1.as_str(),
            ),
        ],
        _ => vec![
            (
                "cachedhlslshaders/vulkan/a10418eecad89d6de2a6a33e040d0e2e",
                manifest.entries[0].0.as_str(),
                manifest.entries[0].1.as_str(),
            ),
            (
                "cachedhlslshaders/vulkan/243320e3b626af09268e7db577d2ce37",
                manifest.entries[1].0.as_str(),
                manifest.entries[1].1.as_str(),
            ),
        ],
    };
    let mut found_in_known = 0;
    for (path, orig, repl) in &known {
        if let Some(rec) = index.get(path) {
            let bytes = bundles.read(index, &rec)?;
            let h = hash::sha256_hex(&bytes);
            found_in_known += 1;
            if h == *repl {
                seen_repl += 1;
            } else if h == *orig {
                seen_orig += 1;
            }
        }
    }
    if found_in_known == known.len() {
        if seen_repl == known.len() {
            return Ok(true);
        }
        if seen_orig + seen_repl < known.len() {
            bail!("one of the minimap shaders is modified by something else");
        }
        return Ok(false);
    }
    // Fallback: scan the whole directory by content hash.
    let paths = index.dir_paths(dir)?;
    for p in paths {
        let Some(rec) = index.get(&p) else { continue };
        let bytes = bundles.read(index, &rec)?;
        let h = hash::sha256_hex(&bytes);
        for e in &manifest.entries {
            if h == e.1 {
                seen_repl += 1;
            } else if h == e.0 {
                seen_orig += 1;
            }
        }
    }
    if seen_repl >= manifest.entries.len() {
        Ok(true)
    } else if seen_orig >= manifest.entries.len() {
        Ok(false)
    } else {
        bail!(
            "could not locate minimap shader blobs (orig {seen_orig}, replaced {seen_repl} of {})",
            manifest.entries.len()
        )
    }
}

// ---------------------------------------------------------------------------
// apply
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ApplySummary {
    pub changed_files: usize,
    pub detail: Vec<String>,
    pub unchanged_mods: Vec<String>,
    pub failed_mods: Vec<String>,
}

fn sha256_file(p: &Path) -> String {
    std::fs::read(p)
        .map(|b| hash::sha256_hex(&b))
        .unwrap_or_default()
}

/// Ensure one of our own edit bundles (one per applied file) exists at the next
/// free index and return its bundle index. Never overlaps any existing bundle.
fn alloc_edit_bundle(index: &mut Index) -> u32 {
    let n = index.bundles.len() as u32;
    index.bundles.push(crate::index::BundleRec {
        name: format!("{OUR_BUNDLE_PREFIX}{n}"),
        size: 0,
    });
    n
}

/// Put every file that points at one of our own edit bundles back to the record
/// it had before we redirected it. Returns the names of our bundles that are
/// no longer referenced (their files can be deleted) and whether anything
/// changed in the index. Requires our bundles to be a trailing run.
fn restore_our_edits(index: &mut Index, state: &State) -> Result<(Vec<String>, bool)> {
    let own: Vec<u32> = index.bundle_indices_with_prefix(OUR_BUNDLE_PREFIX);
    if own.is_empty() {
        return Ok((Vec::new(), false));
    }
    // Our bundles must be the trailing run of the bundle list: removing them
    // keeps every other bundle index unchanged.
    let first_own = *own.iter().min().unwrap() as usize;
    for (i, b) in index.bundles.iter().enumerate() {
        if b.name.starts_with(OUR_BUNDLE_PREFIX) && i >= first_own {
            continue;
        }
    }
    // Only pop if they really are at the end (no foreign bundle after the first own one)
    let trailing_ok = index
        .bundles
        .iter()
        .skip(first_own)
        .all(|b| b.name.starts_with(OUR_BUNDLE_PREFIX));
    if !trailing_ok {
        bail!("edit bundles are not at the end of the index â€” cannot restore safely");
    }
    let names: Vec<String> = own
        .iter()
        .map(|&bi| index.bundles[bi as usize].name.clone())
        .collect();
    let mut changed = false;
    let pointing: Vec<u64> = index
        .files
        .iter()
        .filter(|(_, f)| own.contains(&f.bundle))
        .map(|(h, _)| *h)
        .collect();
    for h in pointing {
        let key = format!("{h:016x}");
        let target = state.saved.get(&key).and_then(|rec| {
            index.bundle_index(&rec.bundle).and_then(|bi| {
                // never restore a record pointing into our own bundles
                if bi >= first_own {
                    None
                } else {
                    Some(crate::index::FileRec {
                        bundle: bi as u32,
                        offset: rec.offset,
                        size: rec.size,
                    })
                }
            })
        });
        match target {
            Some(rec) => {
                index.files.insert(h, rec);
            }
            None => index.remove_file(h),
        }
        changed = true;
    }
    // drop our trailing bundles
    while let Some(last) = index.bundles.last() {
        if last.name.starts_with(OUR_BUNDLE_PREFIX) {
            index.bundles.pop();
        } else {
            break;
        }
    }
    Ok((names, changed))
}

/// Apply the wanted mods. `progress(msg, fraction 0..1)`.
pub fn apply(
    game_dir: &Path,
    wanted: &[String],
    zoom: f32,
    progress: &dyn Fn(&str, f32),
) -> Result<ApplySummary> {
    if crate::game::install_running(game_dir) {
        bail!("Close the selected game before applying mods");
    }
    progress("Reading index...", 0.0);
    let bdir = bundles_dir(game_dir);
    let idx_file = crate::index::index_path(&bdir);
    let idx_bytes = std::fs::read(&idx_file)?;
    let b = bundle::read_bundle(&idx_bytes).context("decoding _.index.bin")?;
    let mut index = Index::parse(&b.data).context("parsing index")?;
    let mut bundles = GameBundles::new(&bdir);
    let version = detect_version(&index);

    let mut state = State::load(game_dir);

    // ---- step 1: put things back to the pristine base ----
    // If the index still has our bundles, undo our previous redirects so the
    // mods below are computed from the game's original files (idempotent, and
    // lets zoom / mods be changed or turned off). If it has none, the game
    // updated (or someone restored it): stale saved records are worthless.
    let had_own = !index.bundle_indices_with_prefix(OUR_BUNDLE_PREFIX).is_empty();
    let (old_own_names, base_changed) = if had_own {
        restore_our_edits(&mut index, &state)?
    } else {
        state.saved.clear();
        (Vec::new(), false)
    };

    let mut edits: Vec<(String, Vec<u8>)> = Vec::new(); // path -> new bytes
    let mut detail = Vec::new();
    let mut unchanged = Vec::new();
    let mut failed = Vec::new();

    let want = |id: &str| wanted.iter().any(|w| w == id);

    // ---- zoom ----
    if want(patches::ID_FORCEZOOM) {
        progress("Patching camera zoom...", 0.05);
        let mut count = 0usize;
        for path in patches::forcezoom_targets(version) {
            let Some(rec) = index.get(path) else { continue };
            let bytes = bundles.read(&index, &rec)?;
            let text = decode_utf16(&bytes);
            let patched = if *path == patches::CHARACTER_OT {
                patches::patch_character_ot(&text, zoom)
            } else {
                patches::patch_other_ot(&text)
            };
            if let Some(new_text) = patched {
                let new_bytes = encode_utf16(&new_text);
                if new_bytes != bytes {
                    edits.push((path.to_string(), new_bytes));
                    count += 1;
                }
            }
        }
        if count == 0 {
            unchanged.push(patches::ID_FORCEZOOM.into());
        }
        detail.push(format!("Force camera zoom: {count} file(s) updated (zoom {zoom}x)"));
    }

    // ---- monster hp ----
    if want(patches::ID_MONSTERHP) {
        progress("Patching monster HP bars...", 0.15);
        if let Some(rec) = index.get(patches::MONSTER_OT) {
            let bytes = bundles.read(&index, &rec)?;
            let text = decode_utf16(&bytes);
            match patches::patch_monster_ot(&text) {
                Some(new_text) => {
                    let new_bytes = encode_utf16(&new_text);
                    if new_bytes != bytes {
                        edits.push((patches::MONSTER_OT.to_string(), new_bytes));
                        detail.push("Always show enemy HP bars: monster.ot updated".into());
                    }
                }
                None => unchanged.push(patches::ID_MONSTERHP.into()),
            }
        } else {
            failed.push("monsterhpbar: monster.ot missing".into());
        }
    }

    // ---- minimap reveal ----
    if want(patches::ID_MINIMAP) {
        if version == GameVersion::Poe1 {
            progress("Patching minimap shaders...", 0.25);
            let mut minimap_edits = 0usize;
            let mut minimap_already = 0usize;
            for path in [
                patches::MINIMAP_VISIBILITY_FILE,
                patches::MINIMAP_BLENDING_FILE,
            ] {
                let Some(rec) = index.get(path) else {
                    failed.push(format!("minimapreveal: {path} missing"));
                    continue;
                };
                let bytes = bundles.read(&index, &rec)?;
                let text = latin1(&bytes);
                let (new_text, fit) = if path == patches::MINIMAP_VISIBILITY_FILE {
                    patches::edit_minimap_visibility(&text)
                } else {
                    patches::edit_minimap_blending(
                        &text,
                        patches::POE1_MINIMAP_FILL,
                        patches::POE1_MINIMAP_EDGE,
                    )
                };
                match fit {
                    patches::Fit::Edited => {
                        edits.push((path.to_string(), from_latin1(&new_text)));
                        minimap_edits += 1;
                    }
                    patches::Fit::AlreadyDone => minimap_already += 1,
                    patches::Fit::NoFit => failed.push(format!(
                        "minimapreveal: {path} has an unknown layout for this game version"
                    )),
                }
            }
            if minimap_edits == 0 && minimap_already == 2 {
                unchanged.push(patches::ID_MINIMAP.into());
            }
            detail.push(format!(
                "Reveal minimap: {minimap_edits} shader source file(s) updated, {minimap_already} already patched"
            ));
        } else {
            apply_minimap_blobs(
                &mut index,
                &mut bundles,
                &mut edits,
                &mut detail,
                &mut unchanged,
                &mut failed,
            );
        }
    }

    // ---- extra GgpXedit patches (Null*/Silent*/Mute*/Remove*/...) ----
    let extra_wanted: Vec<patches_extra::PatchDef> = patches_extra::all_extra()
        .into_iter()
        .filter(|p| want(p.id))
        .collect();
    if !extra_wanted.is_empty() {
        progress("Applying extra patches...", 0.35);
        let all_paths = index.all_paths().unwrap_or_default();
        for def in &extra_wanted {
            let mut n_files = 0usize;
            let mut n_edits = 0usize;
            let mut ctx: Option<patches_extra::Ctx> = None;
            for path in &all_paths {
                if !(def.handles)(path) {
                    continue;
                }
                let Some(rec) = index.get(path) else { continue };
                let bytes = bundles.read(&index, &rec)?;
                if let Some(raw_fn) = def.raw {
                    let c = ctx.get_or_insert_with(|| patches_extra::Ctx::new(def.id));
                    if let Some(new_bytes) = raw_fn(c, path, &bytes) {
                        edits.push((path.clone(), new_bytes));
                        n_edits += 1;
                    }
                    continue;
                }
                let text = if def.utf8 {
                    String::from_utf8_lossy(&bytes).into_owned()
                } else {
                    decode_utf16(&bytes)
                };
                let c = ctx.get_or_insert_with(|| patches_extra::Ctx::new(def.id));
                if let Some(new_text) = (def.transform)(c, path, &text) {
                    let new_bytes = if def.utf8 {
                        new_text.into_bytes()
                    } else {
                        encode_utf16(&new_text)
                    };
                    if new_bytes != bytes {
                        edits.push((path.clone(), new_bytes));
                        n_edits += 1;
                    }
                }
                n_files += 1;
            }
            let _ = n_files;
            if n_edits == 0 {
                unchanged.push(def.id.to_string());
            }
            detail.push(format!("{}: {n_edits} file(s) updated", def.name));
        }
    }

    // ---- step 2: write back ----
    if edits.is_empty() && !base_changed {
        state.index_sig = sha256_file(&idx_file);
        state.index_len = idx_bytes.len() as u64;
        state.zoom = zoom;
        state.applied_mods = wanted.to_vec();
        state.reverted = false;
        state.save(game_dir);
        return Ok(ApplySummary {
            changed_files: 0,
            detail,
            unchanged_mods: unchanged,
            failed_mods: failed,
        });
    }

    progress("Building modification bundles...", 0.6);

    // Record the pristine locations (for revert) before redirecting them.
    for (path, _) in &edits {
        let h = hash::path_hash(path);
        let key = format!("{h:016x}");
        if !state.saved.contains_key(&key) {
            if let Some(old) = index.files.get(&h) {
                if let Some(b) = index.bundles.get(old.bundle as usize) {
                    state.saved.insert(
                        key,
                        SavedRec {
                            bundle: b.name.clone(),
                            offset: old.offset,
                            size: old.size,
                        },
                    );
                }
            }
        }
    }

    // One small bundle per edited file: unique, non-overlapping, easy to drop.
    progress("Encoding modified files...", 0.7);
    let mut new_names: Vec<String> = Vec::new();
    for (path, bytes) in &edits {
        let h = hash::path_hash(path);
        let new_bundle_idx = alloc_edit_bundle(&mut index);
        let bundle_name = index.bundles[new_bundle_idx as usize].name.clone();
        let compressed = encode_bundle(bytes, INDEX_CODEC, INDEX_LEVEL)?;
        index.bundles[new_bundle_idx as usize].size = bytes.len() as u32;
        let target = bdir.join(format!("{bundle_name}.bundle.bin"));
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = target.with_extension("bin.tmp");
        std::fs::write(&tmp, &compressed)?;
        std::fs::rename(&tmp, &target).or_else(|_| {
            std::fs::copy(&tmp, &target)?;
            std::fs::remove_file(&tmp)
        })?;
        new_names.push(bundle_name);
        index.files.insert(
            h,
            crate::index::FileRec {
                bundle: new_bundle_idx,
                offset: 0,
                size: bytes.len() as u32,
            },
        );
    }

    // Delete bundle files that are no longer referenced (previous apply / stale).
    for old in old_own_names {
        if !new_names.contains(&old) {
            let _ = std::fs::remove_file(bdir.join(format!("{old}.bundle.bin")));
        }
    }
    if let Ok(rd) = std::fs::read_dir(bdir.join("poe2mm")) {
        let expected: Vec<String> = new_names
            .iter()
            .filter_map(|n| n.rsplit('/').next().map(|s| format!("{s}.bundle.bin")))
            .collect();
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.ends_with(".bundle.bin") && !expected.iter().any(|n| n == &name) {
                let _ = std::fs::remove_file(ent.path());
            }
        }
    }
    if new_names.is_empty() {
        let _ = std::fs::remove_dir(bdir.join("poe2mm"));
    }

    // ---- write index ----
    progress("Writing index...", 0.85);
    let raw = index.serialize();
    let new_index = encode_bundle(&raw, INDEX_CODEC, INDEX_LEVEL)?;
    write_index_file(&idx_file, &new_index)?;

    progress("Done", 1.0);
    state.index_sig = hash::sha256_hex(&new_index);
    state.index_len = new_index.len() as u64;
    state.zoom = zoom;
    state.applied_mods = wanted.to_vec();
    state.reverted = false;
    state.save(game_dir);

    Ok(ApplySummary {
        changed_files: edits.len(),
        detail,
        unchanged_mods: unchanged,
        failed_mods: failed,
    })
}

/// Everything the last apply put into the game, replayable after a patch.
#[derive(Clone, Debug)]
pub struct AppliedProfile {
    pub mods: Vec<String>,
    pub zoom: f32,
    pub source: &'static str,
}

/// Resolve the profile to replay: what the tool last applied (state file),
/// falling back to the user's saved settings when nothing was recorded yet.
pub fn replay_profile(game_dir: &Path) -> AppliedProfile {
    let state = State::load(game_dir);
    if state.zoom > 0.0 {
        return AppliedProfile { mods: state.applied_mods, zoom: state.zoom, source: "last applied state" };
    }
    let settings = Settings::load();
    let profile = version_for_install(game_dir).ok()
        .and_then(|version| settings.profile(version)).cloned().unwrap_or_default();
    AppliedProfile {
        mods: profile.wanted,
        zoom: profile.zoom,
        source: "settings",
    }
}

/// Re-apply the full applied profile after a game patch. This is intentionally
/// independent from the UI checkboxes and the zoom slider: it replays exactly
/// what was applied before (mods + zoom) so a patch never silently drops mods
/// the user did not touch.
pub fn reapply(game_dir: &Path, progress: &dyn Fn(&str, f32)) -> Result<(ApplySummary, AppliedProfile)> {
    let profile = replay_profile(game_dir);
    if profile.mods.is_empty() {
        bail!("nothing to re-apply: no mods have been applied yet");
    }
    let sum = apply(game_dir, &profile.mods, profile.zoom, progress)?;
    Ok((sum, profile))
}

/// Write the new index next to the old one and swap it in (rename with a
/// copy fallback for cross-device / locked-target cases).
fn write_index_file(idx_file: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = idx_file.with_extension("bin.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, idx_file).or_else(|_| {
        std::fs::copy(&tmp, idx_file)?;
        std::fs::remove_file(&tmp)
    })?;
    Ok(())
}

/// Revert our own edits (leaves anything the old tool changed untouched).
pub fn revert(game_dir: &Path) -> Result<usize> {
    if crate::game::install_running(game_dir) {
        bail!("Close the selected game before reverting mods");
    }
    let bdir = bundles_dir(game_dir);
    let idx_file = crate::index::index_path(&bdir);
    let idx_bytes = std::fs::read(&idx_file)?;
    let b = bundle::read_bundle(&idx_bytes)?;
    let mut index = Index::parse(&b.data)?;
    let mut state = State::load(game_dir);

    let (own_names, changed) = restore_our_edits(&mut index, &state)?;
    if changed {
        let raw = index.serialize();
        let new_index = encode_bundle(&raw, INDEX_CODEC, INDEX_LEVEL)?;
        write_index_file(&idx_file, &new_index)?;
        state.index_sig = hash::sha256_hex(&new_index);
        state.index_len = new_index.len() as u64;
    }
    let restored = own_names.len();
    state.saved.clear();
    state.reverted = true;
    state.save(game_dir);
    for name in own_names {
        let _ = std::fs::remove_file(bdir.join(format!("{name}.bundle.bin")));
    }
    let _ = std::fs::remove_dir(bdir.join("poe2mm"));
    Ok(restored)
}

/// Settings helper: is auto-apply enabled?
pub fn auto_should_apply(settings: &Settings, status: &Status, state: &State) -> bool {
    if !settings.active.auto_apply || state.reverted || status.game_running
        || state.applied_mods.is_empty() || state.index_sig.is_empty()
    {
        return false;
    }
    let index_sig = sha256_file(&crate::index::index_path(&bundles_dir(&status.game_dir)));
    !index_sig.is_empty() && index_sig != state.index_sig
}



/// PoE2 minimap reveal: replace the precompiled minimap shader blobs found by
/// content hash (DX12 + Vulkan).
fn apply_minimap_blobs(
    index: &mut Index,
    bundles: &mut GameBundles,
    edits: &mut Vec<(String, Vec<u8>)>,
    detail: &mut Vec<String>,
    unchanged: &mut Vec<String>,
    failed: &mut Vec<String>,
) {
    let mut minimap_edits = 0usize;
    let mut minimap_already = 0usize;
    let manifests = patches::shader_manifests();
    for m in &manifests {
        let dir = format!("cachedhlslshaders/{}", m.api);
        let mut found: Vec<(String, usize, bool)> = Vec::new(); // (path, entry idx, is_original)
        let known: Vec<(&str, usize)> = match m.api {
            "dx12" => vec![
                ("cachedhlslshaders/dx12/be003a8a07397f70f09f33eb2583da22", 0),
                ("cachedhlslshaders/dx12/74820b4303857ebab1ed0f0d413215fb", 1),
            ],
            _ => vec![
                ("cachedhlslshaders/vulkan/a10418eecad89d6de2a6a33e040d0e2e", 0),
                ("cachedhlslshaders/vulkan/243320e3b626af09268e7db577d2ce37", 1),
            ],
        };
        for (p, idx) in &known {
            if let Some(rec) = index.get(p) {
                let Ok(bytes) = bundles.read(index, &rec) else { continue };
                let h = hash::sha256_hex(&bytes);
                if h == m.entries[*idx].0 {
                    found.push((p.to_string(), *idx, true));
                } else if h == m.entries[*idx].1 {
                    found.push((p.to_string(), *idx, false));
                }
            }
        }
        if found.len() < m.entries.len() {
            let _ = index.ensure_dir_tree();
            if let Ok(paths) = index.dir_paths(&dir) {
                for p in paths {
                    if found.iter().any(|(q, _, _)| q == &p) {
                        continue;
                    }
                    let Some(rec) = index.get(&p) else { continue };
                    let Ok(bytes) = bundles.read(index, &rec) else { continue };
                    let h = hash::sha256_hex(&bytes);
                    for (i, e) in m.entries.iter().enumerate() {
                        if (h == e.0 || h == e.1) && !found.iter().any(|(_, j, _)| *j == i) {
                            found.push((p.clone(), i, h == e.0));
                        }
                    }
                }
            }
        }
        if found.len() < m.entries.len() {
            failed.push(format!(
                "minimapreveal: {} shader blob(s) not found for this game version ({} of {})",
                m.api,
                found.len(),
                m.entries.len()
            ));
        }
        for (path, i, is_original) in found {
            if !is_original {
                minimap_already += 1;
                continue; // another tool already replaced it: leave it be
            }
            let e = &m.entries[i];
            match patches::embedded_shader_blobs()
                .into_iter()
                .find(|(api, repl, _)| *api == m.api && *repl == e.1)
            {
                Some(b) => {
                    edits.push((path, b.2.to_vec()));
                    minimap_edits += 1;
                }
                None => failed.push(format!("minimapreveal: embedded shader blob missing for {}", e.1)),
            }
        }
    }
    if minimap_edits == 0
        && minimap_already > 0
        && !failed.iter().any(|f| f.starts_with("minimapreveal"))
    {
        unchanged.push(patches::ID_MINIMAP.into());
    }
    detail.push(format!(
        "Reveal minimap: {minimap_edits} shader blob(s) replaced, {minimap_already} already replaced by another tool"
    ));
}

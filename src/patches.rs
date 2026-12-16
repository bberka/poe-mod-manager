//! The three mods, ported from the original GgpXedit patcher logic.
//!
//! * `forcezoom`     – Force Camera Zoom (edits `.ot` text files)
//! * `monsterhpbar`  – Always Show Monster HP Bar (edits `monster.ot`)
//! * `minimapreveal` – Minimap Reveal (replaces precompiled shader blobs by hash)
//!
//! All three are expressed as: given the original file bytes, return the new
//! bytes (or `None` when the file does not need changing / is already patched).

use anyhow::{bail, Result};
use regex::Regex;
use std::sync::OnceLock;

pub const ID_FORCEZOOM: &str = "forcezoom";
pub const ID_MONSTERHP: &str = "monsterhpbar";
pub const ID_MINIMAP: &str = "minimapreveal";

/// All mod ids, in UI order.
pub const ALL: [&str; 3] = [ID_FORCEZOOM, ID_MONSTERHP, ID_MINIMAP];

pub fn display_name(id: &str) -> &'static str {
    match id {
        ID_FORCEZOOM => "Force camera zoom",
        ID_MONSTERHP => "Always show enemy HP bars",
        ID_MINIMAP => "Reveal minimap",
        _ => "Unknown",
    }
}

pub fn description(id: &str) -> &'static str {
    match id {
        ID_FORCEZOOM => "Locks the camera at a fixed zoom level (default 1.9x) for the player and boss cameras.",
        ID_MONSTERHP => "Every monster shows its health bar (max life / energy shield set to 1).",
        ID_MINIMAP => "Reveals the entire minimap by swapping the precompiled minimap shaders (DX12 + Vulkan).",
        _ => "",
    }
}

// ---------------------------------------------------------------------------
// Force camera zoom
// ---------------------------------------------------------------------------

/// The files the zoom patch touches (PoE2 list from the original patcher).
pub const FORCEZOOM_TARGETS: &[&str] = &[
    "metadata/characters/character.ot",
    "metadata/miscellaneousobjects/brequel/chayulazoom.ot",
    "metadata/miscellaneousobjects/brequel/treetree.ot",
    "metadata/miscellaneousobjects/camerazoom/act5statue.ot",
    "metadata/miscellaneousobjects/camerazoom/atlasexile2_highangle.ot",
    "metadata/miscellaneousobjects/camerazoom/delvehub.ot",
    "metadata/miscellaneousobjects/camerazoom/estatesgate.ot",
    "metadata/miscellaneousobjects/camerazoom/g3_4zoomout.ot",
    "metadata/miscellaneousobjects/camerazoom/kingsmarchdock.ot",
    "metadata/miscellaneousobjects/camerazoom/kitavaboss.ot",
    "metadata/miscellaneousobjects/camerazoom/majorpullback.ot",
    "metadata/miscellaneousobjects/camerazoom/minorpullback.ot",
    "metadata/miscellaneousobjects/camerazoom/minorpullback_largeradius.ot",
    "metadata/miscellaneousobjects/camerazoom/minorzoomin.ot",
    "metadata/miscellaneousobjects/camerazoom/sanctumpedestal.ot",
    "metadata/miscellaneousobjects/camerazoom/titanvalleyexitzoom.ot",
    "metadata/miscellaneousobjects/camerazoom/titanvalleyzoom.ot",
    "metadata/miscellaneousobjects/camerazoom/treeofsouls.ot",
    "metadata/miscellaneousobjects/camerazoom/trialmasterboss.ot",
    "metadata/miscellaneousobjects/endgame/towercompletion.ot",
    "metadata/monsters/bossbase.ot",
    "metadata/monsters/domerius/lumerius.ot",
    "metadata/monsters/doryanimechsuit/doryanimech.ot",
    "metadata/monsters/doryanimechsuit/doryanimechmap_.ot",
    "metadata/monsters/faridunolroth/objects/captivewaterdjinn.ot",
    "metadata/monsters/leagueincursionnew/atziriboss/atziribossphasetwo.ot",
    "metadata/monsters/marakethsanctumtrial/boss/apparitionboss/arenacentrebutton.ot",
    "metadata/monsters/marakethsanctumtrial/boss/sentinels/sentinelmaceboss.ot",
    "metadata/monsters/npc/hoodedmentorpathofexilesummon.ot",
    "metadata/monsters/precursorreactorguardians/geneticsscientists/geneticsscientistfemale_.ot",
    "metadata/monsters/precursorreactorguardians/geneticsscientists/geneticsscientistmale.ot",
    "metadata/monsters/precursorreactorguardians/geneticsscientists/standalones/geneticsscientistfemalestandalone.ot",
    "metadata/monsters/precursorreactorguardians/geneticsscientists/standalones/geneticsscientistmalestandalone.ot",
    "metadata/monsters/thebeast/phase1/thebeastphase1.ot",
    "metadata/monsters/thebeast/phase2/thebeastphase2.ot",
    "metadata/monsters/thebeast/phase3/objects/phase1standin.ot",
    "metadata/monsters/thebeast/phase3/thebeastphase3.ot",
    "metadata/terrain/gallows/act1/1_15/objects/pancontroller.ot",
    "metadata/terrain/gallows/act3/3_2_2/objects/bosszoomnode.ot",
    "metadata/terrain/gallows/act3/3_town/objects/sunkencityentrance.ot",
    "metadata/terrain/gallows/act3/3_town/objects/sunkendoor.ot",
    "metadata/terrain/gallows/act4/4_12/objects/precursorforgezoom.ot",
    "metadata/terrain/gallows/act4/4_5_1/objects/camerazoom.ot",
    "metadata/terrain/gallows/act5/5_13/objects/boss_pancontroller.ot",
    "metadata/terrain/gallows/act5/5_13/objects/boss_panremover.ot",
    "metadata/terrain/gallows/act5/5_13/objects/entrance_playerspawn.ot",
    "metadata/terrain/gallows/act5/5_15/objects/beast_pancontroller.ot",
    "metadata/terrain/gallows/act5/5_15/objects/bridge_zoom.ot",
    "metadata/terrain/gallows/act5/5_5/objects/camerazoom.ot",
    "metadata/terrain/gallows/act6/6_1/objects/countessentrancezoom.ot",
    "metadata/terrain/gallows/act6/6_5/objects/memory_pancontroller.ot",
    "metadata/terrain/gallows/endgame/sacredflame/objects/doorzoom.ot",
    "metadata/terrain/gallows/endgame/sacredflame/objects/precursorcomputercameranode.ot",
    "metadata/terrain/gallows/endgame/sacredflame/objects/sacredflameinteractionlocation.ot",
    "metadata/terrain/hideouts/ziggurat/objects/mapdevicerings.ot",
    "metadata/terrain/maps/uniquereactor_01/objects/lifts/bosslift_tower.ot",
    "metadata/terrain/maps/uniquereactor_02/objects/bosslift_tower.ot",
    "metadata/terrain/maps/uniquereactor_03/objects/bosslift_tower.ot",
    "metadata/terrain/missions/hideouts/atlashideout/objects/optdevicezoom.ot",
    "metadata/terrain/missions/hideouts/racetrack/objects/cameramarker.ot",
    "metadata/terrain/testareas/programming/objects/zoom_node.ot",
];

pub const CHARACTER_OT: &str = "metadata/characters/character.ot";
pub const MONSTER_OT: &str = "metadata/monsters/monster.ot";

/// Default zoom factor (1.9x) used by the original tool.
pub const DEFAULT_ZOOM: f32 = 1.9;

const ZOOM_SENTINEL_PREFIX: &str = "CreateCameraZoomNode(1000000000.0f, 1000000000.0f";
pub const SENTINEL_PREFIX_CHECK: &str = ZOOM_SENTINEL_PREFIX;

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Find the next camera call `[word.]*(Create|Clear)Camera(Zoom|Pan)Node(s)? ( ... ) ;`
/// starting at or after `from`. Returns `(start, end, arg_start)`.
fn find_camera_call(text: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i < text.len() {
        // find keyword
        let mut found_kw: Option<(usize, usize)> = None;
        for kw in [
            "CreateCameraZoomNode",
            "CreateCameraPanNode",
            "ClearCameraZoomNode",
            "ClearCameraPanNode",
        ] {
            if text[i..].starts_with(kw.as_bytes()) {
                found_kw = Some((i, i + kw.len()));
                break;
            }
        }
        let Some((kw_start, mut p)) = found_kw else {
            i += 1;
            continue;
        };
        // allow optional 's' suffix
        if p < text.len() && text[p] == b's' {
            p += 1;
        }
        // skip whitespace, expect '('
        let mut q = p;
        while q < text.len() && text[q].is_ascii_whitespace() {
            q += 1;
        }
        if q >= text.len() || text[q] != b'(' {
            i = kw_start + 1;
            continue;
        }
        // scan until ';', tracking the last ')' before it
        let arg_start = q + 1;
        let mut j = q;
        let mut last_paren = None;
        while j < text.len() && text[j] != b';' {
            if text[j] == b')' {
                last_paren = Some(j);
            }
            j += 1;
        }
        if j >= text.len() || text[j] != b';' {
            i = kw_start + 1;
            continue;
        }
        let Some(rp) = last_paren else {
            i = kw_start + 1;
            continue;
        };
        // include trailing whitespace before ';' as the regex's \s*; does
        // walk backwards over preceding `word.` chains for the full start
        let mut start = kw_start;
        loop {
            let mut k = start;
            while k > 0 && is_word_byte(text[k - 1]) {
                k -= 1;
            }
            if k > 0 && text[k - 1] == b'.' && k > 1 {
                start = k - 1;
                // continue to include the word before the dot
                let mut w = start;
                while w > 0 && is_word_byte(text[w - 1]) {
                    w -= 1;
                }
                if w == start {
                    // dot not preceded by a word: stop (keep dot included)
                    break;
                }
                start = w;
            } else {
                break;
            }
        }
        // check the argument doesn't start with 1000000000
        let mut a = arg_start;
        while a < rp && text[a].is_ascii_whitespace() {
            a += 1;
        }
        if text[a..rp].starts_with(b"1000000000") {
            i = kw_start + 1;
            continue;
        }
        return Some((start, j + 1));
    }
    None
}

/// Strip camera zoom / pan calls from a `.ot` file, except those nested inside a
/// larger expression (kept, like the original). Returns (text, number_kept).
pub fn remove_camera_calls(text: &str) -> (String, usize) {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut kept = 0usize;
    let mut pos = 0usize;
    while let Some((start, end)) = find_camera_call(bytes, pos) {
        out.push_str(&text[pos..start]);
        // check left context: previous non-whitespace char in [start]
        let mut k = start;
        let mut is_expr = false;
        while k > 0 {
            k -= 1;
            let c = bytes[k];
            if c.is_ascii_whitespace() {
                continue;
            }
            is_expr = matches!(c, b'(' | b',' | b'.' | b'=');
            break;
        }
        if is_expr {
            kept += 1;
            out.push_str(&text[start..end]);
        }
        pos = end;
    }
    out.push_str(&text[pos..]);
    (out, kept)
}

/// Strip camera zoom / pan calls from a `.ot` file, except those nested inside a
/// larger expression (kept, like the original). Returns (text, number_kept).
pub fn remove_camera_calls_old_marker() {}

fn format_zoom(zoom: f32) -> String {
    // 1.9 -> "1.9", 2.0 -> "2.0", 1.25 -> "1.25"
    let s = format!("{zoom}");
    if s.contains('.') {
        s
    } else {
        format!("{s}.0")
    }
}

/// Apply the zoom patch to `character.ot` (UTF-16LE text, as stored in the game).
pub fn patch_character_ot(input: &str, zoom: f32) -> Option<String> {
    let (mut text, _kept) = remove_camera_calls(input);
    let mut changed = text != input;
    let z = format_zoom(zoom);
    let sentinel_re =
        Regex::new(r"CreateCameraZoomNode\(1000000000\.0f, 1000000000\.0f, ([0-9.]+)f\)").unwrap();
    if let Some(c) = sentinel_re.captures(&text) {
        // already patched: update the zoom factor in place if it differs
        if c.get(1).map(|m| m.as_str()) != Some(z.as_str()) {
            let whole = c.get(0).unwrap();
            let new_call = format!(
                "CreateCameraZoomNode(1000000000.0f, 1000000000.0f, {z}f)"
            );
            let mut t = String::with_capacity(text.len());
            t.push_str(&text[..whole.start()]);
            t.push_str(&new_call);
            t.push_str(&text[whole.end()..]);
            text = t;
            changed = true;
        }
    } else {
        let injection = format!(
            "on_initial_position_set = {{ CreateCameraZoomNode(1000000000.0f, 1000000000.0f, {z}f); }}"
        );
        let re = Regex::new(r"(\tteam = 1)(\r?\n)(\})").unwrap();
        if let Some(c) = re.captures(&text) {
            let nl = &c[2];
            let whole = c.get(0).unwrap();
            let replaced = format!("{}{nl}\t{injection}{nl}}}", &c[1]);
            let mut new_text =
                String::with_capacity(text.len() - whole.len() + replaced.len());
            new_text.push_str(&text[..whole.start()]);
            new_text.push_str(&replaced);
            new_text.push_str(&text[whole.end()..]);
            if new_text != text {
                text = new_text;
                changed = true;
            }
        }
    }
    if changed {
        Some(text)
    } else {
        None
    }
}

/// Apply the zoom patch to any other `.ot` target (strip camera calls only).
pub fn patch_other_ot(input: &str) -> Option<String> {
    let (text, _) = remove_camera_calls(input);
    if text != input {
        Some(text)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Monster HP bars
// ---------------------------------------------------------------------------

fn stats_open_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^[ \t]*Stats[ \t]*\r?\n[ \t]*\{[ \t]*\r?\n").unwrap())
}

/// Insert the two stat lines at the top of the `Stats {` block of `monster.ot`
/// (UTF-16LE text). Already patched -> None.
pub fn patch_monster_ot(input: &str) -> Option<String> {
    if input.contains("base_maximum_life = 1") && input.contains("base_maximum_energy_shield = 1") {
        return None;
    }
    let m = stats_open_re().find(input)?;
    let nl = if input.contains("\r\n") { "\r\n" } else { "\n" };
    let ins = format!(
        "\tbase_maximum_energy_shield = 1{nl}\tbase_maximum_life = 1{nl}"
    );
    let mut out = String::with_capacity(input.len() + ins.len());
    out.push_str(&input[..m.end()]);
    out.push_str(&ins);
    out.push_str(&input[m.end()..]);
    Some(out)
}

// ---------------------------------------------------------------------------
// Minimap reveal: shader blob manifests
// ---------------------------------------------------------------------------

/// Shim for the cached compiled shader manifest of a given API ("dx12" or "vulkan").
pub struct ShaderManifest {
    pub api: &'static str,
    /// original blob sha256 (hex, lowercase) -> replacement blob sha256
    pub entries: Vec<(String, String, String)>, // (orig, repl, source path)
}

pub fn shader_manifests() -> Vec<ShaderManifest> {
    vec![
        ShaderManifest {
            api: "dx12",
            entries: vec![
                (
                    "1219f9d287a05c94b5a58fee69d0edec80e0d16f336e7d59aa33163fe90bf764".into(),
                    "9c35c2d4209d3c13336180dd7b169a09246097c1985a38894ce940dba612238f".into(),
                    "shaders/minimap_visibility_pixel.hlsl".into(),
                ),
                (
                    "be188a30f144ad8eadcd1e63230d90a34e3cdb51542a34591e384b259e167416".into(),
                    "d6d5691d6ecfcb4c5e59d3b95d71447aa8bb4b6b371b6031463e1f0776fa20be".into(),
                    "shaders/minimap_blending_pixel.hlsl".into(),
                ),
            ],
        },
        ShaderManifest {
            api: "vulkan",
            entries: vec![
                (
                    "ebb6e59f8433f89d617efb96d310840323cbf0c4e69a51b97045022713e8777a".into(),
                    "7bbfa38e3667e5c37000b96ca0b54f7fb344c4ebb45f7abfa4b4247f82404bdf".into(),
                    "shaders/minimap_visibility_pixel.hlsl".into(),
                ),
                (
                    "2612b8300b4ecc9b2fd20b88618dfb8c5c61ded62ac431cf5ba3772135fbee37".into(),
                    "2a2e698e8973d819489b033d3c3cfcba21641551026bf15d45b0e801a037cfea".into(),
                    "shaders/minimap_blending_pixel.hlsl".into(),
                ),
            ],
        },
    ]
}

/// Load the prebuilt replacement shader blobs embedded in the binary at compile
/// time. Returns (api, replacement_sha256, bytes).
pub fn embedded_shader_blobs() -> Vec<(&'static str, &'static str, &'static [u8])> {
    vec![
        (
            "dx12",
            "9c35c2d4209d3c13336180dd7b169a09246097c1985a38894ce940dba612238f",
            include_bytes!("../assets/poe2/minimapreveal/dx12/9c35c2d4209d3c13336180dd7b169a09246097c1985a38894ce940dba612238f"),
        ),
        (
            "dx12",
            "d6d5691d6ecfcb4c5e59d3b95d71447aa8bb4b6b371b6031463e1f0776fa20be",
            include_bytes!("../assets/poe2/minimapreveal/dx12/d6d5691d6ecfcb4c5e59d3b95d71447aa8bb4b6b371b6031463e1f0776fa20be"),
        ),
        (
            "vulkan",
            "7bbfa38e3667e5c37000b96ca0b54f7fb344c4ebb45f7abfa4b4247f82404bdf",
            include_bytes!("../assets/poe2/minimapreveal/vulkan/7bbfa38e3667e5c37000b96ca0b54f7fb344c4ebb45f7abfa4b4247f82404bdf"),
        ),
        (
            "vulkan",
            "2a2e698e8973d819489b033d3c3cfcba21641551026bf15d45b0e801a037cfea",
            include_bytes!("../assets/poe2/minimapreveal/vulkan/2a2e698e8973d819489b033d3c3cfcba21641551026bf15d45b0e801a037cfea"),
        ),
    ]
}

pub fn validate_embedded_blobs() -> Result<()> {
    for (_api, repl, bytes) in embedded_shader_blobs() {
        let h = crate::hash::sha256_hex(bytes);
        if h != repl {
            bail!("embedded shader blob hash mismatch: expected {repl}, got {h}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_removes_and_injects() {
        let text = "x\r\n\tteam = 1\r\n}\r\n\tCreateCameraZoomNode(100.0f, 100.0f, 1.0f);\r\n";
        let out = patch_character_ot(text, 1.9).unwrap();
        assert!(!out.contains("CreateCameraZoomNode(100.0f"));
        assert!(out.contains("CreateCameraZoomNode(1000000000.0f, 1000000000.0f, 1.9f);"));
        // already patched -> None
        assert!(patch_character_ot(&out, 1.9).is_none());
    }

    #[test]
    fn monster_inserts_stats() {
        let text = "Stats\r\n{\r\n\tfoo = 1\r\n}\r\n";
        let out = patch_monster_ot(text).unwrap();
        assert!(out.contains("\tbase_maximum_energy_shield = 1\r\n\tbase_maximum_life = 1\r\n\tfoo = 1"));
        assert!(patch_monster_ot(&out).is_none());
    }

    #[test]
    fn embedded_hashes_ok() {
        validate_embedded_blobs().unwrap();
    }
}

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

/// The zoom targets for Path of Exile 1 (the original patcher's `Poe1Targets`).
pub const POE1_FORCEZOOM_TARGETS: &[&str] = &[
    "metadata/characters/character.ot",
    "metadata/miscellaneousobjects/blackstararena/blackstar.ot",
    "metadata/miscellaneousobjects/brequel/chayulazoom.ot",
    "metadata/miscellaneousobjects/brequel/treetree.ot",
    "metadata/miscellaneousobjects/camerazoom/act53bstatue.ot",
    "metadata/miscellaneousobjects/camerazoom/act5statue.ot",
    "metadata/miscellaneousobjects/camerazoom/act5templarcourtsdoorway.ot",
    "metadata/miscellaneousobjects/camerazoom/act6beacon.ot",
    "metadata/miscellaneousobjects/camerazoom/ascentteleporter.ot",
    "metadata/miscellaneousobjects/camerazoom/atlasexile2_highangle.ot",
    "metadata/miscellaneousobjects/camerazoom/atlasexile5_highangle.ot",
    "metadata/miscellaneousobjects/camerazoom/atlasexiles_highangle.ot",
    "metadata/miscellaneousobjects/camerazoom/betrayalfortress.ot",
    "metadata/miscellaneousobjects/camerazoom/crimsonpriestboss.ot",
    "metadata/miscellaneousobjects/camerazoom/delvehub.ot",
    "metadata/miscellaneousobjects/camerazoom/inquisitortaunt.ot",
    "metadata/miscellaneousobjects/camerazoom/kitavaboss.ot",
    "metadata/miscellaneousobjects/camerazoom/kitavabosscopse.ot",
    "metadata/miscellaneousobjects/camerazoom/minorpullback.ot",
    "metadata/miscellaneousobjects/camerazoom/trialmasterboss.ot",
    "metadata/miscellaneousobjects/camerazoom/unholytriolootzoom.ot",
    "metadata/monsters/atlasexiles/orionarenaobjects/orionapparitionhideout.ot",
    "metadata/monsters/atlasmemories/benevolenceboss/npc/floatingzana.ot",
    "metadata/monsters/atlasmemories/benevolenceboss/spectaculardemonboss.ot",
    "metadata/monsters/atlasmemories/benevolenceboss/spectaculardemonbossgauntlet.ot",
    "metadata/monsters/atlasmemories/benevolenceboss/uber/spectaculardemonbossuber.ot",
    "metadata/monsters/bossbase.ot",
    "metadata/monsters/faridunleague/faridunsareshboss/saresh.ot",
    "metadata/monsters/leagueharvest/oshabi/oshabiboss.ot",
    "metadata/monsters/thecollector/thecollectorbase.ot",
    "metadata/npc/league/ancestral/hinekora.ot",
    "metadata/questobjects/epicdoor/epicdoor.ot",
    "metadata/terrain/leagues/faridun/arena/objects/faridunbossarenacentre.ot",
    "metadata/terrain/leagues/harvest/objects/soultree.ot",
    "metadata/terrain/leagues/settlers/objects/zoom_node.ot",
    "metadata/terrain/missions/hideouts/atlashideout/objects/optdevicezoom.ot",
    "metadata/terrain/missions/hideouts/racetrack/objects/cameramarker.ot",
    "metadata/terrain/testareas/programming/objects/zoom_node.ot",
];

/// The zoom files for one game.
pub fn forcezoom_targets(version: crate::game::GameVersion) -> &'static [&'static str] {
    match version {
        crate::game::GameVersion::Poe1 => POE1_FORCEZOOM_TARGETS,
        crate::game::GameVersion::Poe2 => FORCEZOOM_TARGETS,
    }
}

pub const CHARACTER_OT: &str = "metadata/characters/character.ot";
pub const MONSTER_OT: &str = "metadata/monsters/monster.ot";

pub const MINIMAP_VISIBILITY_FILE: &str = "shaders/minimap_visibility_pixel.hlsl";
pub const MINIMAP_BLENDING_FILE: &str = "shaders/minimap_blending_pixel.hlsl";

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

// ---------------------------------------------------------------------------
// Minimap reveal for PoE1: edits the shader source (.hlsl) instead of swapping
// precompiled blobs. Port of the original MinimapRevealPatch source-edit path.
// ---------------------------------------------------------------------------

/// PoE1 minimap colours (the original patcher's Poe1Fill/Poe1Edge).
pub const POE1_MINIMAP_FILL: &str = "float4(0.0f, 0.0f, 0.0f, 0.08f)";
pub const POE1_MINIMAP_EDGE: &str = "float4(7.0f, 9.0f, 9.0f, 0.08f)";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    Edited,
    AlreadyDone,
    NoFit,
}

/// Replacement body shared by the visibility edit: forces the minimap visible.
fn minimap_rules_helper(nl: &str) -> String {
    [
        "float4 MinimapRevealRules( float4 res_color )",
        "{",
        "\tif(visibility_reset > 0.5f)",
        "\t\treturn float4(0.0f, 0.0f, 0.0f, 1.0f);",
        "\tif(visibility_fully_revealed > 0.5f)",
        "\t\tres_color.r = max(res_color.r, 1.0f);",
        "\tres_color.r = max(res_color.r, 0.18f);",
        "\treturn res_color;",
        "}",
        "",
        "",
    ]
    .join(nl)
}

/// Blank out comments and string literals (keeping newlines and length) so
/// regexes only see code. Same job as the original `CodeOnly`.
fn code_only(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = chars.clone();
    let n = chars.len();
    let mut i = 0usize;
    let blank = |out: &mut Vec<char>, i: usize| {
        if out[i] != '\n' && out[i] != '\r' {
            out[i] = ' ';
        }
    };
    while i < n {
        let c = chars[i];
        if c == '/' && i + 1 < n && chars[i + 1] == '/' {
            while i < n && chars[i] != '\n' && chars[i] != '\r' {
                blank(&mut out, i);
                i += 1;
            }
        } else if c == '/' && i + 1 < n && chars[i + 1] == '*' {
            let end = text[i + 2..]
                .find("*/")
                .map(|p| i + 2 + p + 2)
                .unwrap_or(n);
            while i < end {
                blank(&mut out, i);
                i += 1;
            }
        } else if c == '"' {
            blank(&mut out, i);
            i += 1;
            while i < n && chars[i] != '"' && chars[i] != '\n' && chars[i] != '\r' {
                if chars[i] == '\\' && i + 1 < n {
                    blank(&mut out, i);
                    i += 1;
                }
                blank(&mut out, i);
                i += 1;
            }
            if i < n && chars[i] == '"' {
                blank(&mut out, i);
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out.into_iter().collect()
}

fn trim_range(chars: &[char], mut start: usize, mut end: usize) -> (usize, usize) {
    while start < end && chars[start].is_whitespace() {
        start += 1;
    }
    while end > start && chars[end - 1].is_whitespace() {
        end -= 1;
    }
    (start, end)
}

/// Split the arguments of the call whose `(` is at `open` in `code`.
fn split_call_args(code: &[char], open: usize) -> Option<Vec<(usize, usize)>> {
    let mut list = Vec::new();
    let mut depth = 0i32;
    let mut start = open + 1;
    for i in open..code.len() {
        match code[i] {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    list.push(trim_range(code, start, i));
                    return Some(list);
                }
            }
            ',' if depth == 1 => {
                list.push(trim_range(code, start, i));
                start = i + 1;
            }
            ';' | '{' | '}' => return None,
            _ => {}
        }
    }
    None
}

/// PoE1 `shaders/minimap_visibility_pixel.hlsl` edit: wrap every return value
/// of `RenderVisibility` in `MinimapRevealRules(...)` and add the rules helper.
pub fn edit_minimap_visibility(text: &str) -> (String, Fit) {
    let code = code_only(text);
    let rules_in_use = Regex::new(r"\bMinimapRevealRules\b").unwrap();
    let old_replacement =
        Regex::new(r"res_color\.r\s*=\s*max\s*\(\s*res_color\.r\s*,\s*0\.18f\s*\)").unwrap();
    if rules_in_use.is_match(&code) || old_replacement.is_match(&code) {
        return (text.to_string(), Fit::AlreadyDone);
    }
    let entry = Regex::new(r"\bfloat4\s+RenderVisibility\s*\(").unwrap();
    let entries: Vec<_> = entry.find_iter(&code).collect();
    if entries.len() != 1 {
        return (text.to_string(), Fit::NoFit);
    }
    let index = entries[0].start();
    let line_start = code[..index].rfind('\n').map(|p| p + 1).unwrap_or(0);
    if !code[line_start..index].trim().is_empty() {
        return (text.to_string(), Fit::NoFit);
    }
    // The previous non-whitespace char must close a block or a statement.
    let mut k = line_start;
    let mut prev_ok = false;
    while k > 0 {
        let ch = code.as_bytes()[k - 1] as char;
        if ch.is_whitespace() {
            k -= 1;
            continue;
        }
        prev_ok = ch == '}' || ch == ';';
        break;
    }
    if !prev_ok {
        return (text.to_string(), Fit::NoFit);
    }
    let before = &code[..line_start];
    if !Regex::new(r"\bvisibility_reset\b").unwrap().is_match(before)
        || !Regex::new(r"\bvisibility_fully_revealed\b").unwrap().is_match(before)
    {
        return (text.to_string(), Fit::NoFit);
    }
    let Some(brace_rel) = code[index..].find('{') else {
        return (text.to_string(), Fit::NoFit);
    };
    let open_brace = index + brace_rel;
    if code[index..open_brace].contains(';') {
        return (text.to_string(), Fit::NoFit);
    }
    let Some(close_brace) = crate::ao_text::hlsl_match_brace(text, open_brace) else {
        return (text.to_string(), Fit::NoFit);
    };
    let ret_re = Regex::new(r"\breturn\b").unwrap();
    let code_chars: Vec<char> = code.chars().collect();
    let mut inserts: Vec<(usize, String)> = Vec::new();
    for m in ret_re.find_iter(&code) {
        if m.start() < open_brace {
            continue;
        }
        if m.start() > close_brace {
            break;
        }
        let Some(semi) = code[m.start()..].find(';').map(|p| m.start() + p) else {
            return (text.to_string(), Fit::NoFit);
        };
        if semi > close_brace {
            return (text.to_string(), Fit::NoFit);
        }
        let (a, b) = trim_range(&code_chars, m.end(), semi);
        if a == b {
            return (text.to_string(), Fit::NoFit);
        }
        inserts.push((a, "MinimapRevealRules(".to_string()));
        inserts.push((b, ")".to_string()));
    }
    if inserts.is_empty() {
        return (text.to_string(), Fit::NoFit);
    }
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    inserts.push((line_start, minimap_rules_helper(nl)));
    inserts.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = text.to_string();
    for (at, what) in inserts {
        out.insert_str(at, &what);
    }
    (out, Fit::Edited)
}

/// PoE1 `shaders/minimap_blending_pixel.hlsl` edit: swap the walkability fill
/// and edge colour literals in `walkability_map_color = lerp(...)`.
pub fn edit_minimap_blending(text: &str, fill_color: &str, edge_color: &str) -> (String, Fit) {
    let code = code_only(text);
    let code_chars: Vec<char> = code.chars().collect();
    let map_lerp = Regex::new(r"\bfloat4\s+walkability_map_color\s*=\s*lerp\s*\(").unwrap();
    let lers: Vec<_> = map_lerp.find_iter(&code).collect();
    if lers.len() != 1 {
        return (text.to_string(), Fit::NoFit);
    }
    let lerp = &lers[0];
    let open = lerp.start() + lerp.as_str().len() - 1;
    let Some(args) = split_call_args(&code_chars, open) else {
        return (text.to_string(), Fit::NoFit);
    };
    if args.len() != 3 || args.iter().any(|(a, b)| a == b) {
        return (text.to_string(), Fit::NoFit);
    }
    let mut fill_range = args[0];
    let first_arg: String = code_chars[fill_range.0..fill_range.1].iter().collect();
    if first_arg == "walkable_color" {
        let decl = Regex::new(r"\bfloat4\s+walkable_color\s*=").unwrap();
        let decls: Vec<_> = decl.find_iter(&code).collect();
        if decls.len() == 1 && decls[0].start() < lerp.start() {
            let after = decls[0].end();
            if let Some(semi) = code[after..].find(';').map(|p| after + p) {
                if semi > after && semi < lerp.start() {
                    let t = trim_range(&code_chars, after, semi);
                    if t.0 < t.1 {
                        fill_range = t;
                    }
                }
            }
        }
    }
    let mut out = text.to_string();
    let mut edits = vec![(args[1], edge_color.to_string()), (fill_range, fill_color.to_string())];
    edits.sort_by(|a, b| b.0 .0.cmp(&a.0 .0));
    for ((start, end), what) in edits {
        let bs = char_to_byte(text, start);
        let be = char_to_byte(text, end);
        out.replace_range(bs..be, &what);
    }
    if out == text {
        (text.to_string(), Fit::AlreadyDone)
    } else {
        (out, Fit::Edited)
    }
}

fn char_to_byte(s: &str, char_index: usize) -> usize {
    s.char_indices()
        .nth(char_index)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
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

    #[test]
    fn poe1_minimap_visibility_edit_wraps_returns() {
        // Mirrors the real PoE1 file: a CBUFFER with both flags, a helper function
        // ending in `}` right before the entry point.
        let src = "CBUFFER_BEGIN( cminimap_visibility_pixel )\n\tfloat visibility_fully_revealed;\n\tfloat visibility_reset;\nCBUFFER_END\n\nfloat Helper( float x )\n{\n\treturn x;\n}\n\nfloat4 RenderVisibility( const PS_INPUT input ) : PIXEL_RETURN_SEMANTIC\n{\n\tfloat4 res_color = float4(0,0,0,1);\n\treturn res_color;\n}\n";
        let (out, fit) = edit_minimap_visibility(src);
        assert_eq!(fit, Fit::Edited, "out = {out}");
        assert!(out.contains("MinimapRevealRules(res_color)"));
        assert!(out.contains("float4 MinimapRevealRules( float4 res_color )"));
        // second pass is a no-op
        assert_eq!(edit_minimap_visibility(&out).1, Fit::AlreadyDone);
        // a file without the entry point is refused rather than mangled
        assert_eq!(edit_minimap_visibility("void Nothing() {}").1, Fit::NoFit);
    }

    #[test]
    fn poe1_minimap_blending_edit_swaps_colors() {
        let src = "float4 BlendMinimap()\n{\n\tfloat4 walkable_color = float4(1.0f, 1.0f, 1.0f, 0.01f);\n\tfloat4 walkability_map_color = lerp(walkable_color, float4(0.5f, 0.5f, 1.0f, 0.5f), r);\n\treturn walkability_map_color;\n}\n";
        let (out, fit) = edit_minimap_blending(src, POE1_MINIMAP_FILL, POE1_MINIMAP_EDGE);
        assert_eq!(fit, Fit::Edited);
        assert!(out.contains("float4 walkable_color = float4(0.0f, 0.0f, 0.0f, 0.08f);"));
        assert!(out.contains("float4(7.0f, 9.0f, 9.0f, 0.08f)"));
        assert_eq!(
            edit_minimap_blending(&out, POE1_MINIMAP_FILL, POE1_MINIMAP_EDGE).1,
            Fit::AlreadyDone
        );
    }

    #[test]
    fn forcezoom_targets_differ_per_game() {
        assert_eq!(forcezoom_targets(crate::game::GameVersion::Poe1).len(), 38);
        assert_eq!(forcezoom_targets(crate::game::GameVersion::Poe2).len(), 61);
    }
}

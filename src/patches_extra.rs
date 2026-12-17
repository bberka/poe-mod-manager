//! Extra GgpXedit patches ported to Rust (Null*, Silent*, Mute*, Remove*,
//! SingleParticleFlow, NullRender/Shaders/Ffx/Materials).
//!
//! Each patch declares the file extensions and a `handles` + `transform`
//! function over the decoded file text (UTF-16LE for .ot/.ao/.atl, UTF-8 for
//! text formats).

use crate::ao_text as at;
use regex::Regex;
use std::sync::OnceLock;

pub struct PatchDef {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// true: UTF-8 text file, false: UTF-16LE text file.
    pub utf8: bool,
    /// Selects files this patch touches (path is lowercase).
    pub handles: fn(&str) -> bool,
    /// Transform the decoded text. Returns Some(new) when it changed.
    pub transform: fn(&Ctx, &str, &str) -> Option<String>,
    /// Optional raw-bytes transform for UTF-16 delete-block patches.
    pub raw: Option<fn(&Ctx, &str, &[u8]) -> Option<Vec<u8>>>,
}

pub struct Ctx {
    pub filter: at::Filter,
    pub keep: Vec<String>,
}

impl Ctx {
    pub fn new(id: &str) -> Self {
        let mut filter = at::Filter::new();
        filter.add_rule_lines(&at::rule_lines("global.txt"));
        for name in toggle_rule_files(id) {
            filter.add_rule_lines(&at::rule_lines(name));
        }
        let keep = at::rule_lines("nullaoparticles.txt")
            .into_iter()
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        Ctx { filter, keep }
    }
}

fn toggle_rule_files(id: &str) -> &'static [&'static str] {
    match id {
        "nulldarkness" => &["nulldarkness.txt"],
        "nullenvironment" => &["nullenvironment.txt"],
        "nullenvironmentsounds" => &["nullenvironmentsounds.txt"],
        "nullenvironmentfx" => &["nullenvironmentfx.txt"],
        "nulleffects" => &["nulleffects.txt"],
        "nullmtx" => &["nullmtx.txt"],
        "nullitemmodels" => &["nullitemmodels.txt"],
        "nullwakepets" => &["nullwakepetsx.txt"],
        "silentmonsters" => &["silentmonsters.txt"],
        "silentworld" => &["silentworld.txt"],
        _ => &[],
    }
}

fn ext_is(path: &str, ext: &str) -> bool {
    path.to_lowercase().ends_with(ext)
}

fn starts(path: &str, prefix: &str) -> bool {
    path.to_lowercase().starts_with(prefix)
}

fn eq_ci(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn in_list(path: &str, list: &[&str]) -> bool {
    list.iter().any(|p| eq_ci(path, p))
}

/// Replace `"key": true` with `"key":false`. Returns (text, changed).
fn flag_false(text: &str, key: &str) -> (String, bool) {
    let pat = format!(r#""{}"\s*:\s*true"#, regex::escape(key));
    let Ok(re) = Regex::new(&pat) else {
        return (text.to_string(), false);
    };
    let repl = format!(r#""{key}":false"#);
    let out = re.replace_all(text, repl.as_str()).into_owned();
    let changed = out != text;
    (out, changed)
}

// ---------------------------------------------------------------------------
// .env / JSON patches
// ---------------------------------------------------------------------------

fn null_fog(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let mut out = input.to_string();
    let mut changed = false;
    for key in ["exp_fog_is_enabled", "linear_fog_is_enabled"] {
        let (o, c) = flag_false(&out, key);
        out = o;
        changed |= c;
    }
    // ssf_* numbers -> 0.0 unless already 0
    let re = Regex::new(
        r#""(ssf_color_alpha|ssf_feathering|ssf_disperse_radius|ssf_layer_count|ssf_turbulence|ssf_thickness)"(\s*:\s*)(-?\d+(?:\.\d+)?)"#,
    )
    .unwrap();
    let new_out = re
        .replace_all(&out, |c: &regex::Captures| {
            let v = c[3].parse::<f64>().unwrap_or(0.0);
            if v == 0.0 {
                c[0].to_string()
            } else {
                format!("\"{}\"{}0.0", &c[1], &c[2])
            }
        })
        .into_owned();
    if new_out != out {
        out = new_out;
        changed = true;
    }
    changed.then_some(out)
}

fn null_shadows(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let mut out = input.to_string();
    let mut changed = false;
    for key in ["shadows_enabled", "use_forced_screenspace_shadows"] {
        let (o, c) = flag_false(&out, key);
        out = o;
        changed |= c;
    }
    changed.then_some(out)
}

fn null_environment(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let mut out = input.to_string();
    for block in [
        "player_light",
        "area",
        "water",
        "post_transform",
        "post_processing",
        "global_illumination",
        "effect_spawner",
    ] {
        out = at::json_empty_block(&out, block).0;
    }
    (out != input).then_some(out)
}

fn null_darkness(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let mut out = at::json_empty_block(input, "environment_mapping").0;
    out = at::json_empty_block_if(&out, "directional_light", "multiplier", |v| v < 1.0).0;
    (out != input).then_some(out)
}

fn null_environment_sounds(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let out = at::json_empty_block(input, "audio").0;
    (out != input).then_some(out)
}

// ---------------------------------------------------------------------------
// .ao patches
// ---------------------------------------------------------------------------

fn null_environment_fx(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let mut out = input.to_string();
    for block in ["Lights", "WindEvents", "EffectPack", "DecalEvents"] {
        out = at::empty_block(&out, block).0;
    }
    (out != input).then_some(out)
}

fn null_aoparticles(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let pl = path.to_lowercase();
    let path_keep = ctx.keep.iter().any(|k| pl.contains(k));
    let keep = |body: &str| {
        if path_keep {
            return true;
        }
        let bl = body.to_lowercase();
        ctx.keep.iter().any(|k| bl.contains(k))
    };
    let mut out = input.to_string();
    for block in ["ParticleEffects", "TrailsEffects"] {
        out = at::empty_block_unless(&out, block, keep).0;
    }
    (out != input).then_some(out)
}

fn null_mtx(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !mtx_rule_matches(path) {
        return None;
    }
    let mut out = input.to_string();
    for block in ["ParticleEffects", "TrailsEffects"] {
        out = at::empty_block(&out, block).0;
    }
    (out != input).then_some(out)
}

/// Evaluate `@scope / +force / !keep / plain-remove` rule files.
fn rule_list_matches(path: &str, rule_file: &str) -> bool {
    let pl = path.to_lowercase();
    let mut scope: Vec<String> = vec![];
    let mut keep: Vec<String> = vec![];
    let mut remove: Vec<String> = vec![];
    let mut force: Vec<String> = vec![];
    for l in at::rule_lines(rule_file) {
        let t = l.trim();
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        let rest = &t[1..];
        let dest = match t.as_bytes()[0] {
            b'@' => &mut scope,
            b'+' => &mut force,
            b'!' => &mut keep,
            _ => &mut remove,
        };
        let s = if matches!(t.as_bytes()[0], b'@' | b'+' | b'!') {
            rest
        } else {
            t
        };
        let v = s.trim().to_lowercase();
        if !v.is_empty() {
            dest.push(v);
        }
    }
    if !scope.is_empty() && !scope.iter().any(|s| pl.contains(s)) {
        return false;
    }
    if force.iter().any(|s| pl.contains(s)) {
        return true;
    }
    if keep.iter().any(|s| pl.contains(s)) {
        return false;
    }
    remove.iter().any(|s| pl.contains(s))
}

fn mtx_rule_matches(path: &str) -> bool {
    rule_list_matches(path, "nullmtx.txt")
}

fn nulleffects(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !rule_list_matches(path, "nulleffects.txt") {
        return None;
    }
    let mut out = input.to_string();
    for block in ["SkinMesh", "FixedMesh", "ParticleEffects", "TrailsEffects"] {
        out = at::empty_block(&out, block).0;
    }
    (out != input).then_some(out)
}

fn null_item_models(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !rule_list_matches(path, "nullitemmodels.txt") {
        return None;
    }
    let out = at::empty_block(input, "SkinMesh").0;
    (out != input).then_some(out)
}

fn null_delirium_fog(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if !ext_is(path, ".ao") {
        return None;
    }
    let pl = path.to_lowercase();
    let scopes = [
        "metadata/effects/environment/league_affliction/",
        "metadata/miscellaneousobjects/affliction/",
        "metadata/effects/weather_attachments/league_delirium/",
    ];
    if !scopes.iter().any(|s| pl.contains(s)) {
        return None;
    }
    let mut out = input.to_string();
    for block in [
        "FixedMesh",
        "SkinMesh",
        "ParticleEffects",
        "SoundEvents",
        "Lights",
        "WindEvents",
        "AnimatedRender",
        "AttachedAnimatedObject",
        "Hull",
    ] {
        out = at::empty_block(&out, block).0;
    }
    let _ = ctx;
    (out != input).then_some(out)
}

fn silence_ao(ctx: &Ctx, path: &str, input: &str, rule_file: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !rule_list_matches(path, rule_file) {
        return None;
    }
    let out = at::empty_block(input, "SoundEvents").0;
    (out != input).then_some(out)
}

fn silent_monsters(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    silence_ao(ctx, path, input, "silentmonsters.txt")
}

fn silent_world(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    silence_ao(ctx, path, input, "silentworld.txt")
}

fn null_screen_weather(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path)
        || !starts(path, "metadata/effects/weather_attachments/")
        || !ext_is(path, ".ao")
    {
        return None;
    }
    let (out, _) = at::empty_block_unless(input, "FixedMesh", |body| {
        body.to_lowercase().contains("screenspaceweathereffect.fmt")
    });
    (out != input).then_some(out)
}

// ---------------------------------------------------------------------------
// shader patches
// ---------------------------------------------------------------------------

fn null_bloom_shaders(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let mut out = input.to_string();
    for func in ["BloomCutoff", "BloomGather"] {
        out = at::replace_function_body(&out, func, "\n\treturn 0.0f;\n").0;
    }
    (out != input).then_some(out)
}

fn null_shadow_shaders(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let body = "\n\tOutPixel res;\n\tres.shadowmap_data = float4(1.0f, 1.0f, 1.0f, 1.0f);\n\treturn res;\n";
    let (out, _) = at::replace_function_body(input, "ComputeScreenspaceShadows", body);
    (out != input).then_some(out)
}

/// The 32 shader files the original `nullshaders` patch touches (stem match).
fn null_shaders_handles(path: &str) -> bool {
    const STEMS: &[&str] = &[
        "archnemesiseffects", "atlasdissolveeffect", "atlaseffects", "atlasglowwaveeffect",
        "binkpixelshader", "binkpixelshaderalpha", "bloomcutoff", "bloomgather", "blur",
        "coastlinebuilder", "cubemapconverter", "cubemapdiffusefilter", "cubemapggxfilter",
        "cubemapmipbuilder", "debuggeometrycomplexity", "gaussianblur", "globalillumination",
        "globalilluminationcascade", "globalilluminationsh", "heistfogeffect", "hellscapeeffects",
        "mobileuieffects", "postprocessoutput", "postprocessuber", "screenspaceambientocclusion",
        "screenspacerays", "screenspaceshadows", "screenspacetracer", "specularocclusion",
        "synthesisdecayeffect", "synthesisdistortioneffect", "terrainburn",
    ];
    let Some(name) = path.rsplit('/').next() else { return false };
    let lower = name.to_lowercase();
    let stem = lower.strip_suffix(".hlsl").unwrap_or(&lower);
    STEMS.contains(&stem) && lower.ends_with(".hlsl")
}

fn null_shaders(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !null_shaders_handles(path) {
        return None;
    }
    let (out, _) = at::zero_shader_function_bodies(input);
    (out != input).then_some(out)
}

fn null_ffx(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let (out, _) = at::empty_ffx_shader_bodies(input);
    (out != input).then_some(out)
}

fn null_screen_fog_shaders(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !eq_ci(path, "shaders/renderer/nodes/utilitynodes.ffx") {
        return None;
    }
    let nl = if input.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = input.to_string();
    for g in [
        "ScreenspaceFogRaymarchGroup",
        "ScreenspaceFogFlatRaymarchGroup",
        "ScreenspaceFogFlatRelativeRaymarchGroup",
    ] {
        let pat = format!(r"(?sm)^GROUP {}\b.*?(?=^\S|\z)", regex::escape(g));
        let re = Regex::new(&pat).unwrap();
        let empty = format!(
            "GROUP {g}{nl}\tprologue: {{{{{nl}\t}}}}{nl}\tinner prologue: {{{{{nl}\t}}}}{nl}\tinner epilogue: {{{{{nl}\t}}}}{nl}\tepilogue: {{{{{nl}\t}}}}{nl}{nl}"
        );
        out = re.replace(&out, empty.as_str()).into_owned();
    }
    (out != input).then_some(out)
}

fn null_water_ffx(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !eq_ci(path, "shaders/renderer/water.ffx") {
        return None;
    }
    let mut changed = false;
    let re = Regex::new(r"(#define\s+OCEAN_BASE_COLOUR\s+float4\s*\()[^)]*(\))").unwrap();
    let mut out = re
        .replace_all(input, |c: &regex::Captures| {
            let s = format!("{} 0.00f, 0.00f, 0.00f, 0.0f {}", &c[1], &c[2]);
            if s != c[0] {
                changed = true;
            }
            s
        })
        .into_owned();
    if let Some(m) = Regex::new(r"InitWaterProps\s*\(").unwrap().find(&out) {
        if let Some(open_rel) = out[m.start()..].find('{') {
            let open = m.start() + open_rel;
            if let Some(close) = at::hlsl_match_brace(&out, open) {
                let body = out[open + 1..close].to_string();
                let re2 = Regex::new(r"(water_props\.(\w+)\s*=\s*)([^;]+)(;)").unwrap();
                let new_body = re2
                    .replace_all(&body, |c: &regex::Captures| {
                        let n = c[2].to_lowercase();
                        let target = if n.contains("colour") || n.contains("color") {
                            "(float4)0"
                        } else {
                            "0.0f"
                        };
                        if c[3].trim() == target {
                            c[0].to_string()
                        } else {
                            format!("{}{target}{}", &c[1], &c[4])
                        }
                    })
                    .into_owned();
                if new_body != body {
                    out = format!("{}{}{}", &out[..open + 1], new_body, &out[close..]);
                    changed = true;
                }
            }
        }
    }
    changed.then_some(out)
}

// ---------------------------------------------------------------------------
// other text formats
// ---------------------------------------------------------------------------

fn null_materials(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !input.contains("graphinstances") {
        return None;
    }
    Some("\u{feff}{\"version\":4,\"defaultgraph\":{\"version\":3}}".into())
}

fn null_effect_packages(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let stripped = input.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
    if stripped.is_empty() {
        return None;
    }
    Some("\u{feff}\r\n".into())
}

fn null_particles(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let pl = path.to_lowercase();
    if ctx.keep.iter().any(|k| pl.contains(k)) {
        return None;
    }
    if input.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace()) == "0" {
        return None;
    }
    Some("\u{feff}0".into())
}

fn null_wake_pets(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let pl = path.to_lowercase();
    let listed = at::rule_lines("nullwakepetsx.txt").into_iter().any(|l| {
        let t = l.trim();
        !t.is_empty() && !t.starts_with('#') && t.to_lowercase() == pl
    });
    if !listed {
        return None;
    }
    if input.trim_matches(|c: char| c == '\u{feff}' || c.is_whitespace()) == "0" {
        return None;
    }
    Some("\u{feff}0".into())
}

fn single_particle_flow(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let count_type = input.matches("\"count_type\"").count();
    let flat_emitter = Regex::new(r"\bemitter_duration\b").unwrap().find_iter(input).count();
    let n = if count_type > 0 { count_type } else { flat_emitter };
    if n < 2 && input.len() < 4000 {
        return None;
    }
    let mut out = input.to_string();
    let flat: &[(&str, &str, &str)] = &[
        ("mesh_filename", r#"(?m)^([ \t]*mesh_filename)[ \t]+"[^"]*""#, r#"$1 """#),
        ("anim_play_once", r#"(?m)^([ \t]*anim_play_once)\b[^\r\n]*"#, "$1 1"),
        ("is_infinite", r#"(?m)^([ \t]*is_infinite)\b[^\r\n]*"#, "$1 0"),
        ("particle_duration_variance", r#"(?m)^([ \t]*particle_duration_variance)\b[^\r\n]*"#, "$1 0"),
        ("particle_duration", r#"(?m)^([ \t]*particle_duration)\b[^\r\n]*"#, "$1 0"),
        ("max_emitter_duration", r#"(?m)^([ \t]*max_emitter_duration)\b[^\r\n]*"#, "$1 0"),
        ("emitter_duration", r#"(?m)^([ \t]*emitter_duration)\b[^\r\n]*"#, "$1 0"),
    ];
    for (_, pat, repl) in flat {
        out = Regex::new(pat).unwrap().replace_all(&out, *repl).into_owned();
    }
    let json_flat: &[(&str, &str, &str)] = &[
        ("emit_once", r#"("emit_once"\s*:\s*)false"#, "${1}true"),
        ("is_continuous", r#"("is_continuous"\s*:\s*)true"#, "${1}false"),
        ("emitter_duration", r#"("emitter_duration_(?:min|max)"\s*:\s*)[0-9.eE+\-]+"#, "${1}0"),
    ];
    for (_, pat, repl) in json_flat {
        out = Regex::new(pat).unwrap().replace_all(&out, *repl).into_owned();
    }
    (out != input).then_some(out)
}

fn null_render(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let files = [
        "metadata/characters/character.ot",
        "metadata/effects/playereffects/dexfoureffect.ot",
        "metadata/effects/playereffects/dexintfoureffect.ot",
        "metadata/effects/playereffects/intfoureffect.ot",
        "metadata/effects/playereffects/strdexfoureffect.ot",
        "metadata/effects/playereffects/strfoureffect.ot",
        "metadata/effects/playereffects/strintfoureffect.ot",
        "metadata/monsters/monster.ot",
    ];
    if !in_list(path, &files) {
        return None;
    }
    let nl = if input.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = input.to_string();
    let mut changed = false;
    let re = Regex::new(
        r"(?m)^([ \t]*)scale_interp_speed[ \t]*=[ \t]*5\.0[ \t]*(?=\r?\n)(?!\r?\n[ \t]*disable_rendering = true)",
    )
    .unwrap();
    let replaced = re
        .replace_all(&out, |c: &regex::Captures| {
            format!("{}{nl}{}disable_rendering = true", &c[0], &c[1])
        })
        .into_owned();
    if replaced != out {
        out = replaced;
        changed = true;
    }
    if eq_ci(path, "metadata/monsters/monster.ot") && !out.contains("on_spawned_dead") {
        if let Some(m) = Regex::new(r"\bLife\s*\{\s*\}").unwrap().find(&out) {
            let life = format!(
                "Life{nl}{{{nl}\ton_spawned_dead = {{Delay( 2, {{ DisableRendering(); }});}}{nl}\ton_death = {{Delay( 2, {{ DisableRendering(); }});}}{nl}\ton_revive = {{Delay( 1, {{ EnableRendering(); }});}}{nl}}}"
            );
            out = format!("{}{}{}", &out[..m.start()], life, &out[m.end()..]);
            changed = true;
        }
    }
    changed.then_some(out)
}

fn remove_corpses(ctx: &Ctx, path: &str, input: &str) -> Option<String> {
    if ctx.filter.skip_edit(path) || !eq_ci(path, "metadata/monsters/monster.ot") {
        return None;
    }
    let nl = if input.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out = input.to_string();
    let mut changed = false;
    let re = Regex::new(r"(?m)^[ \t]*Life[ \t]*\{[ \t]*\}[ \t]*\r?\n").unwrap();
    if let Some(m) = re.find(&out) {
        let text = format!(
            "Life{nl}{{{nl}\ton_death = {{Delay( 0.1, {{DisableRendering();}});}}{nl}\ton_spawned_alive = {{EnableRendering();}}{nl}\ton_revive = {{EnableRendering();}}{nl}\ton_spawned_dead = {{EnableRendering();}}{nl}}}{nl}"
        );
        out = format!("{}{}{}", &out[..m.start()], text, &out[m.end()..]);
        changed = true;
    }
    if out.contains("\tslow_animations_go_to_idle = false") {
        let repl = format!(
            "\tslow_animations_go_to_idle = true{nl}\ton_start_Revive = {{RemoveEffects(); EnableRendering();}}"
        );
        out = out.replace("\tslow_animations_go_to_idle = false", &repl);
        changed = true;
    }
    changed.then_some(out)
}

// ---------------------------------------------------------------------------
// raw UTF-16 block deletes
// ---------------------------------------------------------------------------

fn u16_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 2 || bytes.len() % 2 != 0 || bytes[0] != 0xFF || bytes[1] != 0xFE {
        return None;
    }
    Some(crate::ops::decode_utf16(&bytes[2..]))
}

fn u16_bytes(text: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    out.extend(text.encode_utf16().flat_map(|u| u.to_le_bytes()));
    out
}

fn mute_warcries_raw(ctx: &Ctx, path: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let pl = path.to_lowercase();
    let rest = pl.strip_prefix("metadata/effects/spells/")?;
    let in_warcry = rest.starts_with("warcries/")
        || rest.strip_prefix("warcry_").map(|r| r.contains('/')).unwrap_or(false);
    if !in_warcry || !pl.ends_with(".ao") || ctx.filter.skip_edit(path) {
        return None;
    }
    let text = u16_text(bytes)?;
    let (out, changed) = at::remove_block(&text, "SoundEvents");
    if !changed {
        return None;
    }
    Some(u16_bytes(&out))
}

fn is_shout(sound: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)^Audio/Sound Effects/(Combat/Vocal/[^/]+/Efforts/Warcry|Skills/[^/]+/Misc/Warcries/Warcry_Vocal|Combat/Foley/Armour_Swish/SwishArmourTrunk)$").unwrap()
    });
    re.is_match(sound)
}

/// Port of EventText.RemoveSoundsWhereUtf16: delete matching SoundEvent lines.
fn remove_sound_events(text: &str, is_target: impl Fn(&str) -> bool) -> Option<String> {
    let re = Regex::new(r#""filename"\s*:\s*"([^"\\]*)""#).unwrap();
    let sound_type = Regex::new(r#""type"\s*:\s*"SoundEventType""#).unwrap();
    let event_id = Regex::new(r#""id"\s*:\s*(\d+)"#).unwrap();
    let b = text.as_bytes();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for c in re.captures_iter(text) {
        let name = &c[1];
        if !is_target(name) {
            continue;
        }
        let idx = c.get(0).unwrap().start();
        let open = text[..idx].rfind('{')?;
        let close = idx + text[idx..].find('}')?;
        let event = &text[open..=close];
        if !sound_type.is_match(event) {
            return None;
        }
        let line_start = text[..open].rfind('\n').map(|p| p + 1).unwrap_or(0);
        if !text[line_start..open].trim().is_empty() {
            return None;
        }
        if close + 1 >= b.len() || b[close + 1] != b',' {
            return None;
        }
        let line_end = at::line_end_after(text, close + 2)?;
        if let Some(m) = event_id.captures(event) {
            let pat = format!(r#""id"\s*:\s*{}(?!\d)"#, regex::escape(&m[1]));
            if Regex::new(&pat).map(|r| r.find_iter(text).count() > 1).unwrap_or(true) {
                return None;
            }
        }
        ranges.push((line_start, line_end));
    }
    if ranges.is_empty() {
        return None;
    }
    ranges.sort();
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for (s, e) in &ranges {
        if *s < last {
            return None;
        }
        out.push_str(&text[last..*s]);
        last = *e;
    }
    out.push_str(&text[last..]);
    // simple brace balance sanity (skip full JSON validation if it was valid JSON)
    let before = json_ok(text);
    if before && !json_ok(&out) {
        return None;
    }
    Some(out)
}

fn json_ok(s: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(s).is_ok()
}

fn mute_warcry_shouts_raw(ctx: &Ctx, path: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let pl = path.to_lowercase();
    if !pl.starts_with("metadata/characters/timelines/war_cry/") || !pl.ends_with(".atl") {
        return None;
    }
    if ctx.filter.skip_edit(path) {
        return None;
    }
    let text = u16_text(bytes)?;
    let out = remove_sound_events(&text, is_shout)?;
    Some(u16_bytes(&out))
}

// ---------------------------------------------------------------------------
// registry
// ---------------------------------------------------------------------------

macro_rules! pd {
    ($id:expr, $name:expr, $desc:expr, $utf8:expr, $handles:expr, $t:expr) => {
        PatchDef {
            id: $id,
            name: $name,
            description: $desc,
            utf8: $utf8,
            handles: $handles,
            transform: $t,
            raw: None,
        }
    };
    ($id:expr, $name:expr, $desc:expr, $utf8:expr, $handles:expr, $t:expr, raw $r:expr) => {
        PatchDef {
            id: $id,
            name: $name,
            description: $desc,
            utf8: $utf8,
            handles: $handles,
            transform: $t,
            raw: Some($r),
        }
    };
}

fn h_env(p: &str) -> bool { p.to_lowercase().ends_with(".env") }
fn h_ao(p: &str) -> bool { p.to_lowercase().ends_with(".ao") }
fn h_hlsl(p: &str) -> bool { p.to_lowercase().ends_with(".hlsl") }
fn h_ffx(p: &str) -> bool { p.to_lowercase().ends_with(".ffx") }
fn h_pet(p: &str) -> bool { p.to_lowercase().ends_with(".pet") }
fn h_trl(p: &str) -> bool { p.to_lowercase().ends_with(".trl") }
fn h_ot(p: &str) -> bool { p.to_lowercase().ends_with(".ot") }
fn h_atl(p: &str) -> bool { p.to_lowercase().ends_with(".atl") }
fn h_epk(p: &str) -> bool { p.to_lowercase().ends_with(".epk") }
fn h_mat(p: &str) -> bool { p.to_lowercase().ends_with(".mat") }
fn h_fxgraph(p: &str) -> bool { p.to_lowercase().ends_with(".fxgraph") }
fn h_bloom(p: &str) -> bool { eq_ci(p, "shaders/bloomcutoff.hlsl") || eq_ci(p, "shaders/bloomgather.hlsl") }
fn h_screenspaceshadows(p: &str) -> bool { eq_ci(p, "shaders/screenspaceshadows.hlsl") }
fn h_waterffx(p: &str) -> bool { eq_ci(p, "shaders/renderer/water.ffx") }
fn h_nullffx(p: &str) -> bool {
    in_list(p, &[
        "shaders/renderer/nodes/debug.ffx", "shaders/renderer/nodes/dynamicnodes.ffx",
        "shaders/renderer/nodes/effects.ffx", "shaders/renderer/nodes/gpuparticles.ffx",
        "shaders/renderer/nodes/gputrails.ffx", "shaders/renderer/nodes/inputoutput.ffx",
        "shaders/renderer/nodes/internalonly.ffx", "shaders/renderer/nodes/legacy.ffx",
        "shaders/renderer/nodes/utilitynodes.ffx", "shaders/renderer/nodes/volumetricfx.ffx",
        "shaders/renderer/nodes/windeffects.ffx", "shaders/renderer/texturing.ffx",
        "shaders/renderer/water.ffx",
    ])
}

pub fn all_extra() -> Vec<PatchDef> {
    let env_h = h_env as fn(&str) -> bool;
    let ao_h = h_ao as fn(&str) -> bool;
    let hlsl_h = h_hlsl as fn(&str) -> bool;
    let ffx_h = h_ffx as fn(&str) -> bool;
    let pet_h = h_pet as fn(&str) -> bool;
    let trl_h = h_trl as fn(&str) -> bool;
    let ot_h = h_ot as fn(&str) -> bool;
    let atl_h = h_atl as fn(&str) -> bool;
    let still = |_ctx: &Ctx, _p: &str, _t: &str| None::<String>;
    vec![
        pd!("nullfog", "Null Fog", "Removes all fog from the environment.", true, env_h, null_fog),
        pd!("nullshadows", "Null Shadows", "Removes all shadows from the environment.", true, env_h, null_shadows),
        pd!("nullenvironment", "Null Environment", "Removes environment lighting, water and post-processing.", true, env_h, null_environment),
        pd!("nullenvironmentfx", "Null Environment FX", "Removes ambient environment effects.", false, ao_h, null_environment_fx),
        pd!("nulldarkness", "Null Darkness", "Brightens overly dark areas.", true, env_h, null_darkness),
        pd!("nullenvironmentsounds", "Null Environment Sounds", "Mutes environmental audio.", true, env_h, null_environment_sounds),
        pd!("nullbloomshaders", "Null Bloom Shaders", "Disables the bloom glow effect.", true, h_bloom, null_bloom_shaders),
        pd!("nullshadowshaders", "Null Shadow Shaders", "Removes fine contact shadows.", true, h_screenspaceshadows, null_shadow_shaders),
        pd!("nullaoparticles", "Null Particle & Trail Effects", "Removes particle/trail effects objects play.", false, ao_h, null_aoparticles),
        pd!("nulleffectpackages", "Null Effect Packages", "Removes bundled visual effects.", true, h_epk, null_effect_packages),
        pd!("nullparticles", "Null Particles", "Removes particle effects at their source.", true, pet_h, null_particles),
        pd!("nullwakeparticles", "Null Wake Particles", "Removes wake and trail effects.", true, trl_h, null_particles),
        pd!("nullwakepets", "Null Wake Pets", "Removes curated wake/trail effects.", true, pet_h, null_wake_pets),
        pd!("nullwaterffx", "Null Water Effects", "Flattens water and ocean rendering.", true, h_waterffx, null_water_ffx),
        pd!("nullitemmodels", "Null Item Models", "Removes ground item models.", false, ao_h, null_item_models),
        pd!("nullmtx", "Null MTX Effects", "Removes microtransaction cosmetic effects.", false, ao_h, null_mtx),
        pd!("nulleffects", "Null Effects", "Removes curated visual effects.", false, ao_h, nulleffects),
        pd!("silentmonsters", "Silence Monsters", "Mutes most monster sounds.", false, ao_h, silent_monsters),
        pd!("silentworld", "Silence World", "Mutes most world sounds.", false, ao_h, silent_world),
        pd!("singleparticleflow", "Single Particle Flow", "Reduces particle emitters to a minimal burst.", true, pet_h, single_particle_flow),
        pd!("nullmaterials", "Null Materials", "Blanks surface materials.", true, h_mat, null_materials),
        pd!("nullffx", "Null Renderer Shaders", "Blanks the core renderer shaders.", true, h_nullffx, null_ffx),
        pd!("nullrender", "Null Render", "Disables rendering for core game objects.", false, ot_h, null_render),
        pd!("nullshaders", "Null Shaders", "Blanks the core game shaders.", true, hlsl_h, null_shaders),
        pd!("nullatlasfog", "Null Atlas Fog", "Removes the fog-of-war overlay on the Atlas.", true, h_fxgraph, still),
        pd!("nulldeliriumfog", "Null Delirium Fog", "Removes delirium fog and included effects.", false, ao_h, null_delirium_fog),
        pd!("removecorpses", "Remove Monster Corpses", "Hides a monster's body shortly after death.", false, ot_h, remove_corpses),
        pd!("removeshatter", "Remove Shattering Ice Effect", "Removes the shattering-ice death effect.", false, ao_h, still),
        pd!("nullscreenweather", "Null Screen Weather", "Removes full-screen weather overlays.", false, ao_h, null_screen_weather),
        pd!("nullscreenfogshaders", "Null Screen Fog Shaders", "A wider fog removal.", true, ffx_h, null_screen_fog_shaders),
        pd!("mutewarcries", "Mute Warcries", "Mutes the sound effects of all warcry skills.", false, ao_h, still, raw mute_warcries_raw),
        pd!("mutewarcryshouts", "Mute Warcry Shouts", "Mutes your own warcry shouts.", false, atl_h, still, raw mute_warcry_shouts_raw),
    ]
}

pub fn extra_ids() -> Vec<&'static str> {
    all_extra().iter().map(|p| p.id).collect()
}



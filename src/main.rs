// GUI build: no console window. (CLI is still available via `--cli`.)
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! PoE2 Mod Manager â€” fast native (Rust + Win32) manager for PoE2 bundle mods.
//!
//! Usage:
//!   poe2-mod-manager            launch the GUI
//!   poe2-mod-manager --cli ...  command line (status/apply/revert/version/auto)

use poe2_mod_manager::{bundle, game, hash, index, net, ops, patches};
mod ui;

use std::collections::HashMap;
use std::path::PathBuf;

/// Verify patch transforms against the pristine files found in the official
/// CDN index (which differs from the local one only by not having our edits).
fn print_summary(sum: &ops::ApplySummary) -> i32 {
    for d in &sum.detail {
        println!("{d}");
    }
    for u in &sum.unchanged_mods {
        println!("already applied: {u}");
    }
    for f in &sum.failed_mods {
        println!("FAILED: {f}");
    }
    println!("{} file(s) changed", sum.changed_files);
    if sum.failed_mods.is_empty() { 0 } else { 1 }
}

fn selftest(cdn_index: Option<PathBuf>, live_dir: Option<PathBuf>) -> i32 {
    println!("selftest");
    let cdn = match cdn_index {
        Some(p) => p,
        None => {
            eprintln!("--cdn-index <path> required");
            return 2;
        }
    };
    let cdn_bytes = match std::fs::read(&cdn) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("cannot read {}: {e}", cdn.display());
            return 2;
        }
    };
    let b = match bundle::read_bundle(&cdn_bytes) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("decode cdn index: {e:#}");
            return 2;
        }
    };
    let index = match index::Index::parse(&b.data) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("parse cdn index: {e:#}");
            return 2;
        }
    };
    // The CDN index points files at CDN bundle names that don't exist locally;
    // for our few targets we can fetch their bytes over HTTP or read from local
    // pristine copies. Simplest: the official index and the local one share the
    // *original* bundle placement for non-edited files, so read the original
    // files directly from the local install using the official FileRec.
    let Some(live) = live_dir else {
        eprintln!("no game dir");
        return 2;
    };
    let dir = game::bundles_dir(&live);
    // Map official bundle names to local (for edited files the official index
    // points at original bundles which still exist locally).
    let mut bundles: HashMap<u32, bundle::DiskBundle> = HashMap::new();
    let read = |bundles: &mut HashMap<u32, bundle::DiskBundle>, rec: &index::FileRec| -> anyhow::Result<Vec<u8>> {
        if !bundles.contains_key(&rec.bundle) {
            let name = &index.bundles[rec.bundle as usize].name;
            let p = dir.join(format!("{name}.bundle.bin"));
            bundles.insert(rec.bundle, bundle::DiskBundle::open(&p)?);
        }
        let db = bundles.get_mut(&rec.bundle).unwrap();
        let cs = db.header.chunk_size as usize;
        let start = rec.offset as usize;
        let end = start + rec.size as usize;
        let first = start / cs;
        let last = (end - 1) / cs;
        let mut out = Vec::new();
        for ci in first..=last {
            let ch = db.read_chunk(ci)?;
            let base = ci * cs;
            out.extend_from_slice(&ch[start.saturating_sub(base)..(end - base).min(ch.len())]);
        }
        Ok(out)
    };
    let mut ok = true;
    // ---- character.ot ----
    match index.get(patches::CHARACTER_OT) {
        None => {
            println!("character.ot: NOT FOUND in cdn index");
            ok = false;
        }
        Some(rec) => match read(&mut bundles, &rec) {
            Err(e) => {
                println!("character.ot: read error {e:#}");
                ok = false;
            }
            Ok(bytes) => {
                let text = String::from_utf16_lossy(
                    &bytes
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect::<Vec<u16>>(),
                );
                let pristine_len = text.len();
                let patched = patches::patch_character_ot(&text, 1.9);
                let applied = patched.is_some();
                let zoom_only_change = match &patched {
                    Some(p) => patches::patch_character_ot(p, 1.9).is_none(),
                    None => false,
                };
                let has_sentinel = text.contains(patches::SENTINEL_PREFIX_CHECK);
                println!(
                    "character.ot: pristine_len={pristine_len} patch_changes={applied} idempotent={zoom_only_change} already_patched={has_sentinel}"
                );
                if has_sentinel {
                    println!("  (cdn index already has the zoom sentinel?!)");
                }
                if !applied || !zoom_only_change {
                    ok = false;
                }
            }
        },
    }
    // ---- monster.ot ----
    match index.get(patches::MONSTER_OT) {
        None => {
            println!("monster.ot: NOT FOUND");
            ok = false;
        }
        Some(rec) => match read(&mut bundles, &rec) {
            Err(e) => {
                println!("monster.ot: read error {e:#}");
                ok = false;
            }
            Ok(bytes) => {
                let text = String::from_utf16_lossy(
                    &bytes
                        .chunks_exact(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect::<Vec<u16>>(),
                );
                let patched = patches::patch_monster_ot(&text);
                println!(
                    "monster.ot: patch_changes={} already_patched={}",
                    patched.is_some(),
                    patched.as_deref().map(|p| patches::patch_monster_ot(p).is_none()).unwrap_or(false)
                );
                if patched.is_none() || patched.as_deref().map(|p| patches::patch_monster_ot(p).is_some()).unwrap_or(true) {
                    ok = false;
                }
            }
        },
    }
    // ---- minimap shaders ----
    for m in patches::shader_manifests() {
        let paths = match m.api {
            "dx12" => vec![
                ("cachedhlslshaders/dx12/be003a8a07397f70f09f33eb2583da22", 0usize),
                ("cachedhlslshaders/dx12/74820b4303857ebab1ed0f0d413215fb", 1),
            ],
            _ => vec![
                ("cachedhlslshaders/vulkan/a10418eecad89d6de2a6a33e040d0e2e", 0),
                ("cachedhlslshaders/vulkan/243320e3b626af09268e7db577d2ce37", 1),
            ],
        };
        for (path, i) in paths {
            let Some(rec) = index.get(path) else {
                println!("{path}: NOT FOUND");
                ok = false;
                continue;
            };
            match read(&mut bundles, &rec) {
                Err(e) => {
                    println!("{path}: read error {e:#}");
                    ok = false;
                }
                Ok(bytes) => {
                    let h = hash::sha256_hex(&bytes);
                    let matches_orig = h == m.entries[i].0;
                    println!("{path}: sha matches original manifest: {matches_orig}");
                    if !matches_orig {
                        ok = false;
                    }
                }
            }
        }
    }
    // ---- verify byte-identical output against the old tool's live patched files ----
    let live_idx_file = dir.join("_.index.bin");
    if let Ok(live_idx_bytes) = std::fs::read(&live_idx_file) {
        if let Ok(lb) = bundle::read_bundle(&live_idx_bytes) {
            if let Ok(lindex) = index::Index::parse(&lb.data) {
                let mut lcache: HashMap<u32, bundle::DiskBundle> = HashMap::new();
                let lread = |cache: &mut HashMap<u32, bundle::DiskBundle>,
                             rec: &index::FileRec|
                 -> anyhow::Result<Vec<u8>> {
                    if !cache.contains_key(&rec.bundle) {
                        let name = &lindex.bundles[rec.bundle as usize].name;
                        let p = dir.join(format!("{name}.bundle.bin"));
                        cache.insert(rec.bundle, bundle::DiskBundle::open(&p)?);
                    }
                    let db = cache.get_mut(&rec.bundle).unwrap();
                    let cs = db.header.chunk_size as usize;
                    let start = rec.offset as usize;
                    let end = start + rec.size as usize;
                    let first = start / cs;
                    let last = (end - 1) / cs;
                    let mut out = Vec::new();
                    for ci in first..=last {
                        let ch = db.read_chunk(ci)?;
                        let base = ci * cs;
                        out.extend_from_slice(
                            &ch[start.saturating_sub(base)..(end - base).min(ch.len())],
                        );
                    }
                    Ok(out)
                };
                let utf16 = |b: &[u8]| -> String {
                    String::from_utf16_lossy(
                        &b.chunks_exact(2)
                            .map(|c| u16::from_le_bytes([c[0], c[1]]))
                            .collect::<Vec<u16>>(),
                    )
                };
                let enc = |s: &str| -> Vec<u8> {
                    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
                };
                // character.ot
                if let (Some(prec), Some(lrec)) = (
                    index.get(patches::CHARACTER_OT),
                    lindex.get(patches::CHARACTER_OT),
                ) {
                    let pristine = read(&mut bundles, &prec).unwrap_or_default();
                    let live = lread(&mut lcache, &lrec).unwrap_or_default();
                    if let Some(p) = patches::patch_character_ot(&utf16(&pristine), 1.9) {
                        let my_bytes = enc(&p);
                        let same = my_bytes == live;
                        println!("character.ot: our patch == old tool's live file: {same}");
                        if !same {
                            println!("  ours {} bytes, live {} bytes", my_bytes.len(), live.len());
                            ok = false;
                        }
                    }
                }
                // monster.ot
                if let (Some(prec), Some(lrec)) = (
                    index.get(patches::MONSTER_OT),
                    lindex.get(patches::MONSTER_OT),
                ) {
                    let pristine = read(&mut bundles, &prec).unwrap_or_default();
                    let live = lread(&mut lcache, &lrec).unwrap_or_default();
                    if let Some(p) = patches::patch_monster_ot(&utf16(&pristine)) {
                        let my_bytes = enc(&p);
                        let same = my_bytes == live;
                        println!("monster.ot: our patch == old tool's live file: {same}");
                        if !same {
                            println!("  ours {} bytes, live {} bytes", my_bytes.len(), live.len());
                            ok = false;
                        }
                    }
                }
            }
        }
    }
    // Verify embedded replacement blobs hash correctly
    if let Err(e) = patches::validate_embedded_blobs() {
        println!("embedded blobs: FAIL {e:#}");
        ok = false;
    } else {
        println!("embedded shader blobs: OK");
    }
    if ok {
        println!("SELFTEST OK");
        0
    } else {
        println!("SELFTEST FAILED");
        1
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--cli" || a == "--help" || a == "-h") {
        #[cfg(windows)]
        unsafe {
            // GUI subsystem: no console of our own. Attach to the parent
            // terminal (cmd / PowerShell) so `--cli` output is visible.
            windows_sys::Win32::System::Console::AttachConsole(
                windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
            );
        }
        std::process::exit(cli(&args));
    }
    #[cfg(windows)]
    {
        let code = ui::run();
        std::process::exit(code);
    }
}

fn cli(args: &[String]) -> i32 {
    let mut rest: Vec<String> = Vec::new();
    let mut first = false;
    for a in args.iter().skip(1) {
        if !first && a == "--cli" {
            first = true;
            continue;
        }
        first = true;
        rest.push(a.clone());
    }
    let cmd = rest.get(0).map(|s| s.as_str()).unwrap_or("help");
    let args = &rest; // shadow: args[0] is now the command
    if cmd == "--help" || cmd == "-h" || cmd == "--cli" && args.len() == 2 {
        println!("poe2-mod-manager â€” PoE2 bundle mod manager\n");
        println!("GUI:");
        println!("  poe2-mod-manager                       open the window");
        println!("CLI:");
        println!("  --cli status [--game DIR]              show applied state of all mods");
        println!("  --cli apply [--game DIR] [--mods a,b] [--zoom 1.9]");
        println!("                                         (no flags: re-apply the last applied profile)");
        println!("  --cli reapply [--game DIR]             re-apply everything after a game patch");
        println!("  --cli revert [--game DIR]              undo our edits");
        println!("  --cli version                          query PoE2 patch server for current version");
        return 0;
    }

    let flag = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };

    let game_dir: Option<PathBuf> = flag("--game").map(PathBuf::from).or_else(|| {
        let s = game::Settings::load();
        s.game_dir.map(PathBuf::from).filter(|p| p.exists())
    });
    let resolve_dir = || -> Option<PathBuf> {
        match &game_dir {
            Some(p) if game::validate_game_dir(p).is_ok() => Some(p.clone()),
            _ => game::auto_detect(),
        }
    };

    match cmd {
        "status" => {
            let Some(dir) = resolve_dir() else {
                eprintln!("Path of Exile 2 not found. Pass --game <dir>.");
                return 2;
            };
            match ops::inspect(&dir) {
                Ok(st) => {
                    println!("Game: {}", dir.display());
                    println!("Running: {}", st.game_running);
                    for id in patches::ALL {
                        let s = match st.state_of(id) {
                            ops::ModState::Applied => "APPLIED".to_string(),
                            ops::ModState::NotApplied => "not applied".to_string(),
                            ops::ModState::Unsupported(m) => format!("unavailable ({m})"),
                        };
                        println!("  {:<14} {}", id, s);
                    }
                    if let Some(z) = st.current_zoom {
                        println!("  current zoom: {z}x");
                    }
                    0
                }
                Err(e) => {
                    eprintln!("error: {e:#}");
                    1
                }
            }
        }
        "apply" => {
            let Some(dir) = resolve_dir() else {
                eprintln!("Path of Exile 2 not found. Pass --game <dir>.");
                return 2;
            };
            let explicit_mods = flag("--mods");
            let explicit_zoom = flag("--zoom").and_then(|s| s.parse::<f32>().ok());
            let profile = ops::replay_profile(&dir);
            let mods: Vec<String> = match &explicit_mods {
                Some(s) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                None => profile.mods.clone(),
            };
            let zoom: f32 = explicit_zoom.unwrap_or(profile.zoom);
            match ops::apply(&dir, &mods, zoom, &|m, _| println!("  {m}")) {
                Ok(sum) => print_summary(&sum),
                Err(e) => {
                    eprintln!("error: {e:#}");
                    1
                }
            }
        }
        "reapply" => {
            let Some(dir) = resolve_dir() else {
                eprintln!("Path of Exile 2 not found. Pass --game <dir>.");
                return 2;
            };
            match ops::reapply(&dir, &|m, _| println!("  {m}")) {
                Ok((sum, profile)) => {
                    println!(
                        "Re-applying {} mod(s) at zoom {}x (from {})",
                        profile.mods.len(),
                        profile.zoom,
                        profile.source
                    );
                    println!("  mods: {}", profile.mods.join(", "));
                    print_summary(&sum)
                }
                Err(e) => {
                    eprintln!("error: {e:#}");
                    1
                }
            }
        }
        "revert" => {
            let Some(dir) = resolve_dir() else {
                eprintln!("Path of Exile 2 not found. Pass --game <dir>.");
                return 2;
            };
            match ops::revert(&dir) {
                Ok(n) => {
                    println!("reverted ({n} file(s) restored)");
                    0
                }
                Err(e) => {
                    eprintln!("error: {e:#}");
                    1
                }
            }
        }
        "version" => match net::query_web_root() {
            Ok(root) => {
                println!("current PoE2 version: {}", net::version_of(&root));
                println!("web root: {root}");
                0
            }
            Err(e) => {
                eprintln!("error: {e:#}");
                1
            }
        },
        "selftest" => selftest(flag("--cdn-index").map(PathBuf::from), resolve_dir()),
        _ => {
            eprintln!("unknown command '{cmd}' (try --help)");
            2
        }
    }
}


//! Command line entry point, shared by both executables (the classic Win32
//! window and the GPUI window). Run `poe-mod-manager --cli ...`.

use crate::ops::{self, ApplySummary};
use crate::{bundle, game, hash, index, net, patches, performance};
use std::collections::HashMap;
use std::path::PathBuf;

/// Attach to the parent console so `--cli` output is visible from a GUI
/// subsystem binary. A GUI process starts without standard handles, so after
/// AttachConsole the console device is opened and installed as stdout/stderr
/// (unless the caller already gave us a redirected handle, as in a pipeline).
#[cfg(windows)]
pub fn attach_parent_console() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
        STD_OUTPUT_HANDLE,
    };
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
        let conout = wide("CONOUT$");
        // stdout: only if it is not already usable (redirected pipe/file)
        let cur = GetStdHandle(STD_OUTPUT_HANDLE);
        if cur.is_null() || cur == INVALID_HANDLE_VALUE {
            let h = CreateFileW(
                conout.as_ptr(),
                FILE_GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            );
            if h != INVALID_HANDLE_VALUE && !h.is_null() {
                SetStdHandle(STD_OUTPUT_HANDLE, h);
                SetStdHandle(STD_ERROR_HANDLE, h);
            }
        }
    }
}

/// True when the process was started with a command-line request instead of
/// wanting the window.
pub fn wants_cli(args: &[String]) -> bool {
    args.iter().any(|a| a == "--cli" || a == "--help" || a == "-h")
}

fn print_summary(sum: &ApplySummary) -> i32 {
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

/// Verify patch transforms against the pristine files found in the official
/// CDN index (which differs from the local one only by not having our edits).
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
    let Some(live) = live_dir else {
        eprintln!("no game dir");
        return 2;
    };
    let dir = game::bundles_dir(&live);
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
                if !applied || !zoom_only_change {
                    ok = false;
                }
            }
        },
    }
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

pub fn run(args: &[String]) -> i32 {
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
    let args = &rest;
    if cmd == "--help" || cmd == "-h" || cmd == "help" {
        println!("Path of Exile Mod Manager (Path of Exile and Path of Exile 2)\n");
        println!("Window:");
        println!("  poe-mod-manager                       open the window");
        println!("Command line:");
        println!("  --cli status [--game DIR]              show what is applied");
        println!("  --cli apply [--game DIR] [--mods a,b] [--zoom 1.9]");
        println!("                                         no flags: re-apply the last applied mods");
        println!("  --cli reapply [--game DIR]             re-apply all mods after a game patch");
        println!("  --cli revert [--game DIR]              undo the edits");
        println!("  --cli performance <preview|apply|restore> [--game DIR | --config FILE]");
        println!("                                         manage the Max Performance preset");
        println!("  --cli list-mods                        print all mod ids");
        println!("  --cli app-version                      print the mod manager version");
        println!("  --cli version                          current Path of Exile 2 version from the patch server");
        println!("  --game accepts an install path, poe1, or poe2.");
        return 0;
    }

    let flag = |name: &str| -> Option<String> {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };

    if args.iter().position(|arg| arg == "--game").is_some_and(|i| {
        args.get(i + 1).is_none_or(|target| target.starts_with("--"))
    }) {
        eprintln!("--game requires an install path, poe1, or poe2.");
        return 2;
    }
    let resolve_dir = || match flag("--game") {
        Some(target) => resolve_game_arg(&target),
        None => game::find_game_dir(),
    };

    match cmd {
        "app-version" => {
            println!("{}", crate::updates::VERSION);
            0
        }
        "performance" => run_performance(&args[1..]),
        "list-mods" => {
            println!("core mods:");
            for id in patches::ALL {
                println!("  {:<22} {} - {}", id, patches::display_name(id), patches::description(id));
            }
            println!("extra mods:");
            for p in crate::patches_extra::all_extra() {
                println!("  {:<22} {} - {}", p.id, p.name, p.description);
            }
            0
        }
        "status" => {
            let Some(dir) = resolve_dir() else {
                eprintln!("No Path of Exile install found. Pass --game <dir>.");
                return 2;
            };
            match ops::inspect(&dir) {
                Ok(st) => {
                    println!("Game: {} ({})", dir.display(), st.version.display_name());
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
                eprintln!("No Path of Exile install found. Pass --game <dir>.");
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
                eprintln!("No Path of Exile install found. Pass --game <dir>.");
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
                eprintln!("No Path of Exile install found. Pass --game <dir>.");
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

fn resolve_game_arg(target: &str) -> Option<PathBuf> {
    use game::GameVersion;
    let version = match target {
        "poe1" => GameVersion::Poe1,
        "poe2" => GameVersion::Poe2,
        _ => return Some(PathBuf::from(target)),
    };
    let dir = game::Settings::load().game_dir(version)?;
    (ops::version_for_install(&dir).ok()? == version).then_some(dir)
}

fn run_performance(args: &[String]) -> i32 {
    use performance::Action;

    let usage = "Usage: --cli performance <preview|apply|restore> [--game DIR | --config FILE]";
    let action = match args.first().map(String::as_str) {
        Some("preview") => Action::Preview,
        Some("apply") => Action::Apply,
        Some("restore") => Action::Restore,
        _ => {
            eprintln!("{usage}");
            return 2;
        }
    };
    let config = |dir: Option<PathBuf>| {
        let dir = dir.ok_or_else(|| anyhow::anyhow!("No game install found. Pass --game DIR."))?;
        performance::config_path_for_install(&dir)
    };
    let path = match &args[1..] {
        [] => config(game::find_game_dir()),
        [flag, path] if flag == "--game" => config(resolve_game_arg(path)),
        [flag, path] if flag == "--config" => Ok(PathBuf::from(path)),
        _ => {
            eprintln!("{usage}");
            return 2;
        }
    };
    match path.and_then(|path| performance::run(&path, action)) {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            0
        }
        Err(e) => {
            eprintln!("error: {e:#}");
            1
        }
    }
}

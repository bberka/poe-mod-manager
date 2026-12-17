//! Locate the PoE1 / PoE2 install (Steam / standalone / Epic) and read its settings.

use anyhow::{bail, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Which game an install is. Detected from the index contents, not the path.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameVersion {
    Poe1,
    Poe2,
}

impl GameVersion {
    pub fn display_name(self) -> &'static str {
        match self {
            GameVersion::Poe1 => "Path of Exile",
            GameVersion::Poe2 => "Path of Exile 2",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            GameVersion::Poe1 => "poe1",
            GameVersion::Poe2 => "poe2",
        }
    }
}

/// A candidate that looks like a PoE install folder (both games use Bundles2).
fn is_game_dir(p: &Path) -> bool {
    p.join("Bundles2").join("_.index.bin").is_file()
}

fn steam_library_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    // Registry: HKCU\Software\Valve\Steam -> SteamPath
    if let Some(p) = reg_read_string(r"Software\Valve\Steam", "SteamPath") {
        roots.push(PathBuf::from(p.replace('/', "\\")));
    }
    // Common default locations
    for p in [
        r"C:\Program Files (x86)\Steam",
        r"C:\Program Files\Steam",
        r"D:\Steam",
        r"D:\SteamLibrary",
        r"E:\SteamLibrary",
        r"F:\SteamLibrary",
    ] {
        let pb = PathBuf::from(p);
        if !roots.contains(&pb) {
            roots.push(pb);
        }
    }
    roots
}

fn steam_manifest_dirs(steam_root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![steam_root.join("steamapps")];
    let vdf = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(&vdf) {
        for line in text.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("\"path\"") {
                let rest = rest.trim_start().trim_start_matches('\t').trim_start();
                if let Some(s) = rest.strip_prefix('"') {
                    if let Some(end) = s.find('"') {
                        let p = s[..end].replace("\\\\", "\\");
                        let cand = PathBuf::from(&p).join("steamapps");
                        if !dirs.contains(&cand) {
                            dirs.push(cand);
                        }
                    }
                }
            }
        }
    }
    dirs
}

/// Steam app ids: PoE1 is 238960, PoE2 is 2694490.
const APP_POE1: &str = "238960";
const APP_POE2: &str = "2694490";

fn appmanifest_installdir(steamapps: &Path, appid: &str) -> Option<String> {
    let manifest = steamapps.join(format!("appmanifest_{appid}.acf"));
    let text = std::fs::read_to_string(manifest).ok()?;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("\"installdir\"") {
            let rest = rest.trim_start().trim_start_matches('\t').trim_start();
            if let Some(s) = rest.strip_prefix('"') {
                if let Some(end) = s.find('"') {
                    return Some(s[..end].to_string());
                }
            }
        }
    }
    None
}

/// Config file written next to our exe (or in `%APPDATA%`) storing the game path.
fn settings_file() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata)
            .join("poe2-mod-manager")
            .join("settings.json");
    }
    PathBuf::from("poe2-mod-manager.settings.json")
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct GameProfile {
    pub game_dir: Option<PathBuf>,
    pub auto_apply: bool,
    pub zoom: f32,
    pub wanted: Vec<String>,
}

impl Default for GameProfile {
    fn default() -> Self {
        Self {
            game_dir: None,
            auto_apply: true,
            zoom: crate::patches::DEFAULT_ZOOM,
            wanted: crate::patches::ALL
                .iter()
                .map(|id| id.to_string())
                .collect(),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    #[serde(flatten)]
    pub active: GameProfile,
    selected_game: Option<GameVersion>,
    profiles: HashMap<GameVersion, GameProfile>,
    pub auto_update_app: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            active: GameProfile::default(),
            selected_game: None,
            profiles: HashMap::new(),
            auto_update_app: true,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        let mut settings: Self = std::fs::read_to_string(settings_file())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if settings.selected_game.is_none() {
            let legacy_game = settings
                .active
                .game_dir
                .as_deref()
                .and_then(|dir| crate::ops::version_for_install(dir).ok());
            settings.selected_game = Some(legacy_game.unwrap_or_else(|| {
                if auto_detect_poe2().is_none() && auto_detect_poe1().is_some() {
                    GameVersion::Poe1
                } else {
                    GameVersion::Poe2
                }
            }));
            if legacy_game.is_none() {
                settings.active.game_dir = None;
            }
        }
        settings
    }

    pub fn selected_game(&self) -> GameVersion {
        self.selected_game.unwrap_or(GameVersion::Poe2)
    }

    pub fn select_game(&mut self, version: GameVersion) {
        let previous = self.selected_game();
        if previous != version {
            let next = self.profiles.remove(&version).unwrap_or_default();
            self.profiles
                .insert(previous, std::mem::replace(&mut self.active, next));
        }
        self.selected_game = Some(version);
    }

    pub fn profile(&self, version: GameVersion) -> Option<&GameProfile> {
        if self.selected_game() == version {
            Some(&self.active)
        } else {
            self.profiles.get(&version)
        }
    }

    pub fn game_dir(&self, version: GameVersion) -> Option<PathBuf> {
        self.profile(version)
            .and_then(|profile| profile.game_dir.clone())
            .filter(|dir| is_game_dir(dir))
            .or_else(|| auto_detect_for(version))
    }

    pub fn discover_install(&mut self, version: GameVersion) -> Option<PathBuf> {
        let dir = self.game_dir(version)?;
        if self.selected_game() == version {
            self.active.game_dir = Some(dir.clone());
        } else {
            let profile = self.profiles.entry(version).or_insert_with(|| {
                let state = crate::ops::State::load(&dir);
                let mut profile = GameProfile::default();
                if state.zoom > 0.0 {
                    profile.zoom = state.zoom;
                    profile.wanted = state.applied_mods;
                }
                profile
            });
            profile.game_dir = Some(dir.clone());
        }
        Some(dir)
    }

    pub fn save(&self) {
        let p = settings_file();
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(&p, s);
        }
    }
}

pub fn settings_path() -> PathBuf {
    settings_file()
}

/// Find the game directory (configured path first, then auto-detect: PoE2,
/// then PoE1).
pub fn find_game_dir() -> Option<PathBuf> {
    let settings = Settings::load();
    settings.game_dir(settings.selected_game())
}

pub fn auto_detect_for(version: GameVersion) -> Option<PathBuf> {
    match version {
        GameVersion::Poe1 => auto_detect_poe1(),
        GameVersion::Poe2 => auto_detect_poe2(),
    }
}

fn auto_detect_steam_for(appid: &str, fallback_dir: &str) -> Option<PathBuf> {
    for root in steam_library_roots() {
        if !root.is_dir() {
            continue;
        }
        for apps in steam_manifest_dirs(&root) {
            if !apps.is_dir() {
                continue;
            }
            let dirname =
                appmanifest_installdir(&apps, appid).unwrap_or_else(|| fallback_dir.to_string());
            let cand = apps.join("common").join(&dirname);
            if is_game_dir(&cand) {
                return Some(cand);
            }
            // fallback common name even without manifest
            let cand2 = apps.join("common").join(fallback_dir);
            if is_game_dir(&cand2) {
                return Some(cand2);
            }
        }
    }
    None
}

/// Find an installed game, checking Path of Exile 2 first.
pub fn auto_detect() -> Option<PathBuf> {
    auto_detect_poe2().or_else(auto_detect_poe1)
}

fn auto_detect_poe2() -> Option<PathBuf> {
    if let Some(p) = auto_detect_steam_for(APP_POE2, "Path of Exile 2") {
        return Some(p);
    }
    for p in [
        r"C:\Program Files (x86)\Grinding Gear Games\Path of Exile 2",
        r"C:\Program Files\Grinding Gear Games\Path of Exile 2",
        r"C:\Program Files\Epic Games\PathOfExile2",
    ] {
        let pb = PathBuf::from(p);
        if is_game_dir(&pb) {
            return Some(pb);
        }
    }
    None
}

/// Auto-detect a Path of Exile 1 install.
pub fn auto_detect_poe1() -> Option<PathBuf> {
    if let Some(p) = auto_detect_steam_for(APP_POE1, "Path of Exile") {
        return Some(p);
    }
    for p in [
        r"C:\Program Files (x86)\Grinding Gear Games\Path of Exile",
        r"C:\Program Files\Grinding Gear Games\Path of Exile",
        r"C:\Program Files\Epic Games\PathOfExile",
    ] {
        let pb = PathBuf::from(p);
        if is_game_dir(&pb) {
            return Some(pb);
        }
    }
    None
}

pub fn bundles_dir(game_dir: &Path) -> PathBuf {
    game_dir.join("Bundles2")
}

pub fn validate_game_dir(p: &Path) -> Result<()> {
    if !p.is_dir() {
        bail!("'{}' is not a folder", p.display());
    }
    if !p.join("Bundles2").join("_.index.bin").is_file() {
        bail!(
            "'{}' does not contain Bundles2\\_.index.bin - not a Path of Exile folder",
            p.display()
        );
    }
    Ok(())
}

/// Is the game process currently running? (Tests may override with POE2MM_ALLOW_RUNNING=1.)
pub fn game_running() -> bool {
    any_game_running(|_| true)
}

pub fn install_running(game_dir: &Path) -> bool {
    let target = game_dir.canonicalize();
    any_game_running(|exe| {
        let running_dir = exe
            .and_then(Path::parent)
            .and_then(|dir| dir.canonicalize().ok());
        match (&target, running_dir) {
            (Ok(target), Some(running)) => target
                .to_string_lossy()
                .eq_ignore_ascii_case(&running.to_string_lossy()),
            _ => true,
        }
    })
}

pub fn version_running(version: GameVersion) -> bool {
    any_game_running(|exe| {
        exe.and_then(Path::parent)
            .and_then(|dir| crate::ops::version_for_install(dir).ok())
            .is_none_or(|running| running == version)
    })
}

fn any_game_running(mut matches_target: impl FnMut(Option<&Path>) -> bool) -> bool {
    if std::env::var("POE2MM_ALLOW_RUNNING").ok().as_deref() == Some("1") {
        return false;
    }
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return true;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        let mut found = false;
        while ok != 0 {
            let len = e
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(e.szExeFile.len());
            let name: String = String::from_utf16_lossy(&e.szExeFile[..len]);
            let lower = name.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "pathofexile.exe"
                    | "pathofexile_x64.exe"
                    | "pathofexilesteam.exe"
                    | "pathofexile_x64steam.exe"
                    | "pathofexileegs.exe"
                    | "pathofexile_x64egs.exe"
                    | "pathofexile_kg.exe"
            ) && matches_target(process_image(e.th32ProcessID).as_deref())
            {
                found = true;
                break;
            }
            ok = Process32NextW(snap, &mut e);
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn process_image(pid: u32) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let found = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        (found != 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&path[..len as usize])))
    }
}

fn reg_read_string(subkey: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
    };
    let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
    let sub = w(subkey);
    let val = w(value);
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return None;
        }
        let mut ty = 0u32;
        let mut len = 0u32;
        let rc = RegQueryValueExW(
            hkey,
            val.as_ptr(),
            std::ptr::null(),
            &mut ty,
            std::ptr::null_mut(),
            &mut len,
        );
        if rc != 0 || ty != REG_SZ || len == 0 {
            RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u8; len as usize + 2];
        let mut len2 = buf.len() as u32;
        let rc = RegQueryValueExW(
            hkey,
            val.as_ptr(),
            std::ptr::null(),
            &mut ty,
            buf.as_mut_ptr(),
            &mut len2,
        );
        RegCloseKey(hkey);
        if rc != 0 {
            return None;
        }
        let u16s: Vec<u16> = buf[..len2 as usize]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let s = String::from_utf16_lossy(&u16s);
        Some(s.trim_end_matches('\0').to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_legacy_preferences_and_keeps_profiles_independent() {
        let legacy = r#"{"game_dir":"C:/PoE","zoom":2.25,"wanted":[],"auto_apply":false,"auto_update_app":false}"#;
        let mut settings: Settings = serde_json::from_str(legacy).unwrap();
        assert!(settings.selected_game.is_none());
        // Loading assigns legacy preferences to the game detected at the old path.
        settings.selected_game = Some(GameVersion::Poe1);
        settings.select_game(GameVersion::Poe2);
        assert_eq!(settings.active.zoom, crate::patches::DEFAULT_ZOOM);
        assert_eq!(settings.active.wanted.len(), crate::patches::ALL.len());
        settings.active.game_dir = Some(PathBuf::from("C:/PoE2"));
        settings.active.zoom = 1.5;

        let saved = serde_json::to_string(&settings).unwrap();
        let mut restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.selected_game(), GameVersion::Poe2);
        assert_eq!(restored.active.game_dir, Some(PathBuf::from("C:/PoE2")));
        assert_eq!(restored.active.zoom, 1.5);
        restored.select_game(GameVersion::Poe1);
        assert_eq!(restored.active.game_dir, Some(PathBuf::from("C:/PoE")));
        assert_eq!(restored.active.zoom, 2.25);
        assert!(restored.active.wanted.is_empty());
        assert!(!restored.active.auto_apply);
        assert!(!restored.auto_update_app);
    }
}

use crate::game::{self, GameVersion};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::ops::Range;
use std::os::windows::{ffi::OsStringExt, fs::OpenOptionsExt};
use std::path::{Path, PathBuf};

const DISPLAY: &[(&str, &str)] = &[
    ("antialias_mode", "0"),
    ("bloom_strength", "0.25"),
    ("global_illumination_detail", "0"),
    ("light_quality", "0"),
    ("post_processing", "false"),
    ("screenspace_effects", "0"),
    ("screenspace_effects_resolution", "0"),
    ("shadow_type", "Low"),
    ("texture_filtering", "0"),
    ("texture_quality", "Low"),
    ("use_dynamic_particle_culling", "true"),
    ("use_dynamic_particle_culling2", "true"),
    ("use_dynamic_resolution", "true"),
    ("water_detail", "0"),
];
const GENERAL: &[(&str, &str)] = &[("engine_multithreading_mode", "enabled")];
const SOUND: &[(&str, &str)] = &[
    ("ambient_sound_volume2", "false"),
    ("channel_count", "low"),
    ("chat_alert_sound_volume", "false"),
    ("dialogue_sound_volume2", "false"),
    ("music_volume2", "false"),
    ("reverb_enabled2", "false"),
    ("sound_effects_volume2", "false"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Preview,
    Apply,
    Restore,
}

pub fn config_path_for_install(game_dir: &Path) -> Result<PathBuf> {
    config_path(crate::ops::version_for_install(game_dir)?)
}

fn config_path(version: GameVersion) -> Result<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};

    let documents = unsafe {
        let mut path = std::ptr::null_mut();
        let result = SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut path);
        ensure!(result >= 0 && !path.is_null(), "could not locate Documents");
        let len = (0..).take_while(|&index| *path.add(index) != 0).count();
        let documents = OsString::from_wide(std::slice::from_raw_parts(path, len));
        CoTaskMemFree(path.cast());
        documents
    };
    let name = match version {
        GameVersion::Poe1 => "production_Config.ini",
        GameVersion::Poe2 => "poe2_production_Config.ini",
    };
    Ok(PathBuf::from(documents)
        .join("My Games")
        .join(version.display_name())
        .join(name))
}

struct Entry<'a> {
    section: &'static str,
    key: &'static str,
    target: &'static str,
    value: &'a str,
    range: Range<usize>,
}

#[derive(Deserialize, Serialize)]
struct SavedValue {
    section: String,
    key: String,
    before: String,
    applied: String,
}

impl SavedValue {
    fn matches(&self, entry: &Entry<'_>) -> bool {
        self.section == entry.section && self.key == entry.key
    }
}

fn entries(config: &str) -> Result<Vec<Entry<'_>>> {
    let mut entries: Vec<Entry<'_>> = Vec::new();
    let mut section = "";
    let mut targets: &[(&str, &str)] = &[];
    let mut offset = 0;
    for line in config.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        if let Some(header) = trimmed.strip_prefix('[') {
            let name = header.split_once(']').map(|(name, _)| name.trim());
            let group: (&str, &[(&str, &str)]) = match name.map(str::to_ascii_uppercase).as_deref()
            {
                Some("DISPLAY") => ("DISPLAY", DISPLAY),
                Some("GENERAL") => ("GENERAL", GENERAL),
                Some("SOUND") => ("SOUND", SOUND),
                _ => ("", &[]),
            };
            (section, targets) = group;
            continue;
        }
        if targets.is_empty() || trimmed.starts_with([';', '#']) {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let Some(&(key, target)) = targets
            .iter()
            .find(|(key, _)| name.trim().eq_ignore_ascii_case(key))
        else {
            continue;
        };
        ensure!(
            !entries.iter().any(|e| e.section == section && e.key == key),
            "config has duplicate [{section}] {key} entries"
        );
        let comment = value
            .char_indices()
            .find(|&(i, c)| {
                matches!(c, '#' | ';') && (i == 0 || value.as_bytes()[i - 1].is_ascii_whitespace())
            })
            .map_or(value.len(), |(i, _)| i);
        let raw = &value[..comment];
        let leading = raw.len() - raw.trim_start_matches([' ', '\t']).len();
        let value = raw[leading..].trim_end();
        let start = start + name.len() + 1 + leading;
        entries.push(Entry {
            section,
            key,
            target,
            value,
            range: start..start + value.len(),
        });
    }
    Ok(entries)
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temp = sidecar(path, ".poe-mod-manager.tmp");
    {
        let mut file =
            File::create(&temp).with_context(|| format!("creating {}", temp.display()))?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&temp, path).with_context(|| format!("replacing {}", path.display()))
}

fn read_saved(path: &Path) -> Result<Vec<SavedValue>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("reading restore data from {}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

fn ensure_game_closed(version: Option<GameVersion>) -> Result<()> {
    ensure!(
        !version.map_or_else(game::game_running, game::version_running),
        "close the game that uses this config before changing it"
    );
    Ok(())
}

/// Apply or restore only recognized settings in an existing game config.
pub fn run(path: &Path, action: Action) -> Result<Vec<String>> {
    let config_path = path.canonicalize().with_context(|| {
        format!(
            "finding {} (start the game once to generate the config)",
            path.display()
        )
    })?;
    let mut output = vec![format!("Max Performance | {}", path.display())];
    if action == Action::Preview {
        let config = fs::read_to_string(&config_path)?;
        let entries = entries(&config)?;
        ensure!(
            !entries.is_empty(),
            "no recognized performance settings found"
        );
        for entry in entries
            .iter()
            .filter(|e| !e.value.eq_ignore_ascii_case(e.target))
        {
            output.push(format!(
                "[{}] {}: {} -> {}",
                entry.section, entry.key, entry.value, entry.target
            ));
        }
        output.push(format!(
            "{} of {} settings would change.",
            output.len() - 1,
            entries.len()
        ));
        return Ok(output);
    }

    let version = match path.file_name().and_then(|name| name.to_str()) {
        Some(name) if name.eq_ignore_ascii_case("production_Config.ini") => Some(GameVersion::Poe1),
        Some(name) if name.eq_ignore_ascii_case("poe2_production_Config.ini") => {
            Some(GameVersion::Poe2)
        }
        _ => None,
    };
    ensure_game_closed(version)?;
    let lock_path = sidecar(&config_path, ".poe-mod-manager.lock");
    let _lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(&lock_path)
        .with_context(|| format!("locking {}", path.display()))?;
    let original =
        fs::read_to_string(&config_path).with_context(|| format!("reading {}", path.display()))?;
    let backup = sidecar(&config_path, ".poe-mod-manager.json");
    let mut saved = read_saved(&backup)?;
    let mut updated = original.clone();
    let entries = entries(&original)?;
    let mut changed = 0;

    if action == Action::Apply {
        ensure!(
            !entries.is_empty(),
            "no recognized performance settings found"
        );
        for entry in entries.iter().rev() {
            if entry.value.eq_ignore_ascii_case(entry.target) {
                continue;
            }
            saved.retain(|saved| !saved.matches(entry));
            saved.push(SavedValue {
                section: entry.section.into(),
                key: entry.key.into(),
                before: entry.value.into(),
                applied: entry.target.into(),
            });
            updated.replace_range(entry.range.clone(), entry.target);
            changed += 1;
        }
        if changed > 0 {
            // Save undo data before editing the config. A retry can use it if the write fails.
            write_atomic(&backup, &serde_json::to_vec_pretty(&saved)?)?;
        }
        output.push(format!("{changed} preset setting(s) updated."));
    } else {
        for entry in entries.iter().rev() {
            if let Some(record) = saved.iter().find(|s| s.matches(entry)) {
                if entry.value.eq_ignore_ascii_case(&record.applied) {
                    updated.replace_range(entry.range.clone(), &record.before);
                    changed += 1;
                }
            }
        }
        output.push(format!(
            "{changed} setting(s) restored, {} changed or missing since Apply.",
            saved.len() - changed
        ));
    }

    if changed > 0 {
        ensure_game_closed(version)?;
        if fs::read(&config_path)? != original.as_bytes() {
            bail!("the game config changed during the operation; try again");
        }
        write_atomic(&config_path, updated.as_bytes())?;
    }
    if action == Action::Restore && !saved.is_empty() {
        fs::remove_file(&backup).with_context(|| format!("removing {}", backup.display()))?;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_sections_and_keeps_exact_value_ranges() {
        let ini = "\u{feff}[display]\r\n  texture_quality = Medium   ; old\r\n[SOUND]\nitem_filter_sound_volume2=45\nsound_effects_volume2=75\n[UI]\ntexture_quality=High";
        let found = entries(ini).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].target, "Low");
        assert_eq!(&ini[found[0].range.clone()], "Medium");
        assert_eq!(found[1].target, "false");
        assert_eq!(&ini[found[1].range.clone()], "75");
    }

    #[test]
    fn rejects_ambiguous_duplicate_settings() {
        assert!(entries("[DISPLAY]\ntexture_quality=Medium\nTexture_Quality=High").is_err());
    }
}

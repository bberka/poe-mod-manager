use crate::{hash, net};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const EXE: &str = "poe-mod-manager.exe";
pub const RELEASES_URL: &str = "https://github.com/bberka/poe-mod-manager/releases/latest";
const STAGE_PREFIX: &str = ".poe-mod-manager-update-";
const REPO: &str = "bberka/poe-mod-manager";
const MAX_EXE: usize = 64 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    digest: Option<String>,
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut result = [0; 3];
    for value in &mut result {
        let part = parts.next()?;
        *value = part.parse().ok()?;
        if part != value.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(result)
}

fn release_asset(release: Release, current: &str) -> Result<Option<(String, Asset)>> {
    let tag = release.tag_name;
    let available = tag
        .strip_prefix('v')
        .and_then(version)
        .ok_or_else(|| anyhow!("invalid release version: {tag}"))?;
    let current = version(current).ok_or_else(|| anyhow!("invalid app version"))?;
    if available <= current {
        return Ok(None);
    }
    let asset = release
        .assets
        .into_iter()
        .find(|asset| asset.name == EXE)
        .context("the latest release has no Windows update asset")?;
    Ok(Some((tag, asset)))
}

fn verify_asset(asset: &Asset, bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() == asset.size,
        "download size did not match the release"
    );
    let expected = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .context("the release has no SHA-256 digest")?;
    ensure!(
        hash::sha256_hex(bytes).eq_ignore_ascii_case(expected),
        "download checksum did not match the release"
    );
    ensure!(
        bytes.starts_with(b"MZ"),
        "the update is not a Windows executable"
    );
    Ok(())
}

pub struct StagedUpdate {
    pub tag: String,
    path: PathBuf,
    previous_hash: String,
}

impl Drop for StagedUpdate {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub fn is_packaged_app() -> bool {
    std::env::current_exe().is_ok_and(|path| {
        path.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(EXE))
    })
}

/// Fetch the stable release and stage its verified executable without touching the installed app.
pub fn prepare() -> Result<Option<StagedUpdate>> {
    let release = net::http_get(
        &format!("https://api.github.com/repos/{REPO}/releases/latest"),
        512 * 1024,
    )?;
    let Some((tag, asset)) = release_asset(serde_json::from_slice(&release)?, VERSION)? else {
        return Ok(None);
    };
    ensure!(
        asset.size > 0 && asset.size <= MAX_EXE,
        "invalid release asset size"
    );
    let current = std::env::current_exe()?;
    ensure!(
        current
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(EXE)),
        "open the packaged {EXE} to install app updates"
    );
    let bytes = net::http_get(
        &format!("https://github.com/{REPO}/releases/download/{tag}/{EXE}"),
        asset.size,
    )?;
    verify_asset(&asset, &bytes)?;

    let pid = std::process::id();
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let mut staged = StagedUpdate {
        tag,
        path: current.with_file_name(format!("{STAGE_PREFIX}{pid}-{nonce}.exe")),
        previous_hash: hash::sha256_hex(&fs::read(&current)?),
    };
    let mut file = match File::options()
        .write(true)
        .create_new(true)
        .open(&staged.path)
    {
        Ok(file) => file,
        Err(error) => {
            let path = std::mem::take(&mut staged.path);
            return Err(error).with_context(|| format!("staging update in {}", path.display()));
        }
    };
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(Some(staged))
}

impl StagedUpdate {
    /// Launch the verified binary as a helper. The caller should then close its window.
    pub fn launch(mut self, restart: bool) -> Result<()> {
        Command::new(&self.path)
            .arg("--install-update")
            .arg(std::process::id().to_string())
            .arg(&self.previous_hash)
            .arg(if restart { "restart" } else { "close" })
            .spawn()
            .context("starting the app updater")?;
        self.path.clear();
        Ok(())
    }
}

fn wait_for_app(pid: u32) -> Result<()> {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
                return Ok(()); // The app has already exited.
            }
            return Err(error).context("waiting for the old app");
        }
        let result = WaitForSingleObject(handle, 30_000);
        CloseHandle(handle);
        ensure!(result == WAIT_OBJECT_0, "the old app did not exit");
    }
    Ok(())
}

fn is_stage_name(name: &str) -> bool {
    name.strip_prefix(STAGE_PREFIX)
        .and_then(|s| s.strip_suffix(".exe"))
        .and_then(|s| s.split_once('-'))
        .is_some_and(|(pid, nonce)| pid.parse::<u32>().is_ok() && nonce.parse::<u128>().is_ok())
}

fn replace_executable(helper: &Path, target: &Path, previous: &str) -> Result<PathBuf> {
    ensure!(
        hash::sha256_hex(&fs::read(target)?) == previous,
        "the installed app changed during the update"
    );
    let backup = target.with_extension("exe.bak");
    let backup_temp = helper.with_extension("backup");
    let next = helper.with_extension("next");
    let replacing = (|| -> Result<()> {
        fs::copy(target, &backup_temp)?;
        fs::rename(&backup_temp, &backup)?;
        fs::copy(helper, &next)?;
        File::options().write(true).open(&next)?.sync_all()?;
        fs::rename(&next, target)?;
        Ok(())
    })();
    let _ = fs::remove_file(backup_temp);
    let _ = fs::remove_file(next);
    replacing.context("replacing the app executable")?;
    Ok(backup)
}

fn install(pid: u32, previous: &str, restart: bool) -> Result<()> {
    let helper = std::env::current_exe()?;
    let name = helper
        .file_name()
        .and_then(|name| name.to_str())
        .context("invalid updater path")?;
    ensure!(is_stage_name(name), "run updates from the app window");
    wait_for_app(pid)?;

    let lock_path = helper.with_file_name(".poe-mod-manager-update.lock");
    let _lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(lock_path)
        .context("another app update is already running")?;
    let target = helper.with_file_name(EXE);
    let backup = replace_executable(&helper, &target, previous)?;
    let mode = if restart {
        "--updated"
    } else {
        "--update-cleanup"
    };
    if let Err(error) = Command::new(&target).arg(mode).arg(name).spawn() {
        fs::rename(&backup, &target).context("restoring the previous app after a restart error")?;
        bail!("could not start the updated app. The previous executable was restored: {error}");
    }
    Ok(())
}

fn cleanup_helper(helper: PathBuf) {
    // Windows releases the helper's executable after the helper process exits.
    for _ in 0..20 {
        match fs::remove_file(&helper) {
            Ok(()) => break,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

pub fn handle_startup(args: &[String]) -> bool {
    match args.get(1).map(String::as_str) {
        Some("--install-update") => {
            let result = match args {
                [_, _, pid, previous, mode] if mode == "restart" || mode == "close" => pid
                    .parse::<u32>()
                    .context("invalid app process ID")
                    .and_then(|pid| install(pid, previous, mode == "restart")),
                _ => Err(anyhow!("invalid update request")),
            };
            if let Err(error) = result {
                use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
                let message: Vec<u16> = format!("App update failed: {error:#}")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                let title: Vec<u16> = "Path of Exile Mod Manager"
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        message.as_ptr(),
                        title.as_ptr(),
                        MB_ICONERROR,
                    );
                }
                std::process::exit(1);
            }
            true
        }
        Some(mode @ ("--updated" | "--update-cleanup")) => {
            if let Some(name) = args.get(2).filter(|name| is_stage_name(name)) {
                if let Ok(exe) = std::env::current_exe() {
                    let helper = exe.with_file_name(name);
                    if mode == "--update-cleanup" {
                        cleanup_helper(helper);
                    } else {
                        std::thread::spawn(move || cleanup_helper(helper));
                    }
                }
            }
            mode == "--update-cleanup"
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_stable_versions_numerically() {
        assert!(version("0.10.0") > version("0.2.9"));
        assert_eq!(version("1.0.0-rc.1"), None);
        assert_eq!(version("1.00.0"), None);
    }

    #[test]
    fn verifies_the_release_digest_and_size() {
        let bytes = b"MZ example executable";
        let mut asset = Asset {
            name: EXE.into(),
            size: bytes.len(),
            digest: Some(format!("sha256:{}", hash::sha256_hex(bytes))),
        };
        assert!(verify_asset(&asset, bytes).is_ok());
        assert!(verify_asset(&asset, b"MZ other executable!!").is_err());
        asset.digest = None;
        assert!(verify_asset(&asset, bytes).is_err());
    }
}

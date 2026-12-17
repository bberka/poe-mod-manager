# Path of Exile Mod Manager

A Windows mod manager for Path of Exile and Path of Exile 2. Both games support these three mods.

| Mod | Effect |
| --- | --- |
| Camera zoom | Locks the game camera at a fixed zoom. 1.9x by default, 1.0x to 2.5x from the window. |
| Enemy health bars | Every monster shows its health bar. |
| Minimap reveal | The whole map is visible instead of only the part you walked past. |

It edits the game's own data files under `Bundles2`. No AutoHotkey, no .NET runtime and no other tool is needed.

## Choose a game

Select **Path of Exile** or **Path of Exile 2** at the top of the window. Each game remembers its own folder, camera zoom, mod selections, and automatic re-apply preference. **Find game** searches for the selected game. **Browse...** accepts that game's folder containing `Bundles2\_.index.bin`.

| Game | Default Steam folder |
| --- | --- |
| Path of Exile | `C:\Program Files (x86)\Steam\steamapps\common\Path of Exile` |
| Path of Exile 2 | `C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2` |

The apply button names the target game. Re-apply, Revert, and Max Performance also follow the selected game. Close that game before making changes. You can leave the other game running.

From the command line, pass `--game poe1`, `--game poe2`, or an install folder. With no `--game`, the CLI uses the last selected game.

```powershell
poe-mod-manager.exe --cli status --game poe1
poe-mod-manager.exe --cli performance preview --game poe2
```

## Install

Works on Windows 10 and 11, 64-bit, on Steam, Epic and standalone installs.

1. Download `poe-mod-manager.zip` from the [Releases page](https://github.com/bberka/poe-mod-manager/releases/latest).
2. Unzip the folder somewhere you can find it, for example `Documents\Path of Exile Mod Manager`.
3. Close the game before applying mods.
4. Double-click `poe-mod-manager.exe`.
5. If Windows says "Windows protected your PC", click More info and then Run anyway. The file is not code signed.
6. Pick the game at the top of the window. Use Browse... if you need to set its install folder manually.
7. Tick the mods you want and set the camera zoom.
8. Click the Apply button for your game and wait for the line that starts with "Applied -".
9. Start the game.

What is in the zip:

| File | Purpose |
| --- | --- |
| `poe-mod-manager.exe` | The window and the command line. |
| `reapply.cmd` | Double-click after a game patch to put the mods back. |
| `README.txt` | These instructions in plain text. |
| `LICENSE`, `NOTICE` | License and third-party credits. |

## App updates

The app shows its version and update controls at the top of the window. With **Auto-update on**, it checks GitHub when opened, downloads and verifies any newer stable release, and installs it when you close the window. Choose **Restart to update** to install immediately and reopen the app. Turn **Auto-update off** to use **Check for updates** and **Restart to update** manually.

If you are upgrading from v0.1.0, download the current release using the link above and open the new `poe-mod-manager.exe`. Existing manager settings and mod records carry over. Put the app in a folder you can write to so it can replace its executable and save the previous one as `poe-mod-manager.exe.bak`.

## After a game update

A game patch replaces the files the tool changed, and the mods stop working. Any one of these puts them back:

- Open `poe-mod-manager.exe` again and select the patched game. Its automatic re-apply option is on by default. The window restores the last applied mods once it detects a changed game index and the game is closed.
- Double-click `reapply.cmd`.
- Press Re-apply all in the window.

Re-apply uses the mods and zoom from your last Apply, not the current checkboxes or zoom control. Setting the zoom to 2.2 and not clicking Apply mods leaves the next re-apply at the old value.

## Max Performance

Select your game folder and click **Preview** in Max Performance to see the proposed config changes. Close the game and click **Apply preset** to lower graphics settings, enable dynamic resolution and particle culling, and mute game audio while keeping your loot filter volume. The preset uses settings present in the selected game's config. It keeps your renderer, upscaler, window mode, sync, chat and driver preferences.

Click **Restore settings** to undo the preset. Restore gives each modified setting its previous value if it still matches the preset. If you changed a value in-game after applying, restore keeps your newer value.

```powershell
poe-mod-manager.exe --cli performance preview
poe-mod-manager.exe --cli performance apply
poe-mod-manager.exe --cli performance restore
```

Use `--game DIR` to select the other game or `--config FILE` to target an existing config directly. Run the game once to generate its config.

## Extra mods for Path of Exile 2

The window lists the three main mods. Thirty more ids exist and are applied from the command line. To see them all:

```
poe-mod-manager.exe --cli list-mods
```

Apply any set by listing the ids after `--mods`:

```
poe-mod-manager.exe --cli apply --mods forcezoom,minimapreveal,monsterhpbar,nullfog,nullshadows --zoom 1.9
```

The extra IDs come from the old patcher's PoE2 rules. Compatibility with Path of Exile 1 is unverified. Apply them with the game closed and use Revert my edits if something looks wrong.

Ids that are omitted are not applied; a plain `apply` with no flags re-applies the last applied set. The ids:

| Id | What it does |
| --- | --- |
| `nullfog` | Removes fog from the environment. |
| `nullshadows` | Removes environment shadows. |
| `nullenvironment` | Removes environment lighting, water and post-processing. |
| `nullenvironmentfx` | Removes ambient environment effects such as lights, wind and decals. |
| `nulldarkness` | Brightens dark areas. |
| `nullenvironmentsounds` | Mutes music, ambience and footsteps. |
| `nullbloomshaders` | Disables the bloom glow. |
| `nullshadowshaders` | Removes fine contact shadows. |
| `nullaoparticles` | Removes particle and trail effects objects play. |
| `nulleffectpackages` | Removes bundled visual effects. |
| `nullparticles` | Replaces particle effects with a stub. |
| `nullwakeparticles` | Removes wake and trail effects. |
| `nullwakepets` | Removes a fixed list of wake and trail effects. |
| `nullwaterffx` | Flattens water rendering. |
| `nullitemmodels` | Removes ground item models. |
| `nullmtx` | Removes cosmetic (microtransaction) effects. |
| `nulleffects` | Removes a curated list of visual effects. |
| `silentmonsters` | Mutes most monster sounds. |
| `silentworld` | Mutes most world sounds. |
| `singleparticleflow` | Reduces large particle emitters to one short burst. |
| `nullmaterials` | Blanks surface materials. |
| `nullffx` | Blanks the core renderer shaders. Produces a black screen. |
| `nullrender` | Disables rendering for core game objects. |
| `nullshaders` | Blanks the core game shaders. Produces a black screen. |
| `nulldeliriumfog` | Removes delirium fog. |
| `removecorpses` | Hides monster bodies shortly after death. |
| `nullscreenweather` | Removes full-screen weather overlays. |
| `nullscreenfogshaders` | Wider fog removal, including weather and boss fog. |
| `mutewarcries` | Mutes warcry skill sounds. |
| `mutewarcryshouts` | Mutes your character's warcry shouts. |

Two ids are placeholders and do nothing yet: `nullatlasfog` and `removeshatter`.

## Undo

Press Revert my edits in the window, or run `poe-mod-manager.exe --cli revert`. This restores the files this tool changed. To get a completely untouched game, delete the `Bundles2\poe2mm` folder and let Steam verify the game files (or let the game update).

## If something goes wrong

- "Windows protected your PC": click More info, then Run anyway.
- "Path of Exile is running": close the game and click again.
- Nothing changed after Apply mods: read the log at the bottom of the window.
- The game does not start: press Revert my edits, then start the game again. If it still fails, verify the game files in Steam.

## Command line

```
poe-mod-manager.exe --cli status
poe-mod-manager.exe --cli apply [--mods a,b] [--zoom 1.9]
poe-mod-manager.exe --cli reapply
poe-mod-manager.exe --cli revert
poe-mod-manager.exe --cli list-mods
poe-mod-manager.exe --cli version
```

Pass `--game DIR` to `status`, `apply`, `reapply` or `revert` to target a specific install. For example, this applies the three core mods to the default Steam install of Path of Exile.

```
poe-mod-manager.exe --cli apply --game "C:\Program Files (x86)\Steam\steamapps\common\Path of Exile" --mods forcezoom,monsterhpbar,minimapreveal --zoom 1.9
```

The `version` command reports the Path of Exile 2 patch server version.

## How it works

Each changed file is written into its own bundle under `Bundles2\poe2mm\`, the bundle is added to the list in `Bundles2\_.index.bin`, and the file record points at it. The original location of every changed file is stored in `%APPDATA%\poe2-mod-manager\states\`, which is what revert and re-apply use.

Bundles are read and written with the open-source Oodle codec in `third_party/ooz`. No `oo2core.dll` is shipped or loaded.

## Build from source

Requirements: Rust stable and the Visual Studio C++ build tools. The release build links the C runtime statically, so the exe needs no Visual C++ redistributable.

```
cargo build --locked --release        # poe-mod-manager-win32.exe
cd ui-gpui
cargo build --locked --release        # poe-mod-manager.exe
```

Scripts in `scripts\`:

| Script | What it does |
| --- | --- |
| `package.ps1` | Builds the GPUI window and writes `dist\poe-mod-manager.zip` and `dist\poe-mod-manager.exe`. |
| `update.ps1` | `git pull`, rebuild, re-apply. `update.cmd` at the repo root calls it. |
| `update.ps1 -StatusOnly` | Shows what is applied. |
| `update.ps1 -Mods a,b -Zoom 1.9` | Applies a specific set instead of re-applying. |

`game_path.txt` can select a game folder for the update scripts. With no entry, the scripts use the app's saved game or an auto-detected install.

## Publish a version

Update both Cargo manifests to the same `MAJOR.MINOR.PATCH` and regenerate their lockfiles. Commit those files with your changes, then push the commit and its matching tag, for example `v0.2.0`. The [Windows release workflow](.github/workflows/release.yml) tests the tagged source, verifies the packaged executable reports that version, and publishes both downloads to GitHub Releases. The app uses the executable and its SHA-256 digest from the stable release.

To publish an existing tag that has no release yet, run the same workflow from the Actions tab and enter the tag.

## Credits and license

The patch definitions (camera zoom targets, monster HP stat lines, minimap shader replacements and the extra mods) come from the GgpXedit patcher.

Oodle compression uses the vendored [ooz](third_party/ooz) implementation.

The project is licensed under the GNU General Public License v3.0 or later. See [LICENSE](LICENSE) and [NOTICE](NOTICE).

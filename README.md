# PoE2 Mod Manager

A small Windows program that changes three things in Path of Exile 2, and in Path of Exile 1 as well:

| Mod | Effect |
| --- | --- |
| Camera zoom | Locks the game camera at a fixed zoom. 1.9x by default, 1.0x to 2.5x from the window. |
| Enemy health bars | Every monster shows its health bar. |
| Minimap reveal | The whole map is visible instead of only the part you walked past. |

It edits the game's own data files under `Bundles2`. No AutoHotkey, no .NET runtime and no other tool is needed.

## Path of Exile 1

The same three mods work on Path of Exile 1. Point the tool at the Path of Exile folder (it contains `Bundles2\_.index.bin`; the Steam default is `C:\Program Files (x86)\Steam\steamapps\common\Path of Exile`) with Browse... in the window, or pass `--game "C:\...\Path of Exile"` on the command line. The tool reads the game folder and picks the right files on its own: PoE1 has its own list of camera files, and its minimap reveal edits the shader source instead of replacing compiled shaders.

The extra mod ids in the table below are PoE2 patches. On PoE1 they are not tested.

## Install

Works on Windows 10 and 11, 64-bit, on Steam, Epic and standalone installs.

1. Download `poe2-mod-manager.zip` from the [Releases page](https://github.com/bberka/poe2-mod-manager/releases/latest).
2. Unzip the folder somewhere you can find it, for example `Documents\PoE2 Mod Manager`.
3. Close Path of Exile. The tool will not change the game while it is running.
4. Double-click `poe2-mod-manager.exe`.
5. If Windows says "Windows protected your PC", click More info and then Run anyway. The file is not code signed.
6. The window finds the game folder on its own when the game was installed through Steam. If it shows "No Path of Exile folder set", click Browse... and pick the game folder. It contains `Bundles2\_.index.bin`; the Steam default is `C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2` or `C:\Program Files (x86)\Steam\steamapps\common\Path of Exile`.
7. Tick the mods you want and set the camera zoom.
8. Click Apply mods and wait for the line that starts with "Applied -".
9. Start the game.

What is in the zip:

| File | Purpose |
| --- | --- |
| `poe2-mod-manager.exe` | The window and the command line. |
| `reapply.cmd` | Double-click after a game patch to put the mods back. |
| `README.txt` | These instructions in plain text. |
| `LICENSE`, `NOTICE` | License and third-party credits. |

## After a game update

A game patch replaces the files the tool changed, and the mods stop working. Any one of these puts them back:

- Open `poe2-mod-manager.exe` again. The option "After a game patch, re-apply everything automatically" is on by default. The window restores the mods once it sees the game folder was reset and the game is closed.
- Double-click `reapply.cmd`.
- Press Re-apply all in the window.

Re-apply uses the mods and zoom from your last Apply, not the current checkboxes or zoom control. Setting the zoom to 2.2 and not clicking Apply mods leaves the next re-apply at the old value.

## Install extra mods

The window lists the three main mods. Thirty more ids exist and are applied from the command line. To see them all:

```
poe2-mod-manager.exe --cli list-mods
```

Apply any set by listing the ids after `--mods`:

```
poe2-mod-manager.exe --cli apply --mods forcezoom,minimapreveal,monsterhpbar,nullfog,nullshadows --zoom 1.9
```

The extra ids are ports of the old patcher's toggles and have not been tested against the current game version. Apply them with the game closed and use Revert my edits if something looks wrong.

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

Press Revert my edits in the window, or run `poe2-mod-manager.exe --cli revert`. This restores the files this tool changed. To get a completely untouched game, delete the `Bundles2\poe2mm` folder and let Steam verify the game files (or let the game update).

## If something goes wrong

- "Windows protected your PC": click More info, then Run anyway.
- "Path of Exile 2 is running": close the game and click again.
- Nothing changed after Apply mods: read the log at the bottom of the window.
- The game does not start: press Revert my edits, then start the game again. If it still fails, verify the game files in Steam.

## Command line

```
poe2-mod-manager.exe --cli status
poe2-mod-manager.exe --cli apply [--mods a,b] [--zoom 1.9]
poe2-mod-manager.exe --cli reapply
poe2-mod-manager.exe --cli revert
poe2-mod-manager.exe --cli list-mods
poe2-mod-manager.exe --cli version
```

All commands accept `--game DIR` to point at a game folder other than the saved one.

## How it works

Each changed file is written into its own bundle under `Bundles2\poe2mm\`, the bundle is added to the list in `Bundles2\_.index.bin`, and the file record points at it. The original location of every changed file is stored in `%APPDATA%\poe2-mod-manager\states\`, which is what revert and re-apply use.

Bundles are read and written with the open-source Oodle codec in `third_party/ooz`. No `oo2core.dll` is shipped or loaded.

## Build from source

Requirements: Rust stable and the Visual Studio C++ build tools. The release build links the C runtime statically, so the exe needs no Visual C++ redistributable.

```
cargo build --release                 # classic Win32 window, also the CLI
cd ui-gpui
cargo build --release                 # GPUI window (the one shipped in releases)
```

Scripts in `scripts\`:

| Script | What it does |
| --- | --- |
| `package.ps1` | Builds the GPUI window and writes `dist\poe2-mod-manager.zip`. |
| `update.ps1` | `git pull`, rebuild, re-apply. `update.cmd` at the repo root calls it. |
| `update.ps1 -StatusOnly` | Shows what is applied. |
| `update.ps1 -Mods a,b -Zoom 1.9` | Applies a specific set instead of re-applying. |

`game_path.txt` in the repo root stores the game folder used by the update scripts.

## Credits and license

The patch definitions (camera zoom targets, monster HP stat lines, minimap shader replacements and the extra mods) come from the GgpXedit patcher.

Oodle compression uses the vendored [ooz](third_party/ooz) implementation.

The project is licensed under the GNU General Public License v3.0 or later. See [LICENSE](LICENSE) and [NOTICE](NOTICE).

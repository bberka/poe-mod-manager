# PoE2 Mod Manager

A fast, native Windows mod manager for Path of Exile 2 that edits the game's bundle index directly — no AutoHotkey, no .NET runtime, no external tools or DLLs.

Replaces the old GgpXedit/Assistance setup with a single ~2 MB executable that gives you exactly the three things that matter:

| Mod | What it does |
|---|---|
| **Force camera zoom** | Locks the player and boss cameras at a fixed zoom level (default **1.9x**, adjustable 1.0x–2.5x from the UI). |
| **Always show enemy HP bars** | Every monster shows its health bar (inserts `base_maximum_life = 1` / `base_maximum_energy_shield = 1` into `metadata/monsters/monster.ot`). |
| **Reveal minimap** | Reveals the entire minimap by swapping the precompiled minimap shaders (DX12 + Vulkan). |

## Auto-apply after game updates

PoE2 patches replace `Bundles2/_.index.bin`, which wipes custom edits. This tool keeps the mods enabled in `%APPDATA%\poe2-mod-manager\settings.json`, watches the index file while the window is open, detects when the game has reverted the mods, and re-applies them automatically the moment the game isn't running.

For the UI to re-apply while it's open, just leave it running. It checks the file's timestamp every 2 seconds and the applied state every 10 seconds.

## How it works

- Each modified file is written to its own tiny bundle under `Bundles2/poe2mm/`, appended to the bundle list in `Bundles2/_.index.bin`, and the file's record is redirected there.
- Original locations are remembered in `%APPDATA%\poe2-mod-manager\states\<hash>.json` so edits can be toggled off or reverted cleanly.
- Status is detected by reading the actual file bytes, so it always reflects the truth on disk — including edits made by the old tool.
- Bundles are read/written with an Oodle implementation vendored in `third_party/ooz` (compiled into the binary via `cc`). No proprietary `oo2core.dll` is shipped or loaded.

## Install

1. Download `poe2-mod-manager.exe` from the [latest release](https://github.com/bberka/poe2-mod-manager/releases) or build from source.
2. Run it. The game folder is auto-detected from Steam (or use **Browse…**).
3. Tick the mods you want, pick a zoom, press **Apply mods**. Close the game first if it's running.
4. Leave *"Re-apply automatically after the game updates"* checked to survive patches.

## Command line

```
poe2-mod-manager                       # open the window
poe2-mod-manager --cli status  [--game DIR]
poe2-mod-manager --cli apply   [--game DIR] [--mods forcezoom,monsterhpbar,minimapreveal] [--zoom 1.9]
poe2-mod-manager --cli revert  [--game DIR]
poe2-mod-manager --cli version         # query the PoE2 patch server for the current version
```

## Build

Requirements: Rust (stable, MSVC toolchain on Windows) and the Visual Studio C++ build tools (for the vendored Oozle codec).

```sh
cargo build --release
```

The binary is at `target/release/poe2-mod-manager.exe`.

## Reverting / restoring

- **Revert my edits** (or `--cli revert`) restores the files this tool changed to their original records. Edits made by other tools (the old GgpXedit patcher) are left untouched.
- To get back to a completely vanilla game, delete `Bundles2/poe2mm/` and `Bundles2/_.index.bin`, then let Steam verify files (or run the game's update).

## Notes

- The game must be closed while applying or reverting.
- Works on Steam, Epic and standalone installs (auto-detect looks at the Steam registry/library folders and common defaults; otherwise pick the folder containing `Bundles2\_.index.bin`).
- Only the three mods listed above are implemented — the old app's 35 other toggles, trade bot, gamepad, and overlay are intentionally left out.

## Credits and license

- The three patch definitions (camera zoom targets, monster HP stat lines, minimap shader replacements) are based on the GgpXedit patcher logic: camera-zoom `.ot` targets, `monster.ot` stat injection, and the precompiled minimap shader blob hashes.
- Oodle decompression/compression uses the vendored open-source [ooz](third_party/ooz) implementation (GPLv3).
- This project is licensed under the **GNU General Public License v3.0 or later** — see [LICENSE](LICENSE).

PoE2 Mod Manager
================

What it does
  Changes three things in Path of Exile 2:
    - camera zoom (1.9x by default, 1.0x to 2.5x from the window)
    - enemy health bars always visible
    - full minimap

Before you start
  Close Path of Exile 2. The tool will not change the game while it is running.

First time
  1. Unzip this folder anywhere you like, for example Documents\PoE2 Mod Manager.
  2. Double-click poe2-mod-manager.exe.
  3. Steam installs are found on their own. If the window says "Path of Exile 2
     not found", click Browse... and pick the folder that contains Bundles2
     (usually C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2).
  4. Tick the mods you want and set the camera zoom.
  5. Click Apply mods and wait for "Applied - N file(s) changed".
  6. Start the game.

  If Windows says "Windows protected your PC", click More info and then Run
  anyway. The file is not code signed.

After a game update
  A patch puts the game files back. Any one of these puts the mods back:
    - Open poe2-mod-manager.exe again. With "After a game patch, re-apply
      everything automatically" ticked, the window applies them on its own.
    - Double-click reapply.cmd.
    - Press "Re-apply all" in the window.

  Re-apply uses the mods and zoom from your last Apply, not the current
  checkboxes or zoom.

Undo
  Click "Revert my edits" in the window, or run:
    poe2-mod-manager.exe --cli revert

If something goes wrong
  "Path of Exile 2 is running": close the game and try again.
  Nothing changed after Apply mods: read the log at the bottom of the window.
  The game will not start: click "Revert my edits" and start the game again.
  If it still fails, verify the game files in Steam.

Command line (optional)
  poe2-mod-manager.exe --cli status
  poe2-mod-manager.exe --cli apply
  poe2-mod-manager.exe --cli reapply
  poe2-mod-manager.exe --cli revert
  poe2-mod-manager.exe --cli list-mods

Source code, license (GPL-3.0) and issues:
  https://github.com/bberka/poe2-mod-manager

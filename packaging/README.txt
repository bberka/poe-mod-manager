Path of Exile Mod Manager
=========================

What it does
  Supports Path of Exile and Path of Exile 2.
    - camera zoom (1.9x by default, 1.0x to 2.5x from the window)
    - enemy health bars always visible
    - full minimap

Before you start
  Close the game before applying mods.

First time
  1. Unzip this folder anywhere you like, for example Documents\Path of Exile Mod Manager.
  2. Double-click poe-mod-manager.exe.
  3. Click Browse... to select the game you want to change. Pick the folder
     that contains Bundles2. Steam normally puts it in
     C:\Program Files (x86)\Steam\steamapps\common\Path of Exile
     or C:\Program Files (x86)\Steam\steamapps\common\Path of Exile 2.
  4. Tick the mods you want and set the camera zoom.
  5. Click Apply mods and wait for "Applied - N file(s) changed".
  6. Start the game.

  If Windows says "Windows protected your PC", click More info and then Run
  anyway. The file is not code signed.

App updates
  Auto-update checks GitHub when you open the app and installs a verified
  update when you close it. Restart to update installs it and reopens the
  window. Use Auto-update off and Check for updates for manual control.
  Keep poe-mod-manager.exe in a folder you can write to.

After a game update
  A patch puts the game files back. Any one of these puts the mods back:
    - Open poe-mod-manager.exe again. With "After a game patch, re-apply
      everything automatically" ticked, the window applies them on its own.
    - Double-click reapply.cmd.
    - Press "Re-apply all" in the window.

  Re-apply uses the mods and zoom from your last Apply, not the current
  checkboxes or zoom.

Max Performance
  Preview lists the changes for the selected game. Close the game and choose
  Apply preset to lower graphics settings and mute game audio, keeping loot
  filter volume. Restore settings undoes the preset while keeping later edits.

Switch games
  Click Path of Exile or Path of Exile 2 at the top. Each game remembers its
  own folder, zoom, mods, and auto re-apply setting. Find game and Browse
  target the selected game. CLI commands accept --game poe1 or --game poe2.

Undo
  Click "Revert my edits" in the window, or run:
    poe-mod-manager.exe --cli revert

If something goes wrong
  "Path of Exile is running": close the game and try again.
  Nothing changed after Apply mods: read the log at the bottom of the window.
  The game will not start: click "Revert my edits" and start the game again.
  If it still fails, verify the game files in Steam.

Command line (optional)
  poe-mod-manager.exe --cli status
  poe-mod-manager.exe --cli apply
  poe-mod-manager.exe --cli reapply
  poe-mod-manager.exe --cli revert
  poe-mod-manager.exe --cli list-mods

Source code, license (GPL-3.0) and issues:
  https://github.com/bberka/poe-mod-manager

@echo off
rem Re-apply the last applied mods and zoom after a game patch.
powershell -NoProfile -ExecutionPolicy Bypass -Command "& '%~dp0poe2-mod-manager.exe' --cli reapply 2>&1 | ForEach-Object { Write-Host $_ }"
echo.
pause

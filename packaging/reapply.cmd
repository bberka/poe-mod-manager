@echo off
rem Re-apply the last applied mods and zoom after a Path of Exile 2 patch.
powershell -NoProfile -ExecutionPolicy Bypass -Command "& '%~dp0poe2-mod-manager.exe' --cli reapply 2>&1 | ForEach-Object { Write-Host $_ }"
echo.
pause

@echo off
rem Re-apply the last applied mods and zoom after a game patch.
setlocal
set "POE_MANAGER_EXE=%~dp0poe-mod-manager.exe"
powershell -NoProfile -Command "& $env:POE_MANAGER_EXE --cli reapply 2>&1 | ForEach-Object { Write-Host $_ }; exit $LASTEXITCODE"
set "POE_MANAGER_EXIT=%ERRORLEVEL%"
echo.
pause
exit /b %POE_MANAGER_EXIT%

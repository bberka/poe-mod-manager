@echo off
rem Pull, rebuild, re-apply everything after a game patch.
rem   update.cmd                 -> reapply all (last applied mods + zoom)
rem   update.cmd zoom,minimap    -> apply only these mods
setlocal
if "%~1"=="" (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\update.ps1"
) else (
  powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\update.ps1" -Mods "%~1" -Zoom "%~2"
)
exit /b %ERRORLEVEL%

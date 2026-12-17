@echo off
rem Pull, rebuild, re-apply. Usage: update.cmd [mods] [zoom]
setlocal
set MODS=%~1
if "%MODS%"=="" set MODS=forcezoom,minimapreveal
set ZOOM=%~2
if "%ZOOM%"=="" set ZOOM=1.9
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\update.ps1" -Mods "%MODS%" -Zoom "%ZOOM%"
exit /b %ERRORLEVEL%

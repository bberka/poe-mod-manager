<#
.SYNOPSIS
    Pull, rebuild, and re-apply Path of Exile Mod Manager mods after a game update.

.DESCRIPTION
    Runs from a repo checkout:
      1. git pull
      2. cargo build --release (Windows app and CLI)
      3. re-apply the wanted mods to the game folder (from game_path.txt, or -GameDir)

    The game must be closed (the app refuses to patch while it is running).
    game_path.txt lives in the repo root and is updated when -GameDir is given.

.PARAMETER GameDir
    Path to the Path of Exile or Path of Exile 2 install. Defaults to the entry
    in game_path.txt, then the app's saved game or an auto-detected install.

.PARAMETER Mods
    Comma separated mod ids. Default: zoom + minimap reveal.

.PARAMETER Zoom
    Camera zoom factor (1.0 - 2.5). Default 1.9.

.PARAMETER SkipPull     Do not run git pull.
.PARAMETER SkipBuild    Do not rebuild.
.PARAMETER StatusOnly   Only show the current applied status.
#>
param(
    [string]$GameDir = "",
    # empty = re-apply everything that was applied before the game patch
    [string]$Mods = "",
    [string]$Zoom = "",
    [switch]$SkipPull,
    [switch]$SkipBuild,
    [switch]$StatusOnly
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$pathFile = Join-Path $repo "game_path.txt"

function Read-GamePath {
    if (-not (Test-Path -LiteralPath $pathFile)) { return $null }
    # @() is required: a single result would otherwise be a bare string and
    # $lines[0] would index its first character ("C").
    $lines = @(Get-Content -LiteralPath $pathFile | ForEach-Object { $_.Trim() } |
        Where-Object { $_ -and -not $_.StartsWith("#") })
    if ($lines.Count -gt 0) { return [string]$lines[0] }
    return $null
}

if (-not $GameDir) { $GameDir = Read-GamePath }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo "target" }

if (-not $SkipPull) {
    Write-Host "`n== git pull" -ForegroundColor Cyan
    Push-Location -LiteralPath $repo
    try { git pull --ff-only; if ($LASTEXITCODE -ne 0) { throw "git pull failed" } } finally { Pop-Location }
}

if (-not $SkipBuild) {
    Write-Host "`n== cargo build --release (GPUI app, also the CLI)" -ForegroundColor Cyan
    Push-Location -LiteralPath (Join-Path $repo "ui-gpui")
    try { cargo build --locked --release --target-dir $target; if ($LASTEXITCODE -ne 0) { throw "Build failed" } } finally { Pop-Location }
}

$exe = Join-Path $target "release\poe-mod-manager.exe"
if (-not (Test-Path -LiteralPath $exe)) { throw "poe-mod-manager.exe not found (build failed?)" }

# save the game path for next time (literal write; never interprets brackets/spaces)
if ($GameDir) {
    $resolved = $GameDir
    try { $resolved = (Resolve-Path -LiteralPath $GameDir).Path } catch { }
    $text = "# Path of Exile Mod Manager - game install path.`r`n" +
            "# Written/updated by scripts\update.ps1. One line, absolute path.`r`n" +
            $resolved + "`r`n"
    [System.IO.File]::WriteAllText($pathFile, $text, [System.Text.Encoding]::ASCII)
    Write-Host "game path saved: $pathFile"
}

$common = @()
if ($GameDir) { $common = @("--game", $GameDir) }

if ($StatusOnly) {
    Write-Host "`n== status" -ForegroundColor Cyan
    & $exe --cli status @common 2>&1 | ForEach-Object { Write-Host $_ }
    exit $LASTEXITCODE
}

if ($Mods) {
    # explicit mods given: a normal apply
    $applyArgs = @("--cli", "apply", "--mods", $Mods)
    if ($Zoom) { $applyArgs += @("--zoom", $Zoom) }
    Write-Host "`n== apply $Mods (zoom $Zoom)" -ForegroundColor Cyan
    & $exe @applyArgs @common 2>&1 | ForEach-Object { Write-Host $_ }
    $code = $LASTEXITCODE
} else {
    # no explicit mods: re-apply everything that was applied before the patch
    Write-Host "`n== reapply (all mods + last zoom)" -ForegroundColor Cyan
    & $exe --cli reapply @common 2>&1 | ForEach-Object { Write-Host $_ }
    $code = $LASTEXITCODE
}

Write-Host "`n== status" -ForegroundColor Cyan
& $exe --cli status @common 2>&1 | ForEach-Object { Write-Host $_ }
if ($LASTEXITCODE -ne 0) { $code = $LASTEXITCODE }

exit $code


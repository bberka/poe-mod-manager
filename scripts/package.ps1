<#
.SYNOPSIS
    Build and package the Windows app.
.DESCRIPTION
    Writes dist\poe-mod-manager.zip and the standalone dist\poe-mod-manager.exe.
.PARAMETER SkipBuild
    Package the existing release binary without rebuilding.
#>
param([switch]$SkipBuild)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $repo "dist"
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo "target" }

if (-not $SkipBuild) {
    Push-Location -LiteralPath (Join-Path $repo "ui-gpui")
    try {
        cargo build --locked --release --target-dir $target
        if ($LASTEXITCODE -ne 0) { throw "Build failed" }
    } finally { Pop-Location }
}

$exe = Join-Path $target "release\poe-mod-manager.exe"
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "Missing build output: $exe" }

New-Item -ItemType Directory -Path $dist -Force | Out-Null
$publishedExe = Join-Path $dist "poe-mod-manager.exe"
Copy-Item -LiteralPath $exe -Destination $publishedExe -Force
$files = @(
    $publishedExe
    (Join-Path $repo "packaging\reapply.cmd")
    (Join-Path $repo "packaging\README.txt")
    (Join-Path $repo "LICENSE")
    (Join-Path $repo "NOTICE")
)
Compress-Archive -LiteralPath $files -DestinationPath (Join-Path $dist "poe-mod-manager.zip") -Force
Get-ChildItem -LiteralPath $dist -Filter 'poe-mod-manager.*' | Select-Object Name, Length

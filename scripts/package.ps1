<#
.SYNOPSIS
    Build both executables and assemble the release zip.

.DESCRIPTION
    Produces dist\poe2-mod-manager.zip with:
      poe2-mod-manager.exe   the window app (also the CLI)
      reapply.cmd            double-click to re-apply after a game patch
      README.txt             plain instructions
      LICENSE, NOTICE        license and third-party credits

    The executable links the C runtime statically (.cargo\config.toml), so no
    Visual C++ redistributable is needed on the target machine.

.PARAMETER SkipBuild
    Package the existing release binary without rebuilding.
#>
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $repo "dist"
$stage = Join-Path $dist "stage"

if (-not $SkipBuild) {
    Write-Host "== cargo build (GPUI window app, also the CLI)" -ForegroundColor Cyan
    Push-Location -LiteralPath (Join-Path $repo "ui-gpui")
    try { cargo build --release } finally { Pop-Location }
}

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo "target" }
$gpui = Join-Path $target "release\poe2-mod-manager-gpui.exe"
if (-not (Test-Path -LiteralPath $gpui)) { throw "missing build output: $gpui" }

if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage | Out-Null

# The GPUI window is the app people double-click; it also handles --cli.
Copy-Item -LiteralPath $gpui -Destination (Join-Path $stage "poe2-mod-manager.exe")
Copy-Item -LiteralPath (Join-Path $repo "packaging\reapply.cmd") -Destination $stage
Copy-Item -LiteralPath (Join-Path $repo "packaging\README.txt") -Destination $stage
Copy-Item -LiteralPath (Join-Path $repo "LICENSE") -Destination $stage
Copy-Item -LiteralPath (Join-Path $repo "NOTICE") -Destination $stage

$zip = Join-Path $dist "poe2-mod-manager.zip"
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip
Remove-Item -LiteralPath $stage -Recurse -Force

Write-Host "`nzip: $zip ($([math]::Round((Get-Item -LiteralPath $zip).Length / 1MB, 1)) MB)"
Get-ChildItem -LiteralPath $dist | Select-Object Name, Length

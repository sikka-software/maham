# Builds the Windows release artifacts:
#   - a portable zip with maham.exe
#   - an NSIS installer built by cargo-packager
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
#   powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1 -SkipBuild -SkipInstaller

param(
    [switch]$SkipBuild,
    [switch]$SkipInstaller
)

$ErrorActionPreference = "Stop"

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
Set-Location $root

# Keep local build paths out of the shipped binary and statically link the CRT.
# RUSTFLAGS overrides the target rustflags in .cargo/config.toml, so repeat it.
$env:RUSTFLAGS = @(
    "-C", "target-feature=+crt-static",
    "--remap-path-prefix=$env:USERPROFILE=/home/user",
    "--remap-path-prefix=$root=/maham"
) -join " "

if (-not $SkipBuild) {
    Write-Host "Building release binary..."
    & cargo build --release -p maham-desktop
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}

# Sign the executable before it goes into the portable zip and installer.
# sign-windows.ps1 is a no-op with a warning when no certificate is configured.
& (Join-Path $PSScriptRoot "sign-windows.ps1") (Join-Path $root "target\release\maham.exe")

$metadataJson = & cargo metadata --no-deps --format-version 1
if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed" }

$metadata = $metadataJson | ConvertFrom-Json
$package = $metadata.packages | Where-Object { $_.name -eq "maham-desktop" }
if (-not $package) { throw "Could not find maham-desktop in cargo metadata" }
$version = $package.version

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null

$stage = Join-Path $dist "maham-$version-windows-x86_64"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item (Join-Path $root "target\release\maham.exe") $stage
Copy-Item (Join-Path $root "LICENSE") $stage
Copy-Item (Join-Path $root "README.md") $stage

$zip = Join-Path $dist "maham-$version-windows-x86_64-portable.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip
Remove-Item -Recurse -Force $stage

Write-Host "Portable build: $zip"

if (-not $SkipInstaller) {
    Push-Location (Join-Path $root "apps\desktop")
    try {
        Write-Host "Building NSIS installer..."
        & cargo packager --release --formats nsis --out-dir $dist
        if ($LASTEXITCODE -ne 0) { throw "cargo packager failed" }

        $installer = Get-ChildItem $dist -Filter "maham_*_x64-setup.exe" |
            Sort-Object LastWriteTime -Descending |
            Select-Object -First 1
        if ($installer) {
            & (Join-Path $PSScriptRoot "sign-windows.ps1") $installer.FullName
        }
    }
    finally {
        Pop-Location
        Remove-Item -Recurse -Force (Join-Path $dist ".cargo-packager") -ErrorAction SilentlyContinue
    }
}

Write-Host ""
Write-Host "Artifacts in $dist :"
Get-ChildItem $dist | Select-Object Name, @{ Name = "MB"; Expression = { [Math]::Round($_.Length / 1MB, 2) } }

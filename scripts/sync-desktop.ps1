param(
  [switch]$SkipBuild,
  [switch]$StopRunning
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
# Cargo may be configured to build into a shared target dir (CARGO_TARGET_DIR,
# e.g. C:\Sikka\.build\kutul\target). Ask cargo where the artifacts really are,
# otherwise we would copy a stale exe left in <root>\target\release.
$targetDir = $null
if ($env:CARGO_TARGET_DIR) {
  $targetDir = $env:CARGO_TARGET_DIR
} else {
  try {
    Push-Location $root
    $meta = & cargo metadata --format-version 1 --no-deps 2>$null | ConvertFrom-Json
    if ($LASTEXITCODE -eq 0 -and $meta.target_directory) { $targetDir = $meta.target_directory }
  } catch {
  } finally {
    Pop-Location
  }
}
if (-not $targetDir) { $targetDir = Join-Path $root "target" }
$source = Join-Path $targetDir "release\maham.exe"
$installDir = Join-Path $env:LOCALAPPDATA "Programs\Maham"
$target = Join-Path $installDir "maham.exe"

if (-not (Test-Path -LiteralPath $installDir)) {
  throw "Maham is not installed at $installDir."
}

$running = @(Get-Process -Name "maham" -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
  if (-not $StopRunning) {
    throw "Maham is running. Close it and run this script again, or pass -StopRunning."
  }
  $running | Stop-Process -Force
  $deadline = (Get-Date).AddSeconds(5)
  while ((Get-Process -Name "maham" -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 150
  }
  if (Get-Process -Name "maham" -ErrorAction SilentlyContinue) {
    throw "Maham did not exit in time."
  }
}

if (-not $SkipBuild) {
  Push-Location $root
  try {
    cargo build --release -p maham-desktop
    if ($LASTEXITCODE -ne 0) {
      throw "cargo build --release -p maham-desktop failed with exit code $LASTEXITCODE."
    }
  }
  finally {
    Pop-Location
  }
}

if (-not (Test-Path -LiteralPath $source)) {
  throw "Release binary not found at $source."
}

try {
  Copy-Item -LiteralPath $source -Destination $target -Force -ErrorAction Stop
} catch {
  Write-Output "Direct copy to the install folder was denied; installing with elevation..."
  $escape = { param($value) $value -replace "'", "''" }
  $helper = Join-Path $env:TEMP "maham-sync-install-$PID.ps1"
  @"
`$ErrorActionPreference = 'Stop'
Copy-Item -LiteralPath '$(& $escape $source)' -Destination '$(& $escape $target)' -Force
"@ | Set-Content -LiteralPath $helper -Encoding UTF8
  try {
    $installer = Start-Process powershell.exe -Verb RunAs -Wait -PassThru -WindowStyle Hidden -ArgumentList @(
      '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$helper`""
    )
    if ($installer.ExitCode -ne 0) {
      throw "Elevated install failed with exit code $($installer.ExitCode)."
    }
  }
  finally {
    Remove-Item -LiteralPath $helper -Force -ErrorAction SilentlyContinue
  }
}

$sourceHash = (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
$targetHash = (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash
if ($sourceHash -ne $targetHash) {
  throw "Installed maham.exe does not match the release build (hash mismatch)."
}

$info = Get-Item -LiteralPath $target
Write-Output "Updated installed Maham: $($info.FullName) ($($info.Length) bytes, $($info.LastWriteTime))"
Write-Output "SHA256 $targetHash"

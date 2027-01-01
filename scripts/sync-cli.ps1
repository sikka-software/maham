param(
  [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$source = Join-Path $root "target\release\maham-cli.exe"
$installDir = Join-Path $env:LOCALAPPDATA "Programs\Maham"
$target = Join-Path $installDir "maham-cli.exe"

if (-not (Test-Path -LiteralPath $installDir)) {
  New-Item -ItemType Directory -Path $installDir -Force | Out-Null
}

if (-not $SkipBuild) {
  Push-Location $root
  try {
    cargo build --release -p maham-cli
    if ($LASTEXITCODE -ne 0) {
      throw "cargo build --release -p maham-cli failed with exit code $LASTEXITCODE."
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
  $helper = Join-Path $env:TEMP "maham-sync-cli-$PID.ps1"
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
  throw "Installed maham-cli.exe does not match the release build (hash mismatch)."
}

$info = Get-Item -LiteralPath $target
Write-Output "Updated installed Maham CLI: $($info.FullName) ($($info.Length) bytes, $($info.LastWriteTime))"
Write-Output "SHA256 $targetHash"

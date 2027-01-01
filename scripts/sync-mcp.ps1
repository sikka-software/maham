param(
  [switch]$SkipBuild,
  [switch]$StopRunning
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$source = Join-Path $root "target\release\maham-mcp.exe"
$installDir = Join-Path $env:LOCALAPPDATA "Programs\Maham"
$target = Join-Path $installDir "maham-mcp.exe"

if (-not (Test-Path -LiteralPath $installDir)) {
  New-Item -ItemType Directory -Path $installDir -Force | Out-Null
}

$running = @(Get-Process -Name "maham-mcp" -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
  if (-not $StopRunning) {
    throw "maham-mcp is running in another process (often an agent MCP session). Close it and run this script again, or pass -StopRunning. Running sessions must be restarted after an update."
  }
  $running | Stop-Process -Force
  $deadline = (Get-Date).AddSeconds(5)
  while ((Get-Process -Name "maham-mcp" -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
    Start-Sleep -Milliseconds 150
  }
  if (Get-Process -Name "maham-mcp" -ErrorAction SilentlyContinue) {
    throw "maham-mcp did not exit in time."
  }
}

if (-not $SkipBuild) {
  Push-Location $root
  try {
    cargo build --release -p maham-mcp
    if ($LASTEXITCODE -ne 0) {
      throw "cargo build --release -p maham-mcp failed with exit code $LASTEXITCODE."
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
  $helper = Join-Path $env:TEMP "maham-sync-mcp-$PID.ps1"
  $previous = Join-Path $installDir "maham-mcp.old-$(([DateTimeOffset]::UtcNow).ToUnixTimeMilliseconds()).exe"
  @"
`$ErrorActionPreference = 'Stop'
try {
  Copy-Item -LiteralPath '$(& $escape $source)' -Destination '$(& $escape $target)' -Force
} catch {
  Get-ChildItem -LiteralPath '$(& $escape $installDir)' -Filter 'maham-mcp.old-*.exe' -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-Item -LiteralPath `$_.FullName -Force -ErrorAction SilentlyContinue
  }
  Move-Item -LiteralPath '$(& $escape $target)' -Destination '$(& $escape $previous)' -Force
  Copy-Item -LiteralPath '$(& $escape $source)' -Destination '$(& $escape $target)' -Force
}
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
  throw "Installed maham-mcp.exe does not match the release build (hash mismatch)."
}

$info = Get-Item -LiteralPath $target
Write-Output "Updated installed Maham MCP: $($info.FullName) ($($info.Length) bytes, $($info.LastWriteTime))"
Write-Output "SHA256 $targetHash"

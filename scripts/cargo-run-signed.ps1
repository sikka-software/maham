# Signs the desktop binary before launching it.
#
# Cargo uses cargo-run-signed.cmd, which forwards arguments without PowerShell
# parameter binding. This script is kept for direct invocation.
#
# Enable it with:
#   $env:MAHAM_SIGN_WINDOWS = "1"
# and configure one of the certificate options used by sign-windows.ps1.
#
# Test binaries and examples are executed without signing. When signing is
# not enabled this is a transparent pass-through runner.

param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]] $Rest
)

$ErrorActionPreference = "Stop"

if (-not $Rest -or $Rest.Count -eq 0) {
    throw "Expected the executable path from cargo."
}

$exe = $Rest[0]
if (-not [IO.Path]::IsPathRooted($exe)) {
    $exe = Join-Path (Get-Location).Path $exe
}
$appArguments = @()
if ($Rest.Count -gt 1) {
    $appArguments = $Rest[1..($Rest.Count - 1)]
}

$signingConfigured =
    $env:MAHAM_SIGN_WINDOWS -eq "1" -or
    $env:MAHAM_SIGN_PFX -or
    $env:MAHAM_SIGN_PFX_BASE64 -or
    $env:MAHAM_SIGN_CERT_THUMBPRINT -or
    $env:MAHAM_TRUSTED_SIGNING_DLIB

if ($signingConfigured -and [IO.Path]::GetFileName($exe) -ieq "maham.exe") {
    try {
        & (Join-Path $PSScriptRoot "sign-windows.ps1") $exe
    }
    catch {
        Write-Warning "Could not sign $exe`: $_"
    }
}

& $exe @appArguments
exit $LASTEXITCODE

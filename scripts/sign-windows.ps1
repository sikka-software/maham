# Signs one or more Windows files with a trusted code-signing certificate.
#
# Supported configurations (first match wins):
#   MAHAM_SIGN_PFX                    path to a .pfx file
#   MAHAM_SIGN_PFX_BASE64             base64-encoded .pfx (used by CI)
#   MAHAM_SIGN_PFX_PASSWORD           password for the .pfx
#   MAHAM_SIGN_CERT_THUMBPRINT        thumbprint in Cert:\CurrentUser\My
#   MAHAM_TRUSTED_SIGNING_DLIB        Azure Trusted Signing dlib
#   MAHAM_TRUSTED_SIGNING_METADATA    Azure Trusted Signing metadata JSON
#
# A self-signed certificate is NOT sufficient for Controlled folder access:
# Windows still blocks the app even when the certificate is trusted locally.
# Use a CA-issued certificate, Azure Trusted Signing, or SignPath.

param(
    [Parameter(Mandatory = $true, ValueFromRemainingArguments = $true)]
    [string[]] $Files
)

$ErrorActionPreference = "Stop"

function Find-SignTool {
    $cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    if (Test-Path $kits) {
        $found = Get-ChildItem $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\x64\\' } |
            Sort-Object FullName -Descending |
            Select-Object -First 1
        if ($found) { return $found.FullName }
    }
    throw "signtool.exe was not found. Install the Windows SDK."
}

$signtool = Find-SignTool
$pfx = $env:MAHAM_SIGN_PFX
$password = $env:MAHAM_SIGN_PFX_PASSWORD
$thumbprint = $env:MAHAM_SIGN_CERT_THUMBPRINT
$dlib = $env:MAHAM_TRUSTED_SIGNING_DLIB
$metadata = $env:MAHAM_TRUSTED_SIGNING_METADATA
$temporaryPfx = $null

if (-not $pfx -and $env:MAHAM_SIGN_PFX_BASE64) {
    $temporaryPfx = Join-Path $env:TEMP "maham-signing-$PID.pfx"
    [IO.File]::WriteAllBytes(
        $temporaryPfx,
        [Convert]::FromBase64String($env:MAHAM_SIGN_PFX_BASE64)
    )
    $pfx = $temporaryPfx
}

try {
    $arguments = @("sign", "/fd", "SHA256")
    if ($pfx) {
        $arguments += @("/f", $pfx)
        if ($password) { $arguments += @("/p", $password) }
        $timestamp = "http://timestamp.digicert.com"
    }
    elseif ($thumbprint) {
        $arguments += @("/sha1", $thumbprint)
        $timestamp = "http://timestamp.digicert.com"
    }
    elseif ($dlib -and $metadata) {
        $arguments += @("/dlib", $dlib, "/dmdf", $metadata)
        $timestamp = "http://timestamp.acs.microsoft.com"
    }
    else {
        Write-Warning "No code-signing certificate configured; leaving files unsigned."
        exit 0
    }

    $arguments += @("/tr", $timestamp, "/td", "SHA256")
    $arguments += $Files
    & $signtool @arguments
    if ($LASTEXITCODE -ne 0) {
        throw "signtool failed with exit code $LASTEXITCODE"
    }
}
finally {
    if ($temporaryPfx -and (Test-Path $temporaryPfx)) {
        Remove-Item $temporaryPfx -Force
    }
}

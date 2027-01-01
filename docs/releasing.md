# Releasing Maham

Maham ships as a native desktop binary for Windows, macOS, and Linux. Releases
are built by [cargo-packager](https://github.com/crabnebula-dev/cargo-packager)
and published as GitHub release assets by the `Release` workflow.

## Artifacts

| Platform | Artifact | Installer |
| --- | --- | --- |
| Windows | `maham-<version>-windows-x86_64-portable.zip` | `maham_<version>_x64-setup.exe` (NSIS) |
| macOS | `Maham_<version>_universal.dmg` (Apple silicon + Intel) | `.dmg` |
| Linux | `maham-<version>-linux-x86_64.tar.gz` | `maham_<version>_amd64.deb` |

The Windows executable is linked against the static C runtime, so it runs on a
clean Windows install without the Visual C++ Redistributable.

The packaging scripts also remap `$HOME` and the repository root out of the
binary and strip symbols, so release files do not embed the builder's username
or folder layout.

## Local builds

### Windows

```powershell
powershell -ExecutionPolicy Bypass -File scripts/package-windows.ps1
```

This runs `cargo build --release -p maham-desktop`, writes the portable zip, and
then builds the NSIS installer. Pass `-SkipBuild` to reuse an existing release
binary, or `-SkipInstaller` for the portable zip only.

For day-to-day testing, the installed app at
`%LOCALAPPDATA%\Programs\Maham\maham.exe` is the binary the Start menu and
desktop shortcuts launch. Refresh it after any desktop change with:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/sync-desktop.ps1
```

It builds the release desktop binary, replaces the installed `maham.exe`, and
checks that both hashes match. Pass `-StopRunning` to close a running Maham
first, or `-SkipBuild` to reinstall the existing release binary. If a restricted
shell cannot write directly to the install folder, the script retries the copy
in an elevated PowerShell process and still verifies the installed hash before
reporting success. `scripts/sync-mcp.ps1` (and `scripts/sync-cli.ps1` for the
terminal CLI) use the same install path; the MCP script retires a locked
running executable so active agent sessions keep working while new sessions
pick up the new binary.

The running build's version is shown in the title bar (for example `v0.8.0`)
and in Settings → About; Windows file properties carry the same product version.

cargo-packager downloads NSIS 3.09 into its cache the first time.

### macOS

Must run on macOS:

```bash
./scripts/package-macos.sh
```

The script builds `aarch64-apple-darwin` and `x86_64-apple-darwin`, merges them
with `lipo` into a universal binary, and produces the `.app` and `.dmg`.

Without a Developer ID the app is unsigned and Gatekeeper will block it on other
machines. See [Signing](#signing).

### Linux

```bash
./scripts/package-linux.sh
```

This produces a `.deb` and a portable `.tar.gz`.

## Version bump

The version lives in one place, `[workspace.package]` in the root `Cargo.toml`:

1. Change `version = "0.1.0"` to the new version.
2. Run `cargo check --workspace` so `Cargo.lock` picks up the new version.
3. Commit and push.
4. Tag the release with the same version and push the tag:

```bash
git tag v0.1.0
git push origin v0.1.0
```

Pushing a `v*` tag runs the `Release` workflow. It builds all three platforms,
attaches the artifacts to a new GitHub release, and generates release notes from
the commits since the previous tag.

Running the workflow manually (`workflow_dispatch`) builds and uploads CI
artifacts but does not create a release.

## Signing

Unsigned builds work, but users see warnings:

- Windows SmartScreen shows "Windows protected your PC".
- macOS Gatekeeper refuses to open an app from an unidentified developer.

Signing is optional and needs paid certificates. Do it once you have them.

### Windows

Windows SmartScreen warns about unsigned builds. Windows Defender **Controlled
folder access** goes further and blocks unsigned apps from writing to protected
folders (including the whole drive when `C:\` is in the protected folders list).
A self-signed certificate is not enough — even after trusting it in the
current user's `TrustedPublisher` and `Root` stores, Controlled folder access
still rejects the writes. Use a certificate identity that Windows/Defender
trusts: a CA-issued OV/EV certificate, Azure Trusted Signing, SignPath, or the
Microsoft Store.

`scripts/sign-windows.ps1` supports three certificate sources:

| Variables | Source |
| --- | --- |
| `MAHAM_SIGN_PFX`, `MAHAM_SIGN_PFX_PASSWORD` | local `.pfx` file |
| `MAHAM_SIGN_PFX_BASE64`, `MAHAM_SIGN_PFX_PASSWORD` | base64 `.pfx` for CI |
| `MAHAM_SIGN_CERT_THUMBPRINT` | certificate in `Cert:\CurrentUser\My` |
| `MAHAM_TRUSTED_SIGNING_DLIB`, `MAHAM_TRUSTED_SIGNING_METADATA` | Azure Trusted Signing |

`scripts/package-windows.ps1` signs `maham.exe` before packaging and the NSIS
installer afterwards. With no certificate configured it prints a warning and
continues.

#### Signing local development builds

The Cargo runner in `.cargo/config.toml` calls
`scripts/cargo-run-signed.cmd`, which signs `target\debug\maham.exe` before
launching it. The batch shim resolves the repository root through Cargo's
`MAHAM_ROOT` environment variable, so it works whether cargo is invoked from
the workspace root or from a member directory. It forwards application
arguments with `%*` so flags such as `--out` are not mistaken for PowerShell
parameters. Enable signing once the certificate environment is set:

```powershell
$env:MAHAM_SIGN_WINDOWS = "1"
$env:MAHAM_SIGN_PFX = "C:\keys\maham-codesign.pfx"
$env:MAHAM_SIGN_PFX_PASSWORD = "..."
cargo run -p maham-desktop
```

For Azure Trusted Signing, install the Trusted Signing dlib and metadata file,
sign in with `az login`, then:

```powershell
$env:MAHAM_SIGN_WINDOWS = "1"
$env:MAHAM_TRUSTED_SIGNING_DLIB = "C:\tools\Azure.CodeSigning.Dlib.dll"
$env:MAHAM_TRUSTED_SIGNING_METADATA = "C:\keys\maham-trusted-signing.json"
cargo run -p maham-desktop
```

Without a trusted certificate, Controlled folder access remains a Windows
policy that no application can legitimately override. The supported local
workarounds are to allow the exact `maham.exe` in Controlled folder access, to
remove the broad protected-folder entry, or to run a signed build.

In GitHub Actions, add the PFX as repository secrets and expose them on the
Windows package step:

```yaml
env:
  MAHAM_SIGN_PFX_BASE64: ${{ secrets.MAHAM_SIGN_PFX_BASE64 }}
  MAHAM_SIGN_PFX_PASSWORD: ${{ secrets.MAHAM_SIGN_PFX_PASSWORD }}
```

### macOS

cargo-packager can import a `.p12`, codesign, notarize, and staple the app when
the following are set:

1. Add the identity to `apps/desktop/Cargo.toml`:

```toml
[package.metadata.packager.macos]
signingIdentity = "Developer ID Application: Your Name (TEAMID)"
```

2. Export the certificate as `.p12`, base64-encode it, and provide:

| Variable | Value |
| --- | --- |
| `APPLE_CERTIFICATE` | base64-encoded `.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | password chosen when exporting the `.p12` |
| `APPLE_ID` | Apple ID email |
| `APPLE_PASSWORD` | app-specific password |
| `APPLE_TEAM_ID` | Apple Developer team ID |

3. Run `./scripts/package-macos.sh`.

In GitHub Actions, add these as repository secrets and expose them on the
"Build and package (macOS)" step:

```yaml
env:
  APPLE_CERTIFICATE: ${{ secrets.APPLE_CERTIFICATE }}
  APPLE_CERTIFICATE_PASSWORD: ${{ secrets.APPLE_CERTIFICATE_PASSWORD }}
  APPLE_ID: ${{ secrets.APPLE_ID }}
  APPLE_PASSWORD: ${{ secrets.APPLE_PASSWORD }}
  APPLE_TEAM_ID: ${{ secrets.APPLE_TEAM_ID }}
```

Commit the `signingIdentity` line only after the certificate exists, otherwise
unsigned local builds will fail.

## Publishing the download links

Each release also contains stable, version-free copies of every asset, so
website buttons can use GitHub's `latest/download` URLs:

| Platform | Stable URL suffix |
| --- | --- |
| Windows portable | `maham-windows-x86_64-portable.zip` |
| Windows installer | `maham-windows-x86_64-setup.exe` |
| macOS universal | `Maham-macos-universal.dmg` |
| macOS app zip | `Maham-macos-universal.zip` |
| Linux Debian | `maham-linux-x86_64.deb` |
| Linux tarball | `maham-linux-x86_64.tar.gz` |

For example:

```text
https://github.com/<owner>/maham/releases/latest/download/maham-windows-x86_64-setup.exe
```

The release page itself is also stable:

```text
https://github.com/<owner>/maham/releases/latest
```

## Repository setup checklist

- Create the GitHub repository and push `main`.
- Confirm Actions are enabled under **Settings → Actions**.
- The workflow needs no extra permissions beyond the default `GITHUB_TOKEN`
  with `contents: write`, which is declared in `release.yml`.
- If branch protection is enabled, allow the release workflow to create tags or
  create tags manually with `git tag`.

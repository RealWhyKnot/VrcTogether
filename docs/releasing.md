# Package a Windows release

Use a clean Windows x64 checkout with Rust’s MSVC toolchain, [Tauri’s Windows build prerequisites](https://v2.tauri.app/start/prerequisites/) and the Tauri CLI. The packaging script builds and checks the files locally. Publishing is a separate step.

## Set up the project

1. Choose the public GitHub repository that will host the source and releases. The app uses this HTTPS address in its VRChat requests and for update checks. Keep the address stable across releases.
2. Set the GitHub description to “A Windows tray app for sharing a VRChat home and inviting friends or parties when you change worlds.” Suggested topics are `vrchat`, `rust`, `tauri` and `windows`.
3. Use [the social preview](assets/social-preview.png) in the repository settings. Enable private vulnerability reporting before inviting public reports.
4. Check the source and its history for personal identifiers and credentials. Start with a clean source snapshot if earlier revisions contain private data.

## Create an update key

Run these commands once in PowerShell. Choose a key location outside your checkout. Set a password at the prompt and keep a separate protected backup.

```powershell
cargo install tauri-cli --version 2.13.1 --locked
$key = Join-Path $HOME '.tauri\vrctogether.key'
cargo tauri signer generate -w $key
```

Keep the private key and password out of Git, build logs and release attachments. The matching `.pub` file goes into the build. Existing installations trust that public key, so a lost private key can require a manual reinstall. See [Tauri’s updater guide](https://v2.tauri.app/plugin/updater/) for key management.

## Build and verify

Update `version` in [Cargo.toml](../Cargo.toml) if you want a semver package, or pass `-Version` with a `YYYY.M.D.N` release version (which `scripts/package.ps1` maps to a monotonic semver for the Windows installer and updater). Refresh `Cargo.lock` and check `third_party/THIRD_PARTY.txt`, `docs/CHANGELOG.md`, and the screenshots before tagging.

Supply your private signing key path (or raw key text) in `TAURI_SIGNING_PRIVATE_KEY` and its password in `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` through a secret manager scoped to the build process. Set `$key` to the same path if you open a new PowerShell session.

Run the following from the root of the checkout in PowerShell 7.6 or newer. Replace `owner/repository` with the public GitHub project.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
./scripts/package.ps1 -Repository owner/repository -PublicKey "$key.pub" -Version 2026.12.24.0
```

The build replaces local paths in compiler output and checks the executable for leftover build directories. The packaging script checks the installer PE header, minisign signature, signed version, and download URL before writing `dist/v<version>`. It stops if that directory already exists. A Tauri update signature is separate from Windows Authenticode signing.

## Publish with GitHub Actions

Add `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, and `TAURI_SIGNING_PUBLIC_KEY` as GitHub repository secrets. Pushing a `vYYYY.M.D.N` or `vX.Y.Z` tag (or running **Release** manually via `workflow_dispatch`) builds, signs, verifies, and publishes a draft-first release with `VrcTogether-<version>-x64-setup.exe`, its `.sig` and `.sha256` sidecars, `latest.json`, and `SHA256SUMS`.

The **Nightly beta** workflow checks `main` daily and tags `vYYYY.M.D.N-beta` prereleases when functional changes land. Prereleases don't replace `/releases/latest/download/latest.json`, so stable installations stay on stable releases.

In a disposable Windows environment, check a fresh install, sign-in and sign-out, the tray menu, and a manual upgrade. Test Steam changes only with a dedicated account and a backup. Confirm that `https://github.com/owner/repository/releases/latest/download/latest.json` resolves to the new feed and verify both **Check for updates** and automatic installation on quit.

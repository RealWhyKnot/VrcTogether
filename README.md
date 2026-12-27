<p align="center">
  <img src="icons/icon.png" width="72" height="72" alt="VRC Together">
</p>

<h1 align="center">VRC Together</h1>

<p align="center">
  <a href="https://github.com/RealWhyKnot/VrcTogether/releases/latest">Download</a> ·
  <a href="docs/setup.md">Setup guide</a> ·
  <a href="docs/terms.md">Terms</a> ·
  <a href="docs/privacy.md">Privacy</a> ·
  <a href=".github/SECURITY.md">Security</a> ·
  <a href="LICENSE">GPL-3.0-or-later</a>
</p>

VRC Together is a 64-bit Windows tray app for playing VRChat with a friend or a full party. Save a shared home instance, keep up to 24 friends on your party board, open incoming invites from active party members as they arrive, or invite your whole party along when you switch worlds.

Shared home redirects and incoming invites run locally from VRChat's output log without signing in. Loading your VRChat friends list and sending invites sign in directly to VRChat with your account and two-factor code or a QR code. VRCX is optional.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/session-dark.png">
    <img src="docs/assets/session-light.png" width="464" alt="VRC Together session window showing Lantern Lake with a party board and shared home controls">
  </picture>
</p>

## Install

Download `VrcTogether-<version>-x64-setup.exe` from the [latest release](https://github.com/RealWhyKnot/VrcTogether/releases/latest) and run it on 64-bit Windows 10 or 11. It installs for your Windows account only, so it doesn't ask for admin access. Closing the window leaves it in the system tray, and settings live in `%LOCALAPPDATA%\app.vrctogether.desktop`.

You can also [build from source](#build-from-source).

## What works without signing in

| Feature | What it does |
| --- | --- |
| Shared home | Save a VRChat launch link or pick your current instance, then open it with one click or copy the link to share privately. |
| Redirect Go Home | When you press Go Home in VRChat and your normal home finishes loading, VRC Together sends the shared home link to VRChat so you can confirm the move. |
| Party roster | Save up to 24 friends by profile link or `usr_` ID and check who is active for the current session. |
| Open party invites | Watches VRChat's log for incoming invites from anyone checked on your party board and opens them in VRChat automatically. |
| [Avatar controls](docs/setup.md#share-avatar-controls) | Pick the OSC toggles your friend can use. Sign in if you’d like them to switch between your uploads, purchases or a list of public avatars. |
| Steam launch options | Optional setting that backs up Steam's `localconfig.vdf` and points VRChat's launch link at your shared home once Steam and games are idle. |

## Get started

1. Open VRChat and join the instance you want to share.
2. In VRC Together, select **Set home**, choose **Use current instance** (or paste a VRChat launch link), give it a name, and save.
3. Click **Copy link** beside your home and send the link privately. To share the room you’re in without saving it as home, use the copy button beside the world name. Your friends still need access to the instance.
4. Select **Add friends** to set up your party board. If you're signed in, you can search your VRChat friends list (friends currently in VRChat show up first). Otherwise paste a profile link or `usr_` ID manually.
5. Check the friends you want in tonight's party. Turn on **Open party invites** if you want incoming invites from active party members to open as they arrive.

The first time you save a home, **Redirect Go Home** turns on. You can pause it from the main window or the tray menu and use **Open home** manually whenever you want.

## Send party invites

Select **Sign in** and enter your VRChat username or email and password, plus your authenticator or email code if your account uses two-factor authentication. You can also select **QR code** to scan with a device already signed in to VRChat, or select **Open browser** to approve the code in your regular browser.

Click **Invite party** (or **Invite now** when one friend is checked) to invite everyone active on your board. People already in your room get skipped, and invites go out one at a time with a short delay between them so VRChat doesn't rate-limit your account. Each row shows live status (`Inviting…`, `Queued`, `Invited`, `Here`, `Offline`, or `Failed`). You can cancel mid-wave or send a single invite directly from someone's row.

Turning on **Invite on world change** invites your active party automatically whenever you enter a new world, then turns itself back off when VRChat closes. Before sending an automatic invite, it checks presence and skips anyone who is already there, traveling there, or offline.

Your VRChat session stays in RAM only. Signing out or quitting from the tray ends the session and clears the loaded friends list.

## Settings and updates

Open **Settings** and choose **Features** to turn Party, Shared home or Avatar controls on or off. You’ll keep your party list, home and saved connection.

Open the gear icon for startup, Steam launch options, imports, and updates.

- **Start with Windows** runs VRC Together in the tray (`--watch`). **Show when VRChat starts** controls whether the window opens when the game launches.
- **Steam launch options** waits until VRChat and any other Steam games close. On the first edit it backs up `localconfig.vdf` to `localconfig.vdf.vrctogether.bak`, swaps in your shared home link while leaving other launch flags alone, and restarts Steam if it was running. Picking a different home later asks for confirmation again.
- **Import file** reads a `config.json` from the older helper scripts and ignores executable paths or queued Steam changes. Older single-friend `settings.json` files migrate automatically into the party list.
- **Automatic updates** checks GitHub at startup and every 15 minutes in signed release builds. Updates verify the Ed25519 minisign signature and signed version before staging, then install when you quit while VRChat is closed.

Check the [setup guide](docs/setup.md) for link formats, Steam backup recovery, and troubleshooting. Every local file and network request is listed in [docs/privacy.md](docs/privacy.md).

## Security

Avatar controls use end-to-end encryption. The relay at `whyknot.dev` sees both IP addresses, when you connect and how much data you send. The app collects no analytics.

Sign-in talks directly to VRChat's API over TLS 1.2+ with redirects turned off, using your username and password with two-factor verification or a QR device code. Selecting **Open browser** on a QR code opens `https://vrchat.com/home/device` in your default browser rather than an embedded login WebView. The main window only loads `tauri.localhost`. Your VRChat auth and two-factor cookies are encrypted for your Windows account with DPAPI in `session.bin` so you stay signed in across restarts, and cleared when you sign out or the session expires.

Launch links go over `\\.\pipe\VRChatURLLaunchPipe` with anonymous pipe security QoS, and only after checking that the pipe server PID matches the running `VRChat.exe` process. Log parsing requires full VRChat timestamps and strict IDs so untimestamped lines and control characters are ignored. Signed release builds also check the update manifest against this repository, verify the minisign signature and signed version, and check the installer PE header before running it.

Report security issues privately through [.github/SECURITY.md](.github/SECURITY.md).

## Build from source

Requires 64-bit Windows, [Rust with the MSVC toolchain](https://rustup.rs/), the [Tauri Windows prerequisites](https://v2.tauri.app/start/prerequisites/), and Tauri CLI 2.13.1. The UI is plain HTML, CSS, and JavaScript with no bundler step.

```powershell
cargo build --locked --release
```

Cargo puts the binary at `target\release\vrctogether.exe`. Local builds keep VRChat sign-in disabled unless `VRC_TOGETHER_CONTACT` is set to a public HTTPS project URL, which VRChat expects in the User-Agent header.

To build a local NSIS installer with local paths stripped and no update feed, run `./scripts/build.ps1` in PowerShell 7.6 or newer. Signed builds and GitHub Actions release setup are documented in [docs/releasing.md](docs/releasing.md).

## Project

[Changelog](docs/CHANGELOG.md) · [Contributing](docs/CONTRIBUTING.md) · [Code of conduct](docs/CODE_OF_CONDUCT.md) · [Security](.github/SECURITY.md)

## License

Licensed under the [GNU General Public License v3.0 or later](LICENSE) (`GPL-3.0-or-later`). Third-party notices live in [third_party/THIRD_PARTY.txt](third_party/THIRD_PARTY.txt).

VRC Together is an independent project and is not affiliated with or endorsed by VRChat Inc.

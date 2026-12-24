# Security policy

VRC Together reads your local VRChat log, sends launch links to VRChat over its Windows named pipe, optionally signs in to VRChat in a private WebView2 window, updates Steam launch options when confirmed, and installs signed updates from GitHub. If you find a way to abuse any of that, report it privately.

## Reporting

Please don't open a public issue for a security problem. Use **Security -> Report a vulnerability** on GitHub so we can work out a fix before anything is published.

I try to reply within 7 days. There's no bug bounty.

Never send passwords, session cookies, approval codes, QR screenshots, private instance links, raw VRChat logs, or Steam configuration files. See [Privacy](../docs/privacy.md) for what the app reads and stores.

## In scope

- WebView2 sign-in or IPC escapes that let an external page call desktop commands or reach local files.
- Log parsing or named pipe bugs that let another player, world script, or local process spoof invites, hijack Go Home, or steal private launch links.
- Updater bugs that get the app to fetch from an unexpected host, skip signature or version checks, or run a tampered installer.
- Steam `localconfig.vdf` parsing or file handling bugs that corrupt unrelated settings or follow symlinks.

## Out of scope

- Attacks that already require administrator access or arbitrary code execution under your Windows account.
- Bugs in VRChat, Steam, or Windows WebView2 itself.

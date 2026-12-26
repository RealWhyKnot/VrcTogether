# Security policy

Please tell me privately if someone else can flip a switch you didn’t share or change your avatar without asking. I’d also like to hear about problems with sign-in, the VRChat log reader, the Windows launch pipe, Steam launch options or signed updates.

## Reporting

Please don't open a public issue for a security problem. Use **Security -> Report a vulnerability** on GitHub so we can work out a fix before anything is published.

I try to reply within 7 days. There's no bug bounty.

Leave passwords, cookies, approval codes, QR screenshots and avatar invite codes out of the report. Please don’t attach a saved pairing file, a private instance link, your VRChat log or your Steam config. See [Privacy](../docs/privacy.md) for the files VRC Together uses.

## In scope

- A WebView2 page can run commands from another window or read local files.
- Leaks of pairing keys, controls applied without consent, or OSC changes outside the approved avatar and toggle list.
- Log parsing or named pipe bugs that let another player, world script, or local process spoof invites, hijack Go Home, or steal private launch links.
- Updater bugs that get the app to fetch from an unexpected host, skip signature or version checks, or run a tampered installer.
- Steam `localconfig.vdf` parsing or file handling bugs that corrupt unrelated settings or follow symlinks.

## Out of scope

- Attacks that already require administrator access or arbitrary code execution under your Windows account.
- Bugs in VRChat, Steam, or Windows WebView2 itself.

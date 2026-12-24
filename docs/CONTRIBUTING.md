# Contributing

Please follow the [code of conduct](CODE_OF_CONDUCT.md) when taking part in the project.

For a reproducible bug, start with the smallest sequence that triggers it. Include your Windows version, VRC Together version and whether VRChat was running. Replace private details with fictional names and IDs.

Please use [private reporting](../.github/SECURITY.md) for security issues. Don’t attach VRChat logs, Steam configuration files, private instance links or sign-in codes.

## Local development

Follow the [Windows build instructions](../README.md#build-from-source). The Rust modules in `src` handle links, settings, room events, networking and Steam files. The Windows app and tray live in `src/desktop`. The interface in `ui` uses plain HTML, CSS and JavaScript.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
```

Check the changed behavior on Windows and include the steps in your pull request. For UI work, try keyboard navigation and both Windows color modes at the smallest supported window size. Use sample data for screenshots.

Keep the public build free of account names, machine paths and private links. New dependencies need a compatible license and an entry in the [third-party notices](../third_party/THIRD_PARTY.txt).

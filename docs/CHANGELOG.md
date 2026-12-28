# Changes

## 2026.12.28.0

- One window for Play, Avatars and Settings
- Saved homes, room rejoining and party invites on Play
- Saved avatar looks and searchable controls with Ctrl+F
- Fixes for quick friend selections and stuck avatar buttons

## 2026.12.27.2

Mostly UI cleanup in this update and removing the license page from the installer.

- The Windows installer doesn't show the license page anymore. The license and third-party notices are still written to the install folder.
- Cleaned up some leftover hints, empty states and verbose prompts in both the tray window and Avatar controls. "Previous settings" -> "Import settings" and moved the update check timing to a tooltip.
- Put Settings sections in individual dark cards with Quit on its own row at the bottom.
- Adjusted Avatar controls' owner wheel to be dark to match the guest wheel, made the sidebar in the library just rows with counts inside, and fixed cards stacking on narrow windows.

## 2026.12.27.1

Closing or updating VRC Together no longer signs you out of VRChat, and avatars, menus, friends, and updates now refresh on their own.

- Keep your VRChat sign-in across restarts and updates. Session cookies are encrypted locally with Windows DPAPI, rechecked every 10 minutes, and deleted right away when you sign out or the session expires.
- Uploaded and purchased avatars refresh every 60 seconds while connected, 5 seconds after switching into a new avatar that isn't on the list yet, and when you save changes in Edit access.
- Action Menu files, local avatar data, public avatar lists, and the owner setup screen pick up changes automatically without kicking your friend out of their current submenu, search, puppet, or avatar filter.
- The VRChat friends picker refreshes every 45 seconds while it's open, and signed builds now check GitHub for updates every 15 minutes instead of every six hours.

## 2026.12.27.0

First signed stable release! Automatic updates will check GitHub in the background, check the signature and version of the installer, and then apply it on quit (or immediately if you wish from the tray menu or settings).

- Share your avatar's Action Menu with a friend, including: Creator icons, submenus, toggles, radial sliders, joysticks, and buttons.
- If a friend is switching between your uploads/purchases or a public avatar list you own, you can both enable the option Remember this friend to automatically reconnect next time.
- Fixed OSC parameter lookup with names including spaces, non-ASCII characters, or VRCFury menu prefixes. Also slowed down outgoing writes so they don't drop fast clicks or slider drags.
- Merged shared home and party invites into a single Windows tray application. You can save a shared home, track up to 24 friends on a party board, open incoming invites from checked friends, and invite your party when you change worlds.
- Log in to VRChat with username/password (TOTP, email, or recovery 2FA) or a browser-approved QR code to view your friends list and send invites. Shared home and incoming invites do not require logging in.
- Enable/disable Party, Shared home and Avatar controls in Settings > Features, copy your current instance link without overwriting your home, configure VRChat's Steam launch options, or import settings from the old helper scripts.

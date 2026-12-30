# Privacy

VRC Together reads your VRChat log on this PC. It doesn't upload logs or collect analytics. Avatar controls use a relay to connect you with friends you pair with.

## Local files

The app reads your latest VRChat log from `%USERPROFILE%\AppData\LocalLow\VRChat\VRChat`. That's how it knows when you change worlds, who is in your room, and when a party invite comes in. When VRChat is open, launch links go to the game over its local Windows pipe.

You'll find the app's own files under `%LOCALAPPDATA%\app.vrctogether.desktop`:

- `settings.json` stores your party members' user IDs, which ones are checked, your local names for them, up to 8 saved homes, and your switches. If a Steam change is waiting to run, it stores your Steam account number there too.
- When you click **Repair**, the app keeps a copy of the broken file as `settings.invalid-<id>.json`.
- `desktop.log` has short status and error messages. Once it hits about 64 KB, the app starts a new file and keeps one old copy.
- When you sign in, Windows encrypts your VRChat session cookies and account details in `session.bin` for your Windows account so you stay signed in across restarts. Signing out or session expiry deletes it, or writes an empty `session.revoked` file if another program has it locked so the old session won't be restored.
- `avatar-links.bin` holds Windows-encrypted pairing keys for up to 6 remembered friends per Windows account. Older `avatar-link.bin` files migrate over on startup. On the wearer's PC, each entry also saves their VRChat user ID, the controls shared per avatar, extra OSC permissions, public avatar settings, and whether **Sync shared home** or **Share and follow world changes** is enabled. Shared uploads, purchases, and public VRChat favorites also cache their IDs, names, and thumbnail URLs there.
- Each VRChat account also gets `looks-<account hash>.bin` for saved avatar looks (up to 24 per avatar) and `public-<account hash>.bin` for its public avatar list, both encrypted by Windows. Forgetting a friend leaves both files alone.
- If you forget a friend while another program has the file open, you might see an empty `avatar-links.revoked` file next to it. VRC Together won't load saved pairing keys while that file is around.
- Windows WebView2 also keeps its own browser cache folder for the app window.

Anyone with access to your Windows account can read `settings.json`. Links to your homes or current instance can include private access details, and Windows may sync links you copy to your other devices.

## Network access

### Sign-in, live status, and invites

Sign-in sends your VRChat credentials (and two-factor code if enabled) or a device-code request straight to VRChat over HTTPS. If you choose QR code sign-in, you can scan the code on a signed-in device or open `https://vrchat.com/home/device` in your default browser. Your VRChat session cookies are encrypted on disk with Windows DPAPI in `session.bin` so closing or updating VRC Together won't sign you out, and signing out deletes that file and asks VRChat to end the session.

Signed-in sessions keep a read-only WebSocket open to `wss://pipeline.vrchat.cloud` with your session cookie. VRChat sends party status changes, incoming invites, invite requests, and queue alerts over that socket.

When joining a world, the app will only check the instance for player count and region once and store it in cache for a minute. Your friends list and recent rooms are stored in RAM only and clear out as soon as you sign out, close the app, or your session expires. It doesn't read VRCX's database.

When you click **Ask**, VRC Together sends a VRChat invite request to that friend. If you turn on **Auto-invite requests**, an invite request from a checked party member sends an invite back right away. Each invite sends that friend's ID, world name, and instance location to VRChat.

### Launching VRChat

When VRChat is closed and you open a home or join a room, VRC Together passes the `vrchat://launch` URL to Windows (falling back to Steam's `steam://rungameid/438100` launch URL) so the game starts straight into that instance.

### Avatar controls and public avatars

The app first verifies that `VRChat.exe` is listening on the OSC and OSCQuery ports listed in the game log before connecting to any local port. It also uses local HTTP for menus and local UDP for parameter changes or when switching to an owned avatar. It queries VRChat for your uploads, purchases, public VRChat favorites, and their thumbnails when you enable **All your avatars**. Any additional OSC switches you enable will only send matching local UDP packets (`/avatar/eyeheight`, `/chatbox/*`, `/input/*`, `/usercamera/*`, or `/dolly/*`) to `VRChat.exe`, and will only read `/usercamera` over local OSCQuery when camera access is on. Up to 4 remembered links can remain active in the tray while VRChat is running.

For public avatars, your PC checks each avatar ID with VRChat. When a friend adds a public avatar, their PC sends you the ID over the encrypted link. Before switching, your PC checks that the avatar is still public and that your signed-in account matches the game, then asks VRChat to wear it.

Your friend sees the avatar names and thumbnails you share, which avatar you're wearing if it's on that list, shared control states, and saved looks for that avatar. Room links go through the same encrypted connection. **Sync shared home** sends your active home. **Share and follow world changes** sends a link when you change rooms. Both are off by default.

The two PCs encrypt messages end to end. The relay at `whyknot.dev` sees both IP addresses, when you connect, and how much data you send. It pairs the two connections by a room ID derived from the key. If you remember a friend, you'll use the same room ID next time.

The [relay privacy policy](https://whyknot.dev/privacy) explains how WhyKnot seals edge access logs with public-key encryption and deletes them after 30 days.

The relay doesn't get your VRChat login, invite codes, toggles, looks, or room links. Keep in mind that Windows can sync your clipboard and anyone who sees your invite code can ask to join, so compare the six digits with your friend before letting them in.

### Updates, Windows, and Steam

Signed release builds check GitHub for a version file and download newer installers from GitHub Releases. Turn off **Automatic updates** in **Settings** if you don't want background checks. Manual checks still work.

**Start with Windows** adds a startup entry under your Windows user. Turning on **Launch with VRChat** adds VRC Together's `--launch-with-game` wrapper to VRChat's Steam launch options in `localconfig.vdf` after saving a first-time backup. Turning it back off in Settings clears the wrapper again. Letting the app change Steam home options also copies your active Steam account's `localconfig.vdf` to that backup first and only edits VRChat's launch link. Either file can contain sensitive Steam data.

## Remove your data

To unpair with someone, pick their name in **Avatars**, open the connection settings and choose **Forget friend**. That deletes the key on your PC. Your friend can do the same on theirs. Signing out of VRChat leaves your pairings alone.

To remove the rest, turn off **Start with Windows**, cancel any pending Steam change, sign out, and quit from the tray. You can then delete the app's local data folder. If you changed Steam launch options, [remove the link in Steam](setup.md#change-where-steam-starts-vrchat) and decide whether to keep the backup.

Keep settings, Steam files, VRChat logs, private links, saved connections, invite codes, and device codes out of issue reports.

[Terms of service](terms.md) · [contact@whyknot.dev](mailto:contact@whyknot.dev)

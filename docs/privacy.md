# Privacy

VRC Together runs on your PC. There’s no project server, analytics service, or automatic log upload.

## Local files

The app reads the current VRChat output log under `%USERPROFILE%\AppData\LocalLow\VRChat\VRChat`. It uses room changes, player IDs, and incoming invites to decide when to act. It sends launch links to the running game through its local Windows pipe.

You’ll find the app’s files under `%LOCALAPPDATA%\app.vrctogether.desktop`.

- `settings.json` contains your saved party members’ user IDs, active toggles, local labels, the shared home link, and your switches. A pending Steam change also records the Steam account number.
- If you choose **Repair**, the app keeps the original damaged file as `settings.invalid-<id>.json`.
- `desktop.log` contains short status and error messages. The app rotates it at about 64 KB and keeps one previous file.
- Windows WebView2 can create local browser data for the app window.

Home links may include private instance details. Anyone with access to your Windows account can read the settings file. **Copy home link** puts the full link on your clipboard, which may sync to other devices.

## Network access

**Sign-in, friends picker, and invites.** Sign-in sends your VRChat credentials (and two-factor code if enabled) or a device-code request straight to VRChat over HTTPS. If you choose QR code sign-in, you can scan the code on a signed-in device or open `https://vrchat.com/home/device` in your default browser. The app keeps its session cookies and loaded VRChat friends directory in memory only, clearing both when you sign out, quit, or the session expires. It never reads VRCX’s database, and the friends picker does not display or save friends’ world locations. For automatic invites it checks each active member’s presence with VRChat. Each invite sends that friend’s ID, world name, and instance location to VRChat.

**Updates.** Signed release builds contact GitHub for a version file and download newer installers from GitHub’s release service. Turn off **Automatic updates** in Settings to stop scheduled checks. Manual checks still work.

**Windows and Steam.** If you enable startup, the app registers itself with Windows. If you confirm a Steam change, it saves a backup of the account’s local Steam configuration and replaces the VRChat launch link. That file and its backup can contain sensitive Steam data.

## Remove your data

Turn off **Start with Windows** and cancel any pending Steam change. Sign out and quit from the tray. You can then delete the app’s local data folder. If you changed Steam launch options, [remove the link in Steam](setup.md#change-where-steam-starts-vrchat) and decide whether to keep the backup.

Keep settings, Steam files, VRChat logs, private links, and device codes out of issue reports.

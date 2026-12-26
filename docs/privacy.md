# Privacy

VRC Together reads your VRChat log on this PC. It doesn’t upload logs or collect analytics. Avatar controls use a relay to connect you with one friend.

## Local files

The app reads the current VRChat output log under `%USERPROFILE%\AppData\LocalLow\VRChat\VRChat`. It uses room changes, player IDs, and incoming invites to decide when to act. It sends launch links to the running game through its local Windows pipe.

You’ll find the app’s files under `%LOCALAPPDATA%\app.vrctogether.desktop`.

- `settings.json` contains your saved party members’ user IDs, active toggles, local labels, the shared home link, and your switches. A pending Steam change also records the Steam account number.
- If you choose **Repair**, the app keeps the original damaged file as `settings.invalid-<id>.json`.
- `desktop.log` contains short status and error messages. The app rotates it at about 64 KB and keeps one previous file.
- `avatar-link.bin` only appears if you both check **Remember this friend**. Each PC keeps a copy of the pairing key, encrypted for the Windows user who saved it. If you’re sharing your avatar, your file also contains your VRChat user ID and the switches you picked for each avatar. Sharing avatar changes adds the IDs, names and thumbnail links for your uploads and purchases.
- If you click **Forget friend** while another program has the file locked, you may see an empty `avatar-link.revoked` beside it. The app won’t use a pairing key while that file is there.
- Windows WebView2 can create local browser data for the app windows.

Home links may include private instance details. Anyone with access to your Windows account can read the settings file. **Copy home link** puts the full link on your clipboard, which may sync to other devices.

## Network access

**Sign-in, friends picker, and invites.** Sign-in sends your VRChat credentials (and two-factor code if enabled) or a device-code request straight to VRChat over HTTPS. If you choose QR code sign-in, you can scan the code on a signed-in device or open `https://vrchat.com/home/device` in your default browser. The app keeps its session cookies and loaded VRChat friends directory in memory only, clearing both when you sign out, quit, or the session expires. It never reads VRCX’s database, and the friends picker does not display or save friends’ world locations. For automatic invites it checks each active member’s presence with VRChat. Each invite sends that friend’s ID, world name, and instance location to VRChat.

**Avatar controls.** VRC Together reads the local OSC and OSCQuery ports from the game log and checks that VRChat owns them. It reads the avatar’s controls over local HTTP and sends changes over local UDP. Turning on avatar changes lets the app request your uploads, purchases, and thumbnails from VRChat. Your friend can see names, previews, the current selection if it’s in that list, and the states of shared toggles.

The two PCs encrypt messages end to end. The relay at `whyknot.dev` sees both IP addresses, when you connect and how much data you send. It pairs the two connections by a room ID derived from the key. If you remember a friend, you’ll use the same room ID next time.

Your VRChat login and invite code stay off the relay. Keep in mind that Windows can sync your clipboard. Anyone who gets the code can ask to join, so check the six digits with your friend before you let them in.

**Updates.** Signed release builds contact GitHub for a version file and download newer installers from GitHub’s release service. Turn off **Automatic updates** in Settings to stop scheduled checks. Manual checks still work.

**Windows and Steam.** If you enable startup, the app registers itself with Windows. If you confirm a Steam change, it saves a backup of the account’s local Steam configuration and replaces the VRChat launch link. That file and its backup can contain sensitive Steam data.

## Remove your data

To delete the pairing key on your PC, open **Avatar controls** and click **Forget friend**. Signing out of VRC Together leaves that file in place. Your friend can delete their copy the same way.

To remove the rest, turn off **Start with Windows**, cancel any pending Steam change, sign out and quit from the tray. You can now delete the app’s local data folder. If you changed Steam launch options, [remove the link in Steam](setup.md#change-where-steam-starts-vrchat) and decide whether to keep the backup.

Keep settings, Steam files, VRChat logs, private links, saved connections, invite codes, and device codes out of issue reports.

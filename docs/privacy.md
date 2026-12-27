# Privacy

VRC Together reads your VRChat log on this PC. It doesn’t upload logs or collect analytics. Avatar controls use a relay to connect you with one friend.

## Local files

The app reads the current VRChat output log under `%USERPROFILE%\AppData\LocalLow\VRChat\VRChat`. It uses room changes, player IDs, and incoming invites to decide when to act. It sends launch links to the running game through its local Windows pipe.

You’ll find the app’s files under `%LOCALAPPDATA%\app.vrctogether.desktop`.

- `settings.json` contains your saved party members’ user IDs, active toggles, local labels, the shared home link, and your switches. A pending Steam change also records the Steam account number.
- If you choose **Repair**, the app keeps the original damaged file as `settings.invalid-<id>.json`.
- `desktop.log` contains short status and error messages. The app rotates it at about 64 KB and keeps one previous file.
- When you sign in, Windows encrypts your VRChat session cookies and account details in `session.bin` for your Windows account so you stay signed in across restarts. Signing out or session expiry deletes it, or writes an empty `session.revoked` file if another program has it locked so the old session won’t be restored.
- If you both check **Remember this friend**, Windows encrypts the pairing key in `avatar-link.bin` on each PC. On the wearer’s PC, that file also holds their VRChat user ID, the toggles shared on each avatar and both public avatar permissions. If they share uploads and purchases, it includes the IDs, names and thumbnail links.
- Windows encrypts your public avatar list in `public-<account hash>.bin`. Each VRChat account has its own list of IDs, names and thumbnail links. **Forget friend** leaves this list in place.
- If you click **Forget friend** while another program has the file locked, you may see an empty `avatar-link.revoked` beside it. The app won’t use a pairing key while that file is there.
- Windows WebView2 can create local browser data for the app windows.

Anyone with access to your Windows account can read the settings file. Links to your home or current instance can include private access details. Windows may sync links you copy to other devices.

## Network access

**Sign-in, friends picker, and invites.** Sign-in sends your VRChat credentials (and two-factor code if enabled) or a device-code request straight to VRChat over HTTPS. If you choose QR code sign-in, you can scan the code on a signed-in device or open `https://vrchat.com/home/device` in your default browser. Your VRChat session cookies are encrypted on disk with Windows DPAPI in `session.bin` so closing or updating VRC Together won’t sign you out, and signing out deletes that file and asks VRChat to end the session. The loaded VRChat friends directory stays in memory only and clears when you sign out, quit, or the session expires. The app never reads VRCX’s database, and the friends picker does not display or save friends’ world locations. For automatic invites it checks each active member’s presence with VRChat. Each invite sends that friend’s ID, world name, and instance location to VRChat.

**Avatar controls.** VRC Together checks that VRChat owns the OSC and OSCQuery ports in the game log. It reads controls over local HTTP. Toggle changes and switches to uploads or purchases go to VRChat over local UDP. If you share owned avatars, the app requests your uploads, purchases and thumbnails from VRChat.

**Public avatars.** Your PC checks each avatar ID with VRChat. If your friend adds one, their PC sends you the ID over the encrypted connection. Before switching, your PC checks that the avatar is still public and that your signed-in account matches the game. It then asks VRChat to select that avatar on your account.

Your friend sees the names and previews you share, the current avatar if it’s on the list, and the states of shared toggles.

The two PCs encrypt messages end to end. The relay at `whyknot.dev` sees both IP addresses, when you connect and how much data you send. It pairs the two connections by a room ID derived from the key. If you remember a friend, you’ll use the same room ID next time.

The [relay privacy policy](https://whyknot.dev/privacy) explains how WhyKnot seals edge access logs with public-key encryption and deletes them after 30 days.

The relay doesn’t receive your VRChat login or invite code. Windows can sync your clipboard, and anyone with the code can ask to join. Compare the six digits with your friend before you let them in.

**Updates.** Signed release builds contact GitHub for a version file and download newer installers from GitHub’s release service. Turn off **Automatic updates** in Settings to stop scheduled checks. Manual checks still work.

**Windows and Steam.** If you enable startup, the app registers itself with Windows. If you confirm a Steam change, it saves a backup of the account’s local Steam configuration and replaces the VRChat launch link. That file and its backup can contain sensitive Steam data.

## Remove your data

To delete the pairing key on your PC, open **Avatar controls** and click **Forget friend**. Signing out of VRC Together leaves that file in place. Your friend can delete their copy the same way.

To remove the rest, turn off **Start with Windows**, cancel any pending Steam change, sign out and quit from the tray. You can now delete the app’s local data folder. If you changed Steam launch options, [remove the link in Steam](setup.md#change-where-steam-starts-vrchat) and decide whether to keep the backup.

Keep settings, Steam files, VRChat logs, private links, saved connections, invite codes, and device codes out of issue reports.

[Terms of service](terms.md) · [contact@whyknot.dev](mailto:contact@whyknot.dev)

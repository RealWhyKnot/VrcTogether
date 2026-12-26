# Set up VRC Together

A shared home points to one **instance**. You can give it any name you like. Only the link needs to match across everyone’s PC.

<img src="assets/home.png" width="464" alt="Shared home editor with the Use current instance button">

## Which link should I paste?

When you’re in a world, **Set home** starts with **Use current instance** selected. Check the name before saving. If your friends need an invitation or an access code, choose **Use a link** and paste the full launch link from VRChat.

VRC Together accepts these formats. The words in angle brackets stand for your own values.

- `https://vrchat.com/home/launch?worldId=<world>&instanceId=<instance>`
- `vrchat://launch?id=<world>:<instance>`
- `<world>:<instance>`

A world ID starts with `wrld_`. Keep the whole instance ID, including anything after `~`. A world page alone doesn’t pick an instance. For a shortened link, open it on VRChat first and copy the full launch URL.

## Add friends to your party

Click **Add friends** the first time. After that, look for **+ Add** next to the invite button.

- When signed in, search your VRChat friends list (friends currently in VRChat sort to the top, followed by web-active and offline friends) and click **Add** on as many people as you want, up to 24 saved friends.
- To pick someone with the keyboard, press the down arrow in the search box, move to their name, then press Enter or Space. If only one name matches, press Enter in the search box to add them.
- Select **Added** and confirm to remove someone from your party. They stay on your VRChat friends list.
- Signed in or signed out, you can always add someone manually by pasting `https://vrchat.com/home/user/<user>` or a full ID starting with `usr_`. The name you enter is a local label.
- Use the checkboxes on the party board to pick who is active for the current session without removing your regulars. Both manual/automatic invites and **Open party invites** apply only to checked members.

## Sign in to send invites

<img src="assets/sign-in.png" width="464" alt="Sign in to VRChat dialog with username, password, and QR code options">

Select **Sign in** and enter your VRChat username or email and password. If VRChat asks for two-factor verification, enter the 6-digit authenticator or email code (or switch to a recovery code when offered).

You can also choose **Use QR code** to scan with a device already signed in to VRChat, or select **Open browser** to approve the code in your regular browser. Treat both the QR code and the text code as private. Cancel if you didn’t start the request.

If a QR code expires, select **Get new code**. If VRChat asks you to wait, let the timer run out before retrying. You can keep using your home and incoming invites in the meantime.

## Share avatar controls

Both people need VRC Together. Only the person wearing the avatar needs VRChat running.

<img src="assets/avatar-controls.png" width="840" alt="Avatar controls with Glasses, Hoodie, and Headphones selected on the wheel and in the list">

1. In VRChat’s [Action Menu](https://docs.vrchat.com/docs/osc-overview), turn on **OSC → Enabled**. Open **Avatars** in VRC Together or **Avatar controls** from the tray.
2. Pick switches on the wheel or in the list. **All toggles** includes every page and folder on this avatar, even during a search. To share avatar switching too, sign in to the same VRChat account and turn on **Allow avatar changes**.
3. Select **Create invite** and send the code privately. It expires in five minutes. Your friend opens **Join a friend**, pastes the code, and selects **Join**.
4. You’ll each see a six-digit number. Have your friend read theirs back to you. If it matches yours, click **Allow control**. A different number means you should cancel and send a fresh invite.

In **Expressions**, your friend can flip one switch or use **All on** and **All off**. Those buttons affect every page in the open folder or search results. **Stop** cancels the remaining changes.

For a different avatar, open **Avatars**, pick an upload or purchase and click **Change Into Avatar**. If both avatars have a switch called Hat, sharing Hat on the first one doesn’t share it on the second. The person wearing the avatar can pick new switches and click **Apply changes**.

The wheel shows [on/off parameters](https://docs.vrchat.com/docs/osc-avatar-parameters) that VRChat lets the app read and write. Folders follow parameter names. Custom menu art, sliders, and 3D previews aren’t available through OSC. If you changed avatars before creating the invite, select **Refresh avatar toggles**.

### Keep a friend connected

If you just want to try it out, leave **Remember this friend** off. You’ll have up to an hour together. Closing either Avatar controls window ends the session.

For a regular partner, check **Remember this friend** on both PCs. Whoever’s joining checks it before **Join**. The person wearing the avatar checks it before **Allow control**. Each Windows profile has room for one saved friend.

After that, you can both quit VRC Together and come back another day. Run the app on both PCs and start VRChat on the same account you used to share your avatar. With OSC enabled, your friend’s controls open automatically. They get the switches you picked for that avatar.

If you allowed [avatar changes](https://docs.vrchat.com/docs/vrchat-202542), your friend can still pick from your last saved list of uploads and purchases. Sign back in to VRC Together to refresh that list.

Choose **Pause** in the window or **End avatar session** in the tray. Control resumes when you reconnect, reopen the window or start VRChat again.

To end the connection, choose **Forget friend**. That deletes the link on this PC. You’ll need a new invite to pair again.

## Move from the earlier helpers

Quit the earlier helpers so they don’t open the same link twice. In **Settings**, choose **Import file** and select a helper’s `config.json`. The importer adds any saved friend, home, and supported preferences it finds. It ignores executable paths, saved database locations, and pending Steam changes.

Older single-friend `settings.json` files migrate automatically into your party list on startup. Check the saved link and the incoming invite switch before you start VRChat.

## Change where Steam starts VRChat

1. Save a home and sign in to Steam on this PC.
2. In **Settings**, select **Use shared home** and confirm the change.
3. Leave VRC Together running. The app waits while VRChat or another Steam game is open. You can select **Cancel change** while it waits.

VRC Together replaces the VRChat link in the launch options and leaves unrelated flags in place. If Steam is open, it asks Steam to shut down before writing and starts it again afterward.

To undo this, open VRChat’s properties in Steam and remove the `vrchat://` link from **Launch Options**. Removing a home in VRC Together leaves Steam’s options alone. The first edit also saves `localconfig.vdf.vrctogether.bak` beside the active account’s `localconfig.vdf`. A full restore can overwrite unrelated settings you’ve changed since then.

## Troubleshooting

| What you see | What to check |
| --- | --- |
| Waiting for VRChat | Launch VRChat on this PC and join an instance. |
| Invite party is unavailable | Check that you’re signed in, in a world, and have at least one active friend who isn’t already in your room. |
| Some party members skipped or failed | Members already in your instance are skipped automatically. On auto-invite, offline friends are skipped too. If VRChat rejects one user (for example, invites disabled or unfriended), VRC Together logs that member as Failed and continues through the rest of the party. |
| No redirect or incoming invite | Check that the sender is checked on your party board, **Open party invites** is on, and VRChat is writing a new `output_log_*.txt` file. VRChat may still ask you to confirm a move. |
| Steam change still pending | Check that you’re using the same Steam account and that all Steam games have closed. |
| Updates require a signed release | A local build has no update feed. Use a signed release build for automatic updates. |

If VRC Together reports a damaged settings file, select **Repair**. The app keeps the unreadable file as a backup and restores the last working settings it has in memory. If the app started with a damaged file, it uses defaults.

Quit VRC Together before changing its files. See [Privacy](privacy.md) for the settings folder.

# Set up VRC Together

A shared home points to one **instance**. You can give it any name you like. Only the link needs to match across everyone’s PC.

<img src="assets/home.png" width="464" alt="Shared home editor with the Use current instance button">

## Choose your features

Open **Settings** and select **Features**. Turning off **Party** stops invites. Turning off **Shared home** stops redirects and cancels a pending Steam change. It won’t undo a launch option you’ve already set in Steam.

Turning off **Avatar controls** ends the session and stops automatic reconnection. Your saved connection still works when you turn it back on. To remove the connection, open **Avatar controls** and choose **Forget friend**.

## Which link should I paste?

When you’re in a world, **Set home** starts with **Use current instance** selected. Check the name before saving. If your friends need an invitation or an access code, choose **Use a link** and paste the full launch link from VRChat.

Use the copy button beside the world name for a link to your current instance. **Copy link** beside your home copies the saved link instead.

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

Run VRC Together on both PCs. Only the person wearing the avatar needs VRChat open.

<img src="assets/avatar-controls.png" width="840" alt="Avatar controls with Glasses, Hoodie, and Headphones selected on the wheel and in the list">

1. In VRChat’s [Action Menu](https://docs.vrchat.com/docs/osc-overview), turn on **OSC → Enabled**. Open **Avatars** in VRC Together or **Avatar controls** from the tray.
2. Pick switches on the wheel or in the list. **All toggles** selects the whole avatar. Inside a folder or search, it selects just those matches across all pages. For avatar switching, sign in to the same account you’re using in VRChat and choose what to share under **Friend access**.
3. Select **Create invite** and send the code privately. It expires in five minutes. Your friend opens **Join a friend** and pastes the code. If you want to reconnect next time, have them check **Remember this friend** before they click **Join**.
4. Compare the six digits on both screens. If they differ, cancel and send a fresh invite. If they match and your friend requested automatic reconnection, you can check **Remember this friend** too. Click **Allow control** to start.

In **Expressions**, your friend can flip one switch or use **All on** and **All off**. Those buttons affect every page in the open folder or search results. **Stop** cancels the remaining changes.

### Choose which avatars your friend can use

Turn on **Owned avatars** for all your uploads and purchases. You can share public avatars separately.

1. Click the **Public avatars** label to open your list. Paste a VRChat avatar page link or an ID starting with `avtr_`, then click **Add**. If you’re wearing a public avatar, you can also choose **Add current avatar**.
2. Turn on the **Public avatars** switch to share the list. **Let friend add avatars** is a separate permission. It starts off. If you’re already connected, click **Apply changes**.
3. Your friend picks an avatar and clicks **Change Into Avatar** to switch. If you let them use **Add public avatar**, they can paste a link or ID too. Adding one leaves your current avatar on.

Only you can remove an avatar with the × beside its name. Use the copy button for its VRChat link. Edits to a shared list take effect right away and leave your VRChat favorites alone.

Toggle access follows the avatar. If two avatars have a Hat switch, sharing it on one doesn’t share it on the other.

The wheel groups [on/off parameters](https://docs.vrchat.com/docs/osc-avatar-parameters) by their OSC paths. VRC Together shares only switches it can read and write. It skips numeric controls such as sliders. OSC doesn’t include custom menu artwork or 3D previews. If you change avatars before creating an invite, select **Refresh avatar toggles**.

### Keep a friend connected

If either of you leaves **Remember this friend** off, access lasts up to one hour. Closing either Avatar controls window ends the session early.

If you both opt in, VRC Together remembers one friend per Windows profile. Next time, run the app on both PCs and start VRChat on the same account with OSC enabled. The controls reopen automatically with the switches you picked for that avatar.

Your friend can still use the last list of [uploads and purchases](https://docs.vrchat.com/docs/vrchat-202542) you shared. Sign back in to refresh that list or use public avatars. If you let your friend add avatars, that permission carries over too.

Choose **Pause** in the window or **End avatar session** in the tray. To change what your friend can do while you’re paused, choose **Edit access**, then **Save changes**. Control resumes when you reconnect, reopen the window or start VRChat again.

To remove the link from this PC, choose **Forget friend** and confirm. You’ll need a new invite to pair again.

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

# Set up VRC Together

Everything sits in one window with **Play**, **Avatars**, and **Settings** on the left (they move to a top bar when the window gets narrow). Closing the window leaves VRC Together running in the system tray along with any remembered avatar links.

## Saved homes

A shared home points to one VRChat **instance**. You can keep up to 8 homes under **Homes**, give each one any name you like, and click **Use** to pick which one is active. Only the link has to match across everyone's PC.

<img src="assets/home.png" width="464" alt="Add home dialog with Current world and Paste link options">

When you're in a world, **+ Add** starts on **Current world** and fills in the link for you. Check the name before you save. If your friends need an invite or an access code, pick **Paste link** and paste the full launch link from VRChat.

Hit **Open home** to join your active home (if VRChat is closed, VRC Together opens the game straight into that room). **Copy** next to a home copies its link, while **Copy link** beside the world name at the top of **Play** copies your current room. Any rooms you visited earlier in the same run appear under **Rejoin**.

VRC Together accepts these formats (replace the parts in angle brackets with your own IDs):

- `https://vrchat.com/home/launch?worldId=<world>&instanceId=<instance>`
- `vrchat://launch?id=<world>:<instance>`
- `<world>:<instance>`

A world ID starts with `wrld_`. Keep the whole instance ID, including anything after `~`. A world page by itself won't pick an instance. If someone sent a short link, open it in VRChat first and copy the full launch URL.

## Choose your features

Open **Settings** and look under **Features**. You can switch off **Party** to stop invites, or switch off **Shared home** to stop redirects and cancel a waiting Steam edit (a launch option already saved in Steam stays as it is).

If you turn off **Avatar controls**, live links close and automatic reconnect pauses, though your saved friends come right back when you turn it on again. Use **Forget** in **Avatars** if you want to remove a link for good.

## Add friends to your party

Click **+ Add** next to **Party** on **Play**.

- When signed in, search your VRChat friends list (friends currently in VRChat sort to the top, followed by web-active and offline friends) and click **Add** on as many people as you want, up to 24 saved friends.
- To pick someone with the keyboard, press the down arrow in the search box, move to their name, then press Enter or Space. If only one name matches, press Enter in the search box to add them.
- Click **Added** and confirm to remove someone from your party board. They stay on your VRChat friends list.
- Signed in or signed out, you can always add someone by pasting `https://vrchat.com/home/user/<user>` or a full `usr_` ID. The name you type is just a local label.
- Checked friends are the ones active for your current session. Your regulars stay on the board even when unchecked, and manual invites, world-change invites, **Open party invites**, and **Auto-invite requests** only apply to people who are checked.

When you're signed in, each row shows live status (`Here`, `In VRChat`, `Online`, `Traveling`, or `Offline`). You can **Invite** someone to your world, **Join** a friend in a joinable room, or click **Ask** to send an invite request when they're in a private room. If an instance queue opens for you, a banner shows up at the top of **Play** so you can jump right in.

## Sign in to VRChat

<img src="assets/sign-in.png" width="464" alt="Sign in to VRChat dialog with username, password, and QR code options">

Click your account button at the bottom of the left sidebar (or **Sign in** under **Settings**) and enter your VRChat username or email and password. If VRChat asks for two-factor verification, enter the 6-digit authenticator or email code, or switch to a recovery code if offered.

You can also click **Use QR code** to scan with a phone or device already signed in to VRChat, or click **Open browser** to approve the code in your browser. Treat both the QR code and the text code as private, and cancel if you didn't start the request.

Use **Get new code** if a QR code expires. When VRChat rate-limits sign-in, wait until the timer runs out before trying again. Your homes and log-based incoming invites keep working in the meantime.

## Share avatar controls

Run VRC Together on both PCs. Only the person wearing the avatar needs VRChat open.

<img src="assets/avatar-controls.png" width="840" alt="Avatars tab showing the Action Menu wheel, Looks presets, and expression controls">

1. In VRChat's [Action Menu](https://docs.vrchat.com/docs/osc-overview), turn on **OSC → Enabled**. Open **Avatars** in VRC Together or from the tray menu.
2. Open **Share my avatar** (or **+ Pair** when you already have someone linked) and select controls on the wheel or in the list. **All controls** grabs the whole avatar, or just the open folder or search matches. For avatar switching, sign in with the same VRChat account you're wearing and pick what to share under **Access**.
3. Click **Create invite** and send the five-minute code to your friend. They open **Join a friend**, paste it in, and check **Remember** if they want automatic reconnect next time.
4. Check that the six digits match on both screens. If they don't, cancel and make a new invite. If they match and your friend wants to keep the link, check **Remember** on your side too and click **Allow**.

On the **Expressions** tab, your friend gets VRChat's Action Menu layout: toggles, radial dials, 2D puppets, hold buttons, and folders next to a searchable list. **All on** and **All off** apply across the open folder or search results, and **Stop** cancels any changes still going out.

### Save looks and restore your outfit

Above the list on **Expressions**, the **Looks** bar lets you save your current shared toggles and parameters as a named preset (up to 24 per avatar). Either of you can click a look chip to put that whole outfit on at once, or click the × button to remove it.

When a friend connects, VRC Together also saves a starting snapshot of your controls. Click **Restore** at any time to put your avatar back the way it started.

### Choose which avatars your friend can use

Under **Access**, turn on **Owned avatars** to share your uploads and purchases. You can share public avatars on their own:

1. Open your **Public avatars** list. Paste a VRChat avatar link or an `avtr_` ID and click **Add**, or click **Add current** if you're wearing a public avatar.
2. Turn on **Public avatars** to share that list. **Let friend add avatars** is a separate switch and starts off.
3. On the **Avatars** sub-tab, your friend picks an avatar and clicks **Wear** to switch. If you let them add public avatars, they can paste a link or ID too, and adding one won't switch your avatar right away.

Only the wearer can remove avatars from the list, and edits apply immediately without touching your VRChat favorites. Shared controls are tracked per avatar, so unlocking a Hat switch on one avatar won't unlock it on another.

### Remember multiple friends and pair both ways

Without **Remember**, a session lasts up to one hour. With **Remember** checked on both PCs, VRC Together keeps up to 6 friends saved per Windows account and runs up to 4 links at once in the tray, even when the window is closed. You can pair both ways with the same friend so you control each other's avatars, and switch between links using the pills at the top of **Avatars**.

Next time, open VRC Together on both PCs and start VRChat on the same account with OSC enabled. Your remembered links come back on their own.

Your friend can still use the last list of [uploads and purchases](https://docs.vrchat.com/docs/vrchat-202542) you shared. Sign back in if you need to refresh that list or use public avatars.

Under **Access**, you'll also see two opt-in room switches: **Sync home** lets **Sync** on **Play** push your active home to that friend, and **Follow friend** opens their new world when they move. Both stay off until you turn them on.

Click **Pause** in the top bar (or **Pause avatar links** in the tray) to pause active sharing for a bit, or click **Forget** to remove a saved link from this PC.

## Move from the earlier helpers

Close the old helper scripts before switching over so both tools don't open the same link twice. Under **Settings**, click **Import file** and select an old `config.json`. It imports your saved friend, home, and supported switches while ignoring executable paths, database paths, and pending Steam edits.

Older single-friend and single-home `settings.json` files migrate on startup. Check your saved home and incoming invite switch before you launch VRChat.

## Change where Steam starts VRChat

1. Save a home and sign in to Steam on this PC.
2. In **Settings**, click **Use shared home** and confirm.
3. Leave VRC Together running. It waits until VRChat and any other Steam games close, and you can click **Cancel change** while it waits.

VRC Together only replaces the VRChat link in your launch options and leaves other flags alone. If Steam is open, it asks Steam to close before writing `localconfig.vdf` and starts Steam back up afterward.

To remove the Steam launch option, open VRChat's properties in Steam and take the `vrchat://` link out of **Launch Options**. Deleting a home in VRC Together won't touch Steam. On the first edit, the app also saves `localconfig.vdf.vrctogether.bak` next to your account's `localconfig.vdf`; restoring that whole file can overwrite other Steam changes you made after.

## Troubleshooting

| What you see | What to check |
| --- | --- |
| Waiting for VRChat | Launch VRChat on this PC and join an instance, or click **Open home** to start VRChat into your active home. |
| Invite party is unavailable | Check that you're signed in, in a world, and have at least one active friend who isn't already in your room. |
| Some party members skipped or failed | Members already in your instance are skipped automatically. On auto-invite, offline friends are skipped too. If VRChat rejects one user (for example, invites disabled or unfriended), VRC Together logs that member as Failed and continues through the rest of the party. |
| No redirect or incoming invite | Check that the sender is checked on your party board, **Open party invites** is on, and VRChat is writing a new `output_log_*.txt` file. VRChat may still ask you to confirm a move. |
| Steam change still pending | Check that you're using the same Steam account and that all Steam games have closed. |
| Updates require a signed release | A local build has no update feed. Use a signed release build for automatic updates. |

If VRC Together says your settings file is damaged, click **Repair**. The app moves the bad file aside as a backup and writes back the last working settings from memory (or defaults if it couldn't read the file on startup).

Quit VRC Together before changing its files by hand. See [Privacy](privacy.md) for the settings folder.

# Set up VRC Together

Use **Play** for rooms and invites, **Avatars** for shared controls and the gear for **Settings**. Closing the window leaves VRC Together in the tray.

## Saved homes

A home is one VRChat instance. You can save up to eight. Friends can use different names for the same link.

<img src="assets/home.png" width="464" alt="Add home dialog with Current world and Paste link options">

Click **Set home**. Choose **Current world** to save the room you’re in, or **Paste link** to use a full launch URL.

Click the home name to see your saved rooms. Pin one to make it active, or use **Open** to visit it once. **Add home**, **Edit home** and **Sync home** are in the same list.

**Open home** changes to **Launch home** when VRChat is closed. Use the copy button beside the room you want to share. **Rejoin** opens the last room you left.

VRC Together accepts these formats (replace the parts in angle brackets with your own IDs):

- `https://vrchat.com/home/launch?worldId=<world>&instanceId=<instance>`
- `vrchat://launch?id=<world>:<instance>`
- `<world>:<instance>`

A world ID starts with `wrld_`. Keep the whole instance ID, including anything after `~`. A world page by itself won't pick an instance. If someone sent a short link, open it in VRChat first and copy the full launch URL.

## Choose your features

Under **Settings** → **Features**, turn off **Party** to stop invites. Turning off **Homes** stops redirects and cancels any pending Steam change. Steam keeps launch options you’ve already saved.

If you switch off **Avatars**, your friends lose access until you switch it back on. To unpair just one friend, select their name at the top of **Avatars** and open the connection settings beside **Pause**, then **Forget friend**.

## Add friends to your party

On **Play**, click **Add friends**. Once you have someone on the list, use **+** beside **Party** to add more people.

- When signed in, search your VRChat friends list (friends currently in VRChat sort to the top, followed by web-active and offline friends) and click **Add** on as many people as you want, up to 24 saved friends.
- To pick someone with the keyboard, press the down arrow in the search box, move to their name, then press Enter or Space. If only one name matches, press Enter in the search box to add them.
- Click **Added** and confirm to remove someone from your party board. They stay on your VRChat friends list.
- Signed in or signed out, you can always add someone by pasting `https://vrchat.com/home/user/<user>` or a full `usr_` ID. The name you type is just a local label.
- Check the names you want to include. **Invite on world change** lasts until VRChat closes. **Open party invites** and **Invite friends who ask** are under **Settings** → **Play**.

Click a name to edit or remove it. **Invite** asks a friend to come to your room. **Join** takes you to theirs. If you need an invite, click **Ask**.

## Sign in to VRChat

<img src="assets/sign-in.png" width="464" alt="Sign in to VRChat dialog with username, password, and QR code options">

Click **Sign in** at the top right. Enter your username or email and password, then the verification code if VRChat asks for one.

You can also click **Use QR code** to scan with a phone or device already signed in to VRChat, or click **Open browser** to approve the code in your browser. Treat both the QR code and the text code as private, and cancel if you didn't start the request.

Use **Get new code** if a QR code expires. When VRChat rate-limits sign-in, wait until the timer runs out before trying again. Your homes and log-based incoming invites keep working in the meantime.

## Share avatar controls

Run VRC Together on both PCs. Only the person wearing the avatar needs VRChat open.

<img src="assets/avatar-controls.png" width="840" alt="Avatars tab showing the Action Menu wheel, Looks presets, and expression controls">

1. In VRChat's [Action Menu](https://docs.vrchat.com/docs/osc-overview), turn on **OSC → Enabled**. Open **Avatars** in VRC Together or from the tray menu.
2. Click **Share my avatar**, then **Choose controls**. If you’re already paired, use the add friend button at the top. Pick the toggles you want to share. **All matching** includes results on other pages.
3. Choose **Create invite** and send the five-minute code to your friend. They click **Join a friend**, paste the code and choose **Join**.
4. Compare the six digits on both screens. If they match, choose **Allow control**. If they don’t, cancel and make a new invite.

Press Ctrl+F or click the list button to search the controls. Use the arrow keys to move around the wheel and Esc to go back. Sign in with the same VRChat account to share avatars.

### Save looks and restore your outfit

Open **Looks** → **Save look** to name an outfit. Click its name to wear it again. Either of you can save up to 24 looks per avatar. To delete one, choose **Looks** → **Remove a look**.

Choose **Looks** → **Restore original** to go back to what you had on when your friend joined. It only shows up once something's changed.

### Choose which avatars your friend can use

Turn on **Owned avatars** under **Access** if you want your friend to be able to pick from your uploads and purchases. You can share public avatars separately.

1. Open your **Public avatars** list. Paste a VRChat avatar link or an `avtr_` ID and click **Add**, or click **Add current avatar** if you're wearing a public avatar.
2. Turn on **Public avatars** to share that list. **Let friend add avatars** is a separate switch and starts off.
3. Your friend picks an avatar in **Library** and clicks **Change avatar**. Adding an avatar to the list won’t put it on.

Only the wearer can remove avatars from the list. Changes take effect right away and leave your VRChat favorites alone. Each avatar has its own toggle selection unless you turn on **All toggles on every avatar**.

### Remember multiple friends and pair both ways

Leave **Remember friend** on if you want to connect again without sending another code. Both of you have to agree. Otherwise the link expires after an hour.

To control each other's avatars, swap roles and pair again. You can save six links on this Windows account and keep four open at once. Switch friends at the top of **Avatars**.

Next time, open VRC Together on both PCs and start VRChat on the same account with OSC enabled. Your remembered links come back on their own.

Your friend can still use the last list of [uploads and purchases](https://docs.vrchat.com/docs/vrchat-202542) you shared. Sign back in if you need to refresh that list or use public avatars.

Open the connection settings beside **Pause**. If you both turn on **Sync shared home**, either of you can send the other a home link. **Share and follow world changes** sends a link when you change rooms and opens your friend’s link when they move. Both options start off.

Click **Pause** to disconnect or **Pause avatar links** in the tray to pause all links. **Resume** reconnects a paused friend.

## Move from the earlier helpers

Close the old helper scripts before switching over so both tools don't open the same link twice. Under **Settings**, click **Import settings** and select an old `config.json`. It imports your saved friend, home, and supported switches while ignoring executable paths, database paths, and pending Steam edits.

Older single-friend and single-home `settings.json` files migrate on startup. Check your saved home and incoming invite switch before you launch VRChat.

## Change where Steam starts VRChat

1. Save a home and sign in to Steam on this PC.
2. Under **Settings** → **Startup**, click **Set to home** next to **Steam launch** and confirm.
3. Leave VRC Together running. It waits until VRChat and any other Steam games close, and you can click **Cancel** while it waits.

VRC Together only replaces the VRChat link in your launch options and leaves other flags alone. If Steam is open, it asks Steam to close before writing `localconfig.vdf` and starts Steam back up afterward.

Removing a saved home leaves Steam alone. To undo the change in Steam, right-click VRChat in your library, open **Properties** and delete just the `vrchat://` link from **Launch Options**. There's a backup named `localconfig.vdf.vrctogether.bak` next to `localconfig.vdf`. Restoring it also undoes any Steam settings you changed since that first backup.

## Troubleshooting

| What you see | What to check |
| --- | --- |
| Waiting for VRChat | Launch VRChat on this PC and join an instance, or click **Launch home** to start VRChat into your active home. |
| Invite party is unavailable | Check that you're signed in, in a world, and have at least one active friend who isn't already in your room. |
| Some party members skipped or failed | Members already in your instance are skipped automatically. On auto-invite, offline friends are skipped too. If VRChat rejects one user (for example, invites disabled or unfriended), VRC Together logs that member as Failed and continues through the rest of the party. |
| No redirect or incoming invite | Check that the sender is checked on your party board, **Open party invites** is on, and VRChat is writing a new `output_log_*.txt` file. VRChat may still ask you to confirm a move. |
| Steam change still pending | Check that you're using the same Steam account and that all Steam games have closed. |
| Updates require a signed release | A local build has no update feed. Use a signed release build for automatic updates. |

If VRC Together says your settings file is damaged, click **Repair**. The app moves the bad file aside as a backup and writes back the last working settings from memory (or defaults if it couldn't read the file on startup).

Quit VRC Together before changing its files by hand. See [Privacy](privacy.md) for the settings folder.

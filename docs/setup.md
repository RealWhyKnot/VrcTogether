# Set up VRC Together

Sign in with your VRChat account when starting the app. **Play** will handle worlds and party invites, **Avatars** will handle shared controls, and the gear icon opens **Settings**.

## Saved homes

A home is one VRChat instance. You can save up to eight. Friends can use different names for the same link.

<img src="assets/home.png" width="464" alt="Add home dialog with Current world and Paste link options">

Hit **Set home**, then either save the room you’re currently in with **Current world** or drop a full launch URL into **Paste link**.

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

- Search your VRChat friends list (friends currently in VRChat sort to the top, followed by web-active and offline friends) and click **Add** on as many people as you want, up to 24 saved friends.
- To pick someone with the keyboard, press the down arrow in the search box, move to their name, then press Enter or Space. If only one name matches, press Enter in the search box to add them.
- Click **Added** and confirm to remove someone from your party board. They stay on your VRChat friends list.
- You can also add someone by pasting `https://vrchat.com/home/user/<user>` or a full `usr_` ID. The name you type is just a local label.
- Check the names you want to include. **Invite on world change** lasts until VRChat closes. **Open party invites** and **Invite friends who ask** are under **Settings** → **Play**.

Click a name to edit or remove it. **Invite** asks a friend to come to your room. **Join** takes you to theirs. If you need an invite, click **Ask**.

## Sign in to VRChat

<img src="assets/sign-in.png" width="464" alt="Sign in to VRChat dialog with username, password, and QR code options">

VRC Together opens on the VRChat sign-in screen until you sign in. Enter your VRChat username or email and password, then enter the verification code if your account uses two-factor authentication.

You can also click **Use QR code** to scan with a phone or device already signed in to VRChat, or click **Open browser** to approve the code in your browser. Treat both the QR code and the text code as private, and switch back to password sign-in if you didn't start the request.

If a QR code expires, click **Get new code**. If VRChat rate limits your sign in, you will have to wait for the timer to finish before trying again. You can quit the app by clicking **Quit** or closing the window.

## Share avatar controls

Run VRC Together on both PCs. Only the person wearing the avatar needs VRChat open.

<img src="assets/avatar-controls.png" width="840" alt="Avatars tab showing the Action Menu wheel, Looks presets, and expression controls">

1. In VRChat's [Action Menu](https://docs.vrchat.com/docs/osc-overview), turn on **OSC → Enabled**. Open **Avatars** in VRC Together or from the tray menu.
2. Click **Share my avatar**, then **Choose controls** (or use the add-friend button up top if you already have someone paired). Pick the switches or expressions you want to share; **All matching** covers results on other pages too.
3. Choose **Create invite** and send the five-minute code to your friend. They click **Join a friend**, paste the code and choose **Join**.
4. Compare the six digits on both screens. If they match, choose **Allow control**. If they don’t, cancel and make a new invite.

Press Ctrl+F or click the list button to search the controls. Use the arrow keys to move around the wheel and Esc to go back. Make sure VRC Together is signed in with the same VRChat account that's running the game.

### Save looks and restore your outfit

Open **Looks** → **Save look** to name an outfit. Click its name to wear it again. Either of you can save up to 24 looks per avatar. To delete one, choose **Looks** → **Remove a look**.

Choose **Looks** → **Restore original** to go back to what you had on when your friend joined. It only shows up once something's changed.

### Choose which avatars your friend can use

Turn on **All your avatars** under **Access** to share your uploads, purchases, and public VRChat favorites. You can share a separate public avatars list too.

1. Open your **Public avatars** list. Paste a VRChat avatar link or an `avtr_` ID and click **Add**, or click **Add current avatar** if you're wearing a public avatar.
2. Turn on **Public avatars** to share that list. **Let friend add avatars** is a separate switch and starts off.
3. Your friend picks an avatar in **Library** and clicks **Change avatar**. Adding an avatar to the list won’t put it on.

Only the wearer can remove avatars from the list. Changes take effect right away and leave your VRChat favorites alone. Each avatar has its own toggle selection unless you turn on **All expressions**.

### Avatar height, quick sharing, and VRChat OSC controls

Under **Access**, click **Avatars & expressions** to share all expressions, all your avatars (uploads, purchases, and VRChat favorites), and public avatars in one step. Click **Allow all** to include the extra VRChat OSC controls too. Every switch starts off, and you can also flip individual switches for **Avatar height**, **Chatbox**, **Movement & actions**, **Microphone mute**, and **User camera & dolly**.

While a session is live, changes take effect as soon as you flip a switch. For remembered friends, the same quick buttons and switches appear right on the waiting and paused screen so you can adjust access even when VRChat is closed.

Your friend gets those controls on the **Controls** tab. Turn a switch off or disconnect mid-press and VRC Together immediately stops any held movement input or chatbox typing state so nothing gets stuck.

### Remember multiple friends and pair both ways

Leave **Remember friend** on if you want to connect again without sending another code. Both of you have to agree. Otherwise the link expires after an hour.

To control each other's avatars, swap roles and pair again. You can save six links on this Windows account and keep four open at once. Switch friends at the top of **Avatars**.

Next time, open VRC Together on both PCs and start VRChat on the same account with OSC enabled. Your remembered links come back on their own.

Your friend can still use the last list of [uploads, purchases](https://docs.vrchat.com/docs/vrchat-202542), and public VRChat favorites you shared while VRChat stays open.

Open the connection settings beside **Pause**. If you both turn on **Sync shared home**, either of you can send the other a home link. **Share and follow world changes** sends a link when you change rooms and opens your friend’s link when they move. Both options start off.

Click **Pause** to disconnect or **Pause avatar links** in the tray to pause all links. **Resume** reconnects a paused friend.

## Move from the earlier helpers

Close the old helper scripts before switching over so both tools don't open the same link twice. Under **Settings**, click **Import settings** and select an old `config.json`. It imports your saved friend, home, and supported switches while ignoring executable paths, database paths, and pending Steam edits.

Older single-friend and single-home `settings.json` files migrate on startup. Check your saved home and incoming invite switch before you launch VRChat.

## Change where Steam starts VRChat

### Launch with VRChat

Under **Settings** → **Startup**, turn on **Launch with VRChat** so Steam starts VRC Together alongside VRChat and exits it once the game closes. Turning it on switches off **Start with Windows** so the app doesn't sit in the tray when you aren't playing.

Closing the window while VRChat is closed exits VRC Together unless **Start with Windows** is on or a Steam change is still waiting.

VRC Together doesn't write to `localconfig.vdf` until VRChat and any other Steam games are finished shutting down. When it does, it will copy the original into `localconfig.vdf.vrctogether.bak`, not touch your other flags or shared home link, and only apply its own wrapper. If you turn **Launch with VRChat** back off, it will remove only the wrapper.

### Set VRChat launch parameters

1. Save a home and sign in to Steam on this PC.
2. Under **Settings** → **Startup**, click **Set to home** next to **Launch parameters** and confirm.
3. Leave VRC Together running. It waits until VRChat and any other Steam games close, and you can click **Cancel** while it waits.

VRC Together only replaces the VRChat link in your launch options and leaves other flags alone. If Steam is open, it asks Steam to close before writing `localconfig.vdf` and starts Steam back up afterward.

Deleting your saved home won't affect Steam. If Steam has a `vrchat://` link set, you'll see **Clear** next to **Launch parameters** in **Settings** → **Startup**, which will delete it for you. A backup called `localconfig.vdf.vrctogether.bak` will exist alongside `localconfig.vdf` but restoring that will wipe any Steam changes you've made since the original backup.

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

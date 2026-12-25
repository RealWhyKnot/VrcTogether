"use strict";

const byId = id => document.getElementById(id);
const switches = ["autoInvite", "openInvites", "redirectHome", "showOnLaunch", "startWithWindows", "autoUpdates"];
const MAX_PARTY = 24;
const busy = new Set();
let state;
let editing;
let editingFriendId = null;
let onConfirm;
let confirmToken = 0;
let returnToEditor = false;
let copyTimer;
let loginStarted = false;
let qrMode = false;
let twoFactorChoice = null;
let lastLoginMode = "password";
let lastCode = "";

function text(id, message) {
  const el = byId(id);
  const value = message || "";
  if (el.textContent !== value) el.textContent = value;
  if (el.classList.contains("clip")) el.title = value;
}

function notice(id, value) {
  text(id, value?.text);
  byId(id).classList.toggle("error", !!value?.error);
}

function visible(id, show) {
  byId(id).hidden = !show;
}

function control(id, label, disabled = false) {
  text(id, label);
  byId(id).disabled = disabled || busy.has(id);
}

function render(next) {
  state = next;
  const s = next.settings;
  const friends = s.friends || [];
  const home = s.home;
  if (!byId("loading").hidden) {
    visible("loading", false);
    visible("session", true);
  }
  text("world", next.world || (next.running ? "Joining a world…" : "VRC Together"));
  text("presence", presenceText(next));
  renderParty(next);
  text("homeName", home?.name || "Shared home");
  visible("editHome", home);
  visible("copy", home);
  visible("current", editing === "home" && next.worldLink && !next.atHome);
  byId("openHome").classList.toggle("end", !home);
  const loginLabel = next.signingOut ? "Signing out…" : next.authBusy ? "Signing in…" : "Sign in";
  if (friends.length === 0) {
    control("invite", "Add friends");
  } else if (next.sending) {
    const label = next.inviteProgress
      ? `Cancel (${next.inviteProgress.current}/${next.inviteProgress.total})`
      : "Sending…";
    control("invite", label, !next.inviteProgress);
  } else if (!next.account) {
    control("invite", loginLabel, next.authBusy);
  } else if (next.activeCount === 0) {
    control("invite", "Select friends", true);
  } else {
    control("invite", next.activeCount === 1 ? "Invite now" : "Invite party", !next.canInvite);
  }
  control("openHome", !home ? "Set home" : next.opening ? "Opening…" : "Open home",
    !!home && (!next.running || next.atHome || next.opening));
  const values = { ...s, autoInvite: next.autoInvite, startWithWindows: next.startup };
  const unavailable = { autoInvite: !next.canAuto, openInvites: friends.length === 0, redirectHome: !home };
  for (const id of switches) {
    byId(id).checked = values[id];
    byId(id).disabled = !!unavailable[id] || busy.has(id);
  }
  notice("feedback", next.feedback);
  visible("recovery", !!next.configError);
  text("configError", next.configError);
  visible("repair", next.canRepair);
  text("account", next.account || "VRChat account");
  text("accountError", next.accountError);
  control("sign", next.account ? "Sign out" : loginLabel, next.authBusy);
  const queued = !!s.pendingSteamUser;
  control("steam", !home ? "Set home" : next.steamBusy ? "Applying…" : queued ? "Cancel change" : "Use shared home", next.steamBusy);
  notice("steamStatus", next.steamMessage || (queued ? { text: "Waiting for Steam games to close." } : null));
  const u = next.update;
  text("version", "Version " + u.version);
  visible("updateShortcut", !!u.ready);
  visible("checkUpdate", u.available);
  visible("updateOption", u.available);
  control("checkUpdate", u.busy ? "Checking…" : u.ready ? "Update and restart" : "Check for updates",
    u.busy || (!!u.ready && (next.running || next.steamBusy)));
  text("updateStatus", !u.available ? "Updates require a signed release." : u.ready ?
    (next.running ? "Close VRChat to install version " : "Ready to install version ") + u.ready + "." : u.message);
  if (byId("login").open) renderLogin(next);
  if (byId("picker").open) renderPicker(next);
}

function activeTwoFactorMethod(methods) {
  if (!Array.isArray(methods) || methods.length === 0) return null;
  if (twoFactorChoice && methods.includes(twoFactorChoice)) return twoFactorChoice;
  return methods[0];
}

function renderLogin(next) {
  if (next.account) {
    loginStarted = false;
    qrMode = false;
    twoFactorChoice = null;
    byId("loginPass").value = "";
    byId("twoFactorCode").value = "";
    byId("login").close();
    return;
  }
  const methods = Array.isArray(next.twoFactor) && next.twoFactor.length > 0 ? next.twoFactor : null;
  const data = next.approval;
  if (qrMode && !next.authBusy && !data && next.accountError) {
    qrMode = false;
    loginStarted = false;
  }
  const mode = methods ? "twoFactor" : (qrMode || !!data) ? "qr" : "password";
  visible("loginForm", mode === "password");
  visible("twoFactorForm", mode === "twoFactor");
  visible("approval", mode === "qr");

  if (mode === "password") {
    control("loginSubmit", next.authBusy ? "Signing in…" : "Sign in", next.authBusy);
    byId("useQr").disabled = next.authBusy;
  } else if (mode === "twoFactor") {
    const method = activeTwoFactorMethod(methods);
    twoFactorChoice = method;
    const isOtp = method === "otp";
    const isEmail = method === "emailOtp";
    text("twoFactorHint", isEmail
      ? "Enter the 6-digit code sent to your email."
      : isOtp
        ? "Enter one of your 8-character recovery codes."
        : "Enter the 6-digit code from your authenticator app.");
    text("twoFactorLabel", isEmail ? "Email code" : isOtp ? "Recovery code" : "Authenticator code");
    const input = byId("twoFactorCode");
    input.placeholder = isOtp ? "XXXX-XXXX" : "000000";
    input.inputMode = isOtp ? "text" : "numeric";
    const canSwitch = methods.includes("totp") && methods.includes("otp");
    visible("switchTwoFactor", canSwitch);
    if (canSwitch) text("switchTwoFactor", isOtp ? "Use authenticator" : "Use recovery code");
    control("verifySubmit", next.authBusy ? "Verifying…" : "Verify", next.authBusy);
    byId("twoFactorBack").disabled = next.authBusy;
  } else {
    const waiting = !data && next.authBusy;
    visible("qrStatus", waiting);
    visible("qrBox", !!data);
    visible("openBrowser", !!data);
    byId("qrCancel").classList.toggle("end", !data);
    byId("usePassword").disabled = next.authBusy && !data;
  }

  text("loginNotice", next.accountError);
  if (mode !== lastLoginMode) {
    lastLoginMode = mode;
    if (mode === "twoFactor") byId("twoFactorCode").focus();
    else if (mode === "password" && byId("login").open) byId("loginUser").focus();
  }
  if (!data || lastCode === data.userCode) return;
  lastCode = data.userCode;
  text("code", data.userCode);
  const canvas = byId("qr");
  const ctx = canvas.getContext("2d");
  const width = Math.sqrt(data.pixels.length);
  const scale = Math.floor(canvas.width / (width + 8));
  if (!Number.isInteger(width) || width <= 0 || scale < 1) return;
  const inset = Math.floor((canvas.width - width * scale) / 2);
  ctx.fillStyle = "white";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "black";
  data.pixels.forEach((bit, i) => {
    if (bit) ctx.fillRect(inset + (i % width) * scale, inset + Math.floor(i / width) * scale, scale, scale);
  });
}

async function act(action, key, errorId = "error", controlEl = null) {
  if (busy.has(key)) return false;
  busy.add(key);
  text(errorId, "");
  const button = controlEl || byId(key);
  const hadFocus = button && document.activeElement === button;
  const savedFocusKey = hadFocus ? button.dataset?.focusKey || null : null;
  if (button) button.disabled = true;
  try {
    const next = await window.__TAURI__.core.invoke("dispatch", { action });
    render(next);
    return true;
  } catch (error) {
    text(errorId, typeof error === "string" ? error : "Couldn’t reach VRC Together. Reopen the app.");
    byId(errorId).scrollIntoView({ block: "nearest" });
    return false;
  } finally {
    busy.delete(key);
    if (button) button.disabled = false;
    if (state) render(state);
    if (savedFocusKey) restoreFocus(savedFocusKey);
    else if (hadFocus && button && button.isConnected && document.activeElement === document.body) button.focus();
  }
}

function settings(open) {
  visible("session", !open);
  visible("preferences", open);
  text("error", "");
  window.scrollTo(0, 0);
  byId(open ? "back" : "settings").focus({ preventScroll: true });
}

function login() {
  loginStarted = false;
  qrMode = false;
  twoFactorChoice = null;
  lastLoginMode = "password";
  lastCode = "";
  byId("loginPass").value = "";
  byId("twoFactorCode").value = "";
  byId("loginUser").removeAttribute("aria-invalid");
  byId("loginPass").removeAttribute("aria-invalid");
  byId("twoFactorCode").removeAttribute("aria-invalid");
  text("loginError", "");
  text("loginNotice", "");
  renderLogin(state);
  byId("login").showModal();
  if (lastLoginMode === "twoFactor") byId("twoFactorCode").focus();
  else if (lastLoginMode === "password") byId("loginUser").focus();
}

function setManualOpen(open) {
  visible("manualForm", open);
  byId("manualToggle").setAttribute("aria-expanded", open ? "true" : "false");
}

function openPicker() {
  text("pickerError", "");
  text("manualError", "");
  byId("friendSearch").value = "";
  byId("manualValue").value = "";
  byId("manualValue").removeAttribute("aria-invalid");
  byId("manualName").value = "";
  setManualOpen(!state.account);
  visible("manualToggle", !!state.account);
  renderPicker(state);
  byId("picker").showModal();
  if (state.account) {
    byId("friendSearch").focus();
    act({ kind: "loadFriends", refresh: false }, "refreshFriends", "pickerError");
  } else {
    byId("manualValue").focus();
  }
}

function editFriend(id) {
  const current = (state.settings.friends || []).find(f => f.id === id);
  if (!current) return;
  editing = "friend";
  editingFriendId = id;
  text("editorTitle", "Edit friend");
  text("valueLabel", "Profile link or user ID");
  const input = byId("value");
  input.placeholder = "https://vrchat.com/home/user/…";
  input.value = current.id;
  input.title = input.value;
  input.removeAttribute("aria-invalid");
  byId("nickname").value = current.name || "";
  byId("nickname").title = current.name || "";
  visible("remove", true);
  visible("current", false);
  text("fieldError", "");
  text("save", "Save");
  byId("editor").showModal();
  input.focus();
  input.select();
}

function editHome() {
  editing = "home";
  editingFriendId = null;
  const current = state.settings.home;
  text("editorTitle", current ? "Edit shared home" : "Set shared home");
  text("valueLabel", "Instance link or location");
  const input = byId("value");
  input.placeholder = "https://vrchat.com/home/launch?…";
  input.value = current?.link || "";
  input.title = input.value;
  input.removeAttribute("aria-invalid");
  byId("nickname").value = current?.name || "";
  byId("nickname").title = current?.name || "";
  visible("remove", !!current);
  visible("current", state.worldLink && !state.atHome);
  text("fieldError", "");
  text("save", current ? "Save" : "Set home");
  byId("editor").showModal();
  input.focus();
  input.select();
}

function confirmAction(title, message, button, action, reopen = false, contextLabel = null) {
  confirmToken += 1;
  returnToEditor = reopen;
  text("confirmTitle", title);
  const defaults = {
    signOut: state.account,
    queueSteam: state.settings.home?.name || "Shared home",
    removeFriend: "This friend",
    removeHome: state.settings.home?.name || "Shared home",
    repair: "Keep the last working settings",
    import: "Party and shared home"
  };
  const icon = ["signOut", "removeFriend"].includes(action.kind) ? "user" : ["import", "repair"].includes(action.kind) ? "settings" : "home";
  byId("target").querySelector("use").setAttribute("href", "#glyph-" + icon);
  text("context", contextLabel || defaults[action.kind]);
  text("consequence", message);
  text("confirm", button);
  text("confirmError", "");
  onConfirm = action;
  byId("confirmation").showModal();
}

function click(id, fn) {
  byId(id).addEventListener("click", fn);
}

for (const id of ["value", "nickname", "manualValue", "manualName"]) {
  byId(id).addEventListener("input", event => { event.target.title = event.target.value; });
}
byId("friendSearch").addEventListener("input", () => { if (state) renderPicker(state); });

click("settings", () => settings(true));
click("back", () => settings(false));
click("addFriend", openPicker);
click("manualToggle", () => {
  const open = byId("manualForm").hidden;
  setManualOpen(open);
  if (open) byId("manualValue").focus();
});
click("refreshFriends", () => act({ kind: "loadFriends", refresh: true }, "refreshFriends", "pickerError"));
click("pickerLogin", () => {
  byId("picker").close();
  login();
});
click("editHome", editHome);
click("quit", () => act({ kind: "quit" }, "quit"));
click("invite", () => {
  if ((state.settings.friends || []).length === 0) openPicker();
  else if (state.sending && state.inviteProgress) act({ kind: "cancelInvite" }, "invite");
  else if (!state.account) login();
  else act({ kind: "invite", id: null }, "invite");
});
click("openHome", () => {
  if (!state.settings.home) editHome();
  else act({ kind: "openHome" }, "openHome");
});

byId("manualForm").addEventListener("submit", async event => {
  event.preventDefault();
  const profile = byId("manualValue").value.trim();
  const name = byId("manualName").value.trim();
  if (!profile) {
    byId("manualValue").setAttribute("aria-invalid", "true");
    text("manualError", "Paste a VRChat profile link or user ID.");
    byId("manualValue").focus();
    return;
  }
  const ok = await act({ kind: "addFriend", profile, name }, "manualAdd", "manualError");
  byId("manualValue").setAttribute("aria-invalid", ok ? "false" : "true");
  if (ok) {
    byId("manualValue").value = "";
    byId("manualName").value = "";
    if (!state.account) byId("picker").close();
    else byId("manualValue").focus();
  } else {
    byId("manualValue").focus();
  }
});

byId("editForm").addEventListener("submit", async event => {
  event.preventDefault();
  const value = byId("value").value.trim();
  const name = byId("nickname").value.trim();
  if (!value) {
    byId("value").setAttribute("aria-invalid", "true");
    text("fieldError", editing === "friend" ? "Paste a VRChat profile link or user ID." : "Paste a VRChat instance link or world ID.");
    byId("value").focus();
    return;
  }
  const action = editing === "friend"
    ? { kind: "editFriend", current: editingFriendId, profile: value, name }
    : { kind: "home", link: value, name };
  const ok = await act(action, "save", "fieldError");
  byId("value").setAttribute("aria-invalid", ok ? "false" : "true");
  if (ok) byId("editor").close();
  else byId("value").focus();
});

click("current", () => {
  byId("value").value = state.worldLink || "";
  byId("value").title = byId("value").value;
  if (!byId("nickname").value.trim()) {
    byId("nickname").value = state.world || "";
    byId("nickname").title = byId("nickname").value;
  }
  text("fieldError", "");
});

click("remove", () => {
  byId("editor").close();
  if (editing === "friend") {
    const member = (state.settings.friends || []).find(f => f.id === editingFriendId);
    const label = member?.name || "This friend";
    confirmAction("Remove friend?", "They won’t be invited or have their invites opened.", "Remove",
      { kind: "removeFriend", id: editingFriendId }, true, label);
  } else {
    confirmAction("Remove shared home?", "Go Home will return to VRChat’s default home.", "Remove",
      { kind: "removeHome" }, true);
  }
});

byId("confirmationForm").addEventListener("submit", async event => {
  event.preventDefault();
  if (!onConfirm) return;
  const action = onConfirm;
  const token = confirmToken;
  const ok = await act(action, "confirm", "confirmError");
  if (ok && token === confirmToken) {
    returnToEditor = false;
    byId("confirmation").close();
  }
});

byId("confirmation").addEventListener("close", () => {
  if (byId("confirmation").open) return;
  confirmToken += 1;
  onConfirm = null;
  if (returnToEditor) {
    returnToEditor = false;
    byId("editor").showModal();
  }
});

for (const id of switches) {
  byId(id).addEventListener("change", () => act({ kind: "switch", flag: id, enabled: byId(id).checked }, id));
}

click("copy", async () => {
  if (!state.settings.home?.link) return;
  try {
    await navigator.clipboard.writeText(state.settings.home.link);
  } catch {
    notice("feedback", { text: "Couldn’t copy the home link.", error: true });
    return;
  }
  const icon = byId("copy").querySelector("use");
  icon.setAttribute("href", "#glyph-check");
  clearTimeout(copyTimer);
  copyTimer = setTimeout(() => icon.setAttribute("href", "#glyph-copy"), 1200);
});

click("repair", () => confirmAction("Repair settings?", "The damaged file will be kept as a backup beside settings.json.", "Repair", { kind: "repair" }));
click("sign", () => state.account
  ? confirmAction("Sign out?", "Automatic and manual invites will stop until you sign in again.", "Sign out", { kind: "signOut" })
  : login());

byId("loginForm").addEventListener("submit", async event => {
  event.preventDefault();
  const userInput = byId("loginUser");
  const passInput = byId("loginPass");
  const username = userInput.value.trim();
  const password = passInput.value;
  userInput.setAttribute("aria-invalid", username ? "false" : "true");
  passInput.setAttribute("aria-invalid", password ? "false" : "true");
  if (!username || !password) {
    text("loginError", "Enter your VRChat username or email and password.");
    (!username ? userInput : passInput).focus();
    return;
  }
  loginStarted = true;
  passInput.value = "";
  const ok = await act({ kind: "signIn", username, password }, "loginSubmit", "loginError");
  if (!ok) loginStarted = false;
});

byId("twoFactorForm").addEventListener("submit", async event => {
  event.preventDefault();
  const input = byId("twoFactorCode");
  const code = input.value.trim();
  input.setAttribute("aria-invalid", code ? "false" : "true");
  if (!code) {
    text("loginError", "Enter the verification code.");
    input.focus();
    return;
  }
  const method = activeTwoFactorMethod(state?.twoFactor);
  if (!method) {
    text("loginError", "Start sign-in again.");
    return;
  }
  input.value = "";
  await act({ kind: "verifyTwoFactor", method, code }, "verifySubmit", "loginError");
});

click("switchTwoFactor", () => {
  const methods = state?.twoFactor;
  if (!Array.isArray(methods)) return;
  twoFactorChoice = twoFactorChoice === "otp" ? "totp" : "otp";
  const input = byId("twoFactorCode");
  input.value = "";
  input.removeAttribute("aria-invalid");
  text("loginError", "");
  renderLogin(state);
  input.focus();
});

click("useQr", async () => {
  byId("loginPass").value = "";
  qrMode = true;
  loginStarted = true;
  lastCode = "";
  text("loginError", "");
  renderLogin(state);
  const ok = await act({ kind: "signInQr" }, "useQr", "loginError");
  if (!ok) {
    qrMode = false;
    loginStarted = false;
    if (state) renderLogin(state);
  }
});

async function resetToPassword() {
  qrMode = false;
  loginStarted = false;
  twoFactorChoice = null;
  lastCode = "";
  byId("twoFactorCode").value = "";
  text("loginError", "");
  await act({ kind: "cancelSignIn" }, "loginBack", "loginError");
  if (state) renderLogin(state);
  byId("loginUser").focus();
}

click("usePassword", resetToPassword);
click("twoFactorBack", resetToPassword);
click("openBrowser", () => act({ kind: "openSignIn" }, "openBrowser", "loginError"));

byId("login").addEventListener("close", () => {
  if (byId("login").open) return;
  const cancel = loginStarted || qrMode || state?.approval || state?.twoFactor || state?.authBusy;
  loginStarted = false;
  qrMode = false;
  twoFactorChoice = null;
  lastCode = "";
  byId("loginPass").value = "";
  byId("twoFactorCode").value = "";
  if (cancel && state && !state.account) act({ kind: "cancelSignIn" }, "loginSubmit");
});

for (const button of document.querySelectorAll("[data-close]")) {
  button.addEventListener("click", () => button.closest("dialog").close());
}

click("steam", () => {
  if (!state.settings.home) return editHome();
  if (state.settings.pendingSteamUser) return act({ kind: "cancelSteam" }, "steam");
  confirmAction("Update Steam launch options?", "Steam will restart when your games close and launch VRChat into your shared home.", "Update Steam", { kind: "queueSteam" });
});

click("import", () => byId("file").click());
byId("file").addEventListener("change", async event => {
  const file = event.target.files[0];
  event.target.value = "";
  if (!file) return;
  if (file.size > 65536) return text("error", "That file is too large to import.");
  const content = await file.text();
  confirmAction("Import settings?", "Friends and shared home from this file will be added to your settings.", "Import", { kind: "import", text: content });
});

click("updateShortcut", () => {
  settings(true);
  byId("updates").scrollIntoView({ block: "nearest" });
  if (!byId("checkUpdate").disabled) byId("checkUpdate").focus();
});
click("checkUpdate", () => act({ kind: state.update.ready ? "installUpdate" : "checkUpdate" }, "checkUpdate"));
document.addEventListener("keydown", event => {
  if (event.key === "Escape" && !document.querySelector("dialog[open]") && !byId("preferences").hidden) settings(false);
});

async function start() {
  const { core, event } = window.__TAURI__;
  await event.listen("state", event => render(event.payload));
  render(await core.invoke("dispatch", { action: { kind: "snapshot" } }));
}
if (window.__TAURI__) start().catch(() => text("loading", "Couldn’t open VRC Together. Restart the app."));

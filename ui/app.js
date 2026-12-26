"use strict";

const switches = ["partyEnabled", "homeEnabled", "avatarsEnabled", "autoInvite", "openInvites", "redirectHome", "showOnLaunch", "startWithWindows", "autoUpdates"];
const busy = new Set();
let state;
let editing;
let editingFriendId = null;
let confirmation;
let suggestedName = "";
let pastedLink = "";
let dialogSession = 0;

function notice(id, value) {
  text(id, value?.text);
  byId(id).classList.toggle("error", !!value?.error);
}

function showDialog(id) {
  byId(id).showModal();
  dialogSession++;
}

function control(id, label, disabled = false) {
  text(id, label);
  byId(id).disabled = disabled || busy.has(id);
}

function invalid(input, messageId, message) {
  if (messageId) text(messageId, message);
  input.setAttribute("aria-invalid", "true");
  input.focus();
}

function renderFeatures(next) {
  const { partyEnabled, homeEnabled, avatarsEnabled } = next.settings;
  visible("party", partyEnabled);
  visible("home", homeEnabled);
  visible("steamOptions", homeEnabled);
  text("stopHint", next.controlsActive ? "Turning this off ends the current session" : "Share toggles and switch avatars");
  text("homeHintFeature", next.settings.pendingSteamUser ? "Turning this off cancels the Steam change" : "Save an instance and redirect Go Home");
  visible("avatars", avatarsEnabled);
  const onlyAvatars = !partyEnabled && !homeEnabled;
  visible("featureStart", onlyAvatars);
  visible("chooseFeatures", !avatarsEnabled);
  const avatars = byId("avatars");
  const target = byId(onlyAvatars ? "chooseFeatures" : "settings");
  if (avatars.nextElementSibling !== target) target.before(avatars);
  avatars.classList.toggle("primary", onlyAvatars);
  avatars.classList.toggle("quiet", !onlyAvatars);
  avatars.querySelector("span").textContent = onlyAvatars ? "Open avatar controls" : "Avatars";
  if (onlyAvatars) {
    byId("featureStart").querySelector("use").setAttribute("href", avatarsEnabled ? "#glyph-avatar" : "#glyph-settings");
    text("featureTitle", avatarsEnabled ? "Share with a friend" : "All features are off");
    text("featureHint", avatarsEnabled ? "Share your avatar or control theirs." :
      "Choose what you want to use.");
  }
  visible("copyWorld", !onlyAvatars && !!next.worldLink && !(homeEnabled && next.atHome));
  if (!partyEnabled && byId("picker").open) byId("picker").close();
  if (byId("editor").open && !(editing === "home" ? homeEnabled : partyEnabled)) byId("editor").close();
}

function render(next) {
  const previous = state;
  state = next;
  const s = next.settings;
  const home = s.home;
  if (!byId("loading").hidden) {
    visible("loading", false);
    visible("session", true);
  }
  const loginLabel = next.signingOut ? "Signing out…" : next.authBusy ? "Signing in…" : "Sign in";
  text("world", next.world || (next.running ? "Joining a world…" : "VRC Together"));
  text("presence", presenceText(next));
  renderFeatures(next);
  renderParty(next, loginLabel);
  text("homeName", home?.name || "Shared home");
  visible("editHome", !!home);
  visible("copy", !!home);
  visible("homeOption", !!home);
  visible("homeEmpty", !home);
  if (byId("editor").open && editing === "home") renderSource();
  byId("openHome").classList.toggle("end", !home);
  control("openHome", !home ? "Set home" : next.opening ? "Opening…" : next.atHome ? "At home" : "Open home",
    !!home && (!next.running || next.atHome || next.opening));
  byId("openHome").title = !home ? "Set shared home" : next.atHome ? "Already at shared home"
    : next.running ? "Open shared home in VRChat" : "Start VRChat to open your home";
  if (previous?.settings.home?.link !== home?.link || previous?.worldLink !== next.worldLink) restoreCopy?.();
  const values = { ...s, autoInvite: next.autoInvite, startWithWindows: next.startup };
  for (const id of switches) {
    const toggle = byId(id);
    toggle.checked = !!values[id];
    toggle.disabled = busy.has(id) || (id === "autoInvite" && !next.canAuto) || (id === "homeEnabled" && next.steamBusy);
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
  notice("steamStatus", next.steamMessage || (queued ? { text: "Waiting for games to close." } : null));
  const u = next.update;
  text("version", u.ready ? "Update " + u.ready : "Version " + u.version);
  byId("version").title = "Installed version " + u.version;
  byId("avatars").classList.toggle("connected", !!next.controlsActive);
  labelButton(byId("avatars"), next.controlsActive ? "Avatar controls, active" : "Avatar controls");
  visible("updateShortcut", !!u.ready);
  visible("checkUpdate", u.available);
  visible("updateOption", u.available);
  control("checkUpdate", u.busy ? "Checking…" : u.ready ? "Update and restart" : "Check for updates",
    u.busy || (!!u.ready && (next.running || next.steamBusy)));
  const installHint = next.running ? "Close VRChat to install." : next.steamBusy ? "Waiting for Steam." : "";
  text("updateStatus", !u.available ? "Updates require a signed release." : u.ready ? installHint : u.message);
  if (!next.account && previous?.account) {
    selectResult(null);
    byId("directoryList").replaceChildren();
    byId("friendSearch").value = "";
  }
  if (byId("login").open) renderLogin(next, previous);
  if (byId("picker").open) renderPicker(next, previous);
}

async function act(action, key, errorId = "error", controlEl = null) {
  if (busy.has(key)) return false;
  busy.add(key);
  text(errorId, "");
  const dialog = byId(errorId).closest("dialog");
  const session = dialogSession;
  const current = () => !dialog || (dialog.open && dialogSession === session);
  const button = controlEl || byId(key);
  const hadFocus = button && document.activeElement === button;
  if (button) button.disabled = true;
  const before = state;
  let next;
  try {
    next = await window.__TAURI__.core.invoke("dispatch", { action });
  } catch (error) {
    if (current()) {
      text(errorId, typeof error === "string" ? error : "Couldn’t reach VRC Together. Reopen the app.");
      byId(errorId).scrollIntoView({ block: "nearest" });
    }
  } finally {
    busy.delete(key);
    if (button) button.disabled = false;
  }
  render(next && state === before ? next : state);
  if (!current()) return null;
  if (hadFocus && button.isConnected && document.activeElement === document.body) button.focus({ preventScroll: true });
  return !!next;
}

function settings(open) {
  visible("session", !open);
  visible("preferences", open);
  text("error", "");
  window.scrollTo(0, 0);
  byId(open ? "back" : "settings").focus({ preventScroll: true });
}

function editFriend(id) {
  const friend = state.settings.friends.find(f => f.id === id);
  if (!friend) return;
  edit("friend", friend);
}

function editHome() {
  edit("home", state.settings.home);
}

function fieldValue(id, value) {
  const input = byId(id);
  input.value = input.title = value;
  input.removeAttribute("aria-invalid");
}

function renderSource() {
  const canUseCurrent = editing === "home" && !!state.worldLink && !state.atHome;
  const current = canUseCurrent && byId("linkField").hidden && byId("value").value === state.worldLink;
  visible("instanceSource", canUseCurrent);
  visible("current", canUseCurrent);
  visible("linkField", !current);
  byId("current").setAttribute("aria-pressed", String(current));
  byId("paste").setAttribute("aria-pressed", String(!current));
}

function useCurrent() {
  if (!byId("linkField").hidden) pastedLink = byId("value").value;
  fieldValue("value", state.worldLink || "");
  visible("linkField", false);
  renderSource();
  const name = byId("nickname");
  if (!name.value.trim() || name.value === suggestedName) {
    suggestedName = Array.from(state.world || "").slice(0, 80).join("");
    fieldValue("nickname", suggestedName);
  }
  text("fieldError", "");
}

function edit(kind, item) {
  const isHome = kind === "home";
  editing = kind;
  editingFriendId = item?.id;
  suggestedName = "";
  byId("editorIcon").setAttribute("href", isHome ? "#glyph-home" : "#glyph-user");
  text("editorTitle", isHome ? item ? "Edit shared home" : "Set shared home" : "Edit friend");
  text("valueLabel", isHome ? "Instance link or location" : "Profile link or user ID");
  const input = byId("value");
  input.placeholder = isHome ? "https://vrchat.com/home/launch?…" : "https://vrchat.com/home/user/…";
  fieldValue("value", item?.link || item?.id || "");
  fieldValue("nickname", item?.name || "");
  visible("remove", !!item);
  visible("linkField", true);
  renderSource();
  visible("homeHint", isHome && !item);
  text("fieldError", "");
  text("save", item ? "Save" : "Set home");
  if (!item && isHome && state.worldLink) useCurrent();
  showDialog("editor");
  const initial = input.value ? byId("nickname") : input;
  initial.focus();
  initial.select();
}

function confirmAction(title, message, button, action, returnTo, contextLabel) {
  text("confirmTitle", title);
  const defaults = {
    signOut: state.account,
    queueSteam: state.settings.home?.name || "Shared home",
    removeFriend: "This friend",
    removeHome: state.settings.home?.name || "Shared home",
    repair: "Last working settings",
    import: "Party and shared home"
  };
  const icon = ["signOut", "removeFriend"].includes(action.kind) ? "user" : ["import", "repair"].includes(action.kind) ? "settings" : "home";
  byId("target").querySelector("use").setAttribute("href", "#glyph-" + icon);
  text("context", contextLabel || defaults[action.kind]);
  text("consequence", message);
  text("confirm", button);
  text("confirmError", "");
  confirmation = { action, returnTo };
  byId("confirmation").returnValue = "";
  showDialog("confirmation");
}

function confirmRemoval(id, returnTo) {
  const member = state.party.find(f => f.id === id);
  confirmAction("Remove from party?", "Your VRChat friends list won’t change.", "Remove",
    { kind: "removeFriend", id }, returnTo, member?.name);
}

for (const id of ["value", "nickname", "manualValue", "manualName", "loginUser", "loginPass", "twoFactorCode"]) {
  byId(id).addEventListener("input", event => {
    const input = event.target;
    input.removeAttribute("aria-invalid");
    if (id === "value" && suggestedName && input.value !== state.worldLink) {
      if (byId("nickname").value === suggestedName) fieldValue("nickname", "");
      suggestedName = "";
    }
    const form = input.form;
    if (form === byId("editForm") || form === byId("manualForm")) input.title = input.value;
    const error = form.querySelector(".error") || byId("loginError");
    if (!form.querySelector('[aria-invalid="true"]')) error.textContent = "";
  });
}

setupParty();
setupLogin();
click("avatars", async () => {
  const button = byId("avatars");
  if (button.disabled) return;
  button.disabled = true;
  text("error", "");
  try {
    await window.__TAURI__.core.invoke("open_controls");
  } catch {
    text("error", "Couldn’t open Avatar controls. Try again.");
  } finally {
    button.disabled = false;
  }
});
click("settings", () => settings(true));
function manageFeatures() {
  text("featuresError", "");
  showDialog("features");
}
click("manageFeatures", manageFeatures);
click("chooseFeatures", () => {
  settings(true);
  byId("manageFeatures").focus();
  manageFeatures();
});
click("back", () => settings(false));
click("editHome", editHome);
click("quit", () => act({ kind: "quit" }, "quit"));
click("openHome", () => {
  if (!state.settings.home) editHome();
  else act({ kind: "openHome" }, "openHome");
});

byId("editForm").addEventListener("submit", async event => {
  event.preventDefault();
  if (busy.has("save")) return;
  const input = byId("value");
  const value = input.value.trim();
  const name = byId("nickname").value.trim();
  if (!value) {
    visible("linkField", true);
    renderSource();
    return invalid(input, "fieldError", editing === "friend" ? "Paste a VRChat profile link or user ID." : "Paste a VRChat link with an instance ID.");
  }
  const action = editing === "friend"
    ? { kind: "editFriend", current: editingFriendId, profile: value, name }
    : { kind: "home", link: value, name };
  const index = state.party.findIndex(member => member.id === editingFriendId);
  const ok = await act(action, "save", "fieldError");
  if (ok) {
    byId("editor").close();
    if (document.activeElement !== document.body) return;
    if (editing === "friend") byId("partyList").children[index]?.querySelector(".member-edit").focus();
    else byId(byId("preferences").hidden ? "editHome" : "steam").focus();
  } else if (ok === false) invalid(byId("linkField").hidden ? byId("nickname") : input);
});

click("current", () => {
  useCurrent();
  byId("nickname").focus();
  byId("nickname").select();
});

click("paste", () => {
  if (byId("linkField").hidden) {
    fieldValue("value", pastedLink);
    if (byId("nickname").value === suggestedName) fieldValue("nickname", state.settings.home?.name || "");
    suggestedName = "";
    visible("linkField", true);
    renderSource();
  }
  byId("value").focus();
  byId("value").select();
});

function returnToEditor(confirmed) {
  if (!confirmed) showDialog("editor");
  else if (document.activeElement === document.body) byId(editing === "home" ? "openHome" : state.party.length ? "addFriend" : "invite").focus();
}

click("remove", () => {
  byId("editor").close();
  if (editing === "friend") {
    confirmRemoval(editingFriendId, returnToEditor);
  } else {
    confirmAction("Remove shared home?", "Go Home will stop redirecting to this instance.", "Remove",
      { kind: "removeHome" }, returnToEditor);
  }
});

byId("confirmationForm").addEventListener("submit", async event => {
  event.preventDefault();
  const pending = confirmation;
  if (!pending || busy.has("confirm")) return;
  const ok = await act(pending.action, "confirm", "confirmError");
  if (ok && pending === confirmation) byId("confirmation").close("confirmed");
});

byId("confirmation").addEventListener("close", () => {
  if (byId("confirmation").open) return;
  const pending = confirmation;
  confirmation = null;
  pending?.returnTo?.(byId("confirmation").returnValue === "confirmed");
});

for (const id of switches) {
  const toggle = byId(id);
  const error = toggle.closest("#features") ? "featuresError" : "error";
  toggle.addEventListener("change", () => act({ kind: "switch", flag: id, enabled: toggle.checked }, id, error));
}

function instanceLink(link) {
  if (!link) return;
  const params = new URL(link).searchParams;
  const [world, instance] = params.get("id").split(":");
  const short = params.get("shortName");
  const url = "https://vrchat.com/home/launch?worldId=" + world + "&instanceId=" + instance;
  return short ? url + "&shortName=" + short : url;
}

function copyError() {
  notice("feedback", { text: "Couldn’t copy the instance link.", error: true });
}

copyLink(byId("copy"), () => instanceLink(state.settings.home?.link), "Home link copied", copyError);
copyLink(byId("copyWorld"), () => instanceLink(state.worldLink), "Instance link copied", copyError);

click("repair", () => confirmAction("Restore settings?", "We’ll back up the damaged file first.", "Repair", { kind: "repair" }));
click("sign", () => state.account
  ? confirmAction("Sign out of VRC Together?", "Sign in again to send invites.", "Sign out", { kind: "signOut" })
  : login());

for (const button of document.querySelectorAll("[data-close]")) {
  button.addEventListener("click", () => button.closest("dialog").close());
}

click("steam", () => {
  if (!state.settings.home) return editHome();
  if (state.settings.pendingSteamUser) return act({ kind: "cancelSteam" }, "steam");
  confirmAction("Start VRChat here from Steam?", "Steam may restart after your games close.", "Update Steam", { kind: "queueSteam" });
});

click("import", () => byId("file").click());
byId("file").addEventListener("change", async event => {
  const file = event.target.files[0];
  event.target.value = "";
  if (!file) return;
  text("error", "");
  if (file.size > 65536) return text("error", "That file is too large to import.");
  try {
    const content = await file.text();
    if (!byId("preferences").hidden && !document.querySelector("dialog[open]")) {
      confirmAction("Import settings?", "This can replace your home and update party settings.", "Import", { kind: "import", text: content });
    }
  } catch (error) {
    if (!(error instanceof DOMException)) throw error;
    text("error", "Couldn’t read the file. Choose another file.");
  }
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
  await event.listen("avatar-sign-in", () => {
    if (state?.account) settings(true);
    else if (state && !document.querySelector("dialog[open]")) login();
  });
  const snapshot = await core.invoke("dispatch", { action: { kind: "snapshot" } });
  if (!state) render(snapshot);
}
if (window.__TAURI__) start().catch(() => text("loading", "Couldn’t open VRC Together. Restart the app."));

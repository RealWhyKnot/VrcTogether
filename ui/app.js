"use strict";

let state = { settings: { partyEnabled: true, homeEnabled: true, avatarsEnabled: true, friends: [], homes: [] } };
let currentView = "play";
let stateSeq = 0;
const busy = new Set();
let confirmResolve = null;

function control(id, label, disabled) {
  const el = byId(id);
  if (!el) return;
  if (label !== undefined) el.textContent = label;
  el.disabled = Boolean(disabled);
}

function showFeedback(message, isError = false) {
  const bar = byId("feedbackBanner");
  if (!message) {
    bar.hidden = true;
    return;
  }
  text("feedbackText", message);
  bar.classList.toggle("error", Boolean(isError));
  bar.hidden = false;
}

function confirmAction(title, body, okLabel = "Confirm") {
  if (confirmResolve) {
    confirmResolve(false);
    confirmResolve = null;
  }
  text("confirmTitle", title);
  text("confirmBody", body);
  text("confirmOk", okLabel);
  showDialog("confirmDialog");
  byId("confirmCancel").focus();
  return new Promise(resolve => {
    confirmResolve = resolve;
  });
}

function setView(name) {
  const s = state.settings || {};
  const hasPlay = Boolean(s.partyEnabled || s.homeEnabled);
  const hasAvatars = Boolean(s.avatarsEnabled);
  let target = name;
  if (target === "play" && !hasPlay) target = hasAvatars ? "avatars" : "settings";
  if (target === "avatars" && !hasAvatars) target = hasPlay ? "play" : "settings";
  currentView = target;

  visible("viewPlay", target === "play");
  visible("viewAvatars", target === "avatars");
  visible("viewSettings", target === "settings");

  byId("navPlay").setAttribute("aria-current", target === "play" ? "page" : "false");
  byId("navAvatars").setAttribute("aria-current", target === "avatars" ? "page" : "false");
  byId("navSettings").setAttribute("aria-current", target === "settings" ? "page" : "false");

  if (target === "avatars") {
    avatarsUi.sendCtrl({ kind: "snapshot", id: null });
  }
}

async function send(action, busyKey = null, onError = null) {
  if (busyKey) busy.add(busyKey);
  const seq = stateSeq;
  try {
    if (!window.__TAURI__?.core?.invoke) return true;
    const next = await window.__TAURI__.core.invoke("dispatch", { action });
    if (busyKey) busy.delete(busyKey);
    if (next && stateSeq === seq) render(next);
    else if (busyKey) renderLogin(state);
    return true;
  } catch (err) {
    if (busyKey) busy.delete(busyKey);
    const msg = typeof err === "string" ? err : "Something went wrong.";
    if (onError) onError(msg);
    else showFeedback(msg, true);
    if (busyKey) renderLogin(state);
    return false;
  }
}

function renderSettings(s) {
  const cfg = s.settings || {};
  text("settingsAccountName", s.account || "Not signed in");
  visible("settingsSignInBtn", !s.account);
  visible("settingsSignOutBtn", Boolean(s.account));
  byId("settingsSignOutBtn").disabled = Boolean(s.signingOut);

  byId("swFeatParty").checked = Boolean(cfg.partyEnabled);
  byId("swFeatHomes").checked = Boolean(cfg.homeEnabled);
  byId("swFeatAvatars").checked = Boolean(cfg.avatarsEnabled);

  byId("swStartup").checked = Boolean(s.startup);
  byId("swShowLaunch").checked = Boolean(cfg.showOnLaunch);

  visible("steamRow", Boolean(cfg.homeEnabled));
  const pendingSteam = Boolean(cfg.pendingSteamUser);
  text("steamStatus", s.steamMessage?.text || (pendingSteam ? "Waiting for Steam to close…" : "Steam launch option"));
  visible("steamQueueBtn", !pendingSteam);
  visible("steamCancelBtn", pendingSteam);
  byId("steamQueueBtn").disabled = Boolean(!cfg.home || s.steamBusy);

  const upd = s.update || {};
  text("appVersion", upd.current ? `v${upd.current}` : "");
  byId("swAutoUpdate").checked = Boolean(cfg.autoUpdates);
  byId("autoUpdateRow").title = upd.checked || "Checks every 15 minutes";
  visible("autoUpdateRow", Boolean(upd.configured));
  visible("checkUpdateBtn", Boolean(upd.configured) && !upd.ready);
  visible("installUpdateBtn", Boolean(upd.ready));
  visible("updateDot", Boolean(upd.ready));
  if (upd.ready) {
    text("updateStatus", `Version ${upd.ready} ready`);
    byId("installUpdateBtn").disabled = Boolean(s.running || s.steamBusy);
  } else if (upd.checking) {
    text("updateStatus", "Checking for updates…");
    byId("checkUpdateBtn").disabled = true;
  } else {
    text("updateStatus", upd.error || (upd.configured ? "Up to date" : "Updates disabled in local build"));
    byId("checkUpdateBtn").disabled = !upd.configured;
  }
}

function render(next) {
  const previous = state;
  state = next;
  const cfg = next.settings || {};

  visible("navPlay", Boolean(cfg.partyEnabled || cfg.homeEnabled));
  visible("navAvatars", Boolean(cfg.avatarsEnabled));
  const bothPlayOff = !cfg.partyEnabled && !cfg.homeEnabled;
  visible("playGrid", !bothPlayOff);
  visible("allDisabledBox", bothPlayOff);
  byId("playGrid").dataset.single = String(Boolean(cfg.partyEnabled) !== Boolean(cfg.homeEnabled));

  text("railAccountText", next.account || "Sign in");
  const vrcDot = byId("vrcDot");
  vrcDot.classList.toggle("on", Boolean(next.running));
  text("vrcStatus", next.running ? "VRChat open" : "VRChat closed");

  visible("configBanner", Boolean(next.configError));
  text("configError", next.configError || "");
  visible("repairBtn", Boolean(next.canRepair));

  if (next.feedback?.text) showFeedback(next.feedback.text, next.feedback.error);

  homesUi.renderWorldBar(next);
  partyUi.renderRoster(next);
  partyUi.renderPicker(next);
  homesUi.renderHomes(next, avatarsUi.context());
  renderSettings(next);
  renderLogin(next, previous);

  if (currentView === "play" && bothPlayOff) setView(cfg.avatarsEnabled ? "avatars" : "settings");
  if (currentView === "avatars" && !cfg.avatarsEnabled) setView(bothPlayOff ? "settings" : "play");
}

function bindStatic() {
  click("navPlay", () => setView("play"));
  click("navAvatars", () => setView("avatars"));
  click("navSettings", () => setView("settings"));
  click("openFeaturesBtn", () => setView("settings"));
  click("railAccount", () => {
    if (state.account) setView("settings");
    else openLogin();
  });
  click("feedbackDismiss", () => showFeedback(""));
  click("repairBtn", async () => {
    if (await confirmAction("Reset settings?", "This replaces your unreadable settings file.", "Repair")) {
      send({ kind: "repair" });
    }
  });

  click("settingsSignInBtn", () => openLogin());
  click("settingsSignOutBtn", () => send({ kind: "signOut" }));
  byId("swFeatParty").addEventListener("change", e => send({ kind: "switch", flag: "partyEnabled", enabled: e.target.checked }));
  byId("swFeatHomes").addEventListener("change", e => send({ kind: "switch", flag: "homeEnabled", enabled: e.target.checked }));
  byId("swFeatAvatars").addEventListener("change", e => send({ kind: "switch", flag: "avatarsEnabled", enabled: e.target.checked }));
  byId("swStartup").addEventListener("change", e => send({ kind: "switch", flag: "startWithWindows", enabled: e.target.checked }));
  byId("swShowLaunch").addEventListener("change", e => send({ kind: "switch", flag: "showOnLaunch", enabled: e.target.checked }));
  byId("swAutoUpdate").addEventListener("change", e => send({ kind: "switch", flag: "autoUpdates", enabled: e.target.checked }));
  click("steamQueueBtn", () => send({ kind: "queueSteam" }));
  click("steamCancelBtn", () => send({ kind: "cancelSteam" }));
  click("checkUpdateBtn", () => send({ kind: "checkUpdate" }));
  click("installUpdateBtn", () => send({ kind: "installUpdate" }));
  click("quitBtn", () => send({ kind: "quit" }));

  click("importBtn", () => {
    byId("importFile").value = "";
    text("importError", "");
    showDialog("importDialog");
  });
  byId("importFile").addEventListener("change", async e => {
    const file = e.target.files?.[0];
    if (!file) return;
    try {
      const content = await file.text();
      if (await send({ kind: "import", text: content }, null, msg => text("importError", msg))) {
        closeDialog("importDialog");
      }
    } catch {
      text("importError", "Couldn’t read that file.");
    }
  });

  for (const dlg of document.querySelectorAll("dialog")) {
    dlg.addEventListener("close", () => {
      dlg.returnValue = "";
      const opener = dlg.__opener;
      dlg.__opener = null;
      if (opener?.isConnected && !document.querySelector("dialog[open]")) {
        opener.focus({ preventScroll: true });
      }
    });
  }
  for (const btn of document.querySelectorAll("[data-close]")) {
    btn.addEventListener("click", () => {
      const dlg = btn.closest("dialog");
      if (dlg) closeDialog(dlg.id);
    });
  }

  click("confirmCancel", () => {
    closeDialog("confirmDialog");
    confirmResolve?.(false);
    confirmResolve = null;
  });
  click("confirmOk", () => {
    closeDialog("confirmDialog");
    confirmResolve?.(true);
    confirmResolve = null;
  });
  byId("confirmDialog").addEventListener("close", () => {
    if (confirmResolve) {
      confirmResolve(false);
      confirmResolve = null;
    }
  });

  document.addEventListener("keydown", e => {
    if (e.key === "Escape" && !document.querySelector("dialog[open]") && currentView === "settings") {
      setView("play");
    }
  });
}

async function boot() {
  bindStatic();
  initSignIn();
  partyUi.init();
  homesUi.init();
  avatarsUi.init();

  const tauri = window.__TAURI__;
  if (tauri?.event?.listen) {
    await tauri.event.listen("state", e => { stateSeq++; render(e.payload); });
    await tauri.event.listen("avatar-context", e => avatarsUi.applyContext(e.payload, true));
    await tauri.event.listen("avatar-event", e => avatarsUi.handleEvent(e.payload));
    await tauri.event.listen("navigate", e => {
      if (typeof e.payload === "string") setView(e.payload);
    });
  }
  render(state);
  const initCalls = [send({ kind: "snapshot" })];
  if (state.settings?.avatarsEnabled) {
    initCalls.push(avatarsUi.sendCtrl({ kind: "status" }));
  }
  await Promise.all(initCalls);
}

boot();

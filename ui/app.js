"use strict";

let state = { settings: { partyEnabled: true, homeEnabled: true, avatarsEnabled: true, friends: [], homes: [] } };
let currentView = "play";
let stateSeq = 0;
let dispatchQueue = Promise.resolve();
let confirmResolve = null;
let lastNotice = null;

function control(id, label, disabled) {
  const el = byId(id);
  if (!el) return;
  if (label !== undefined && el.textContent !== label) el.textContent = label;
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

function confirmAction(title, body, okLabel = "Confirm", destructive = true) {
  if (confirmResolve) return Promise.resolve(false);
  const parent = document.querySelector("dialog[open]");
  const trigger = document.activeElement;
  if (parent) {
    parent.suspended = true;
    parent.close();
  }
  text("confirmTitle", title);
  text("confirmBody", body);
  text("confirmOk", okLabel);
  byId("confirmOk").className = destructive ? "danger" : "primary";
  showDialog("confirmDialog");
  byId("confirmCancel").focus();
  return new Promise(resolve => {
    confirmResolve = accepted => {
      confirmResolve = null;
      if (parent?.suspended) {
        parent.suspended = false;
        parent.showModal();
        trigger?.focus({ preventScroll: true });
      }
      resolve(accepted);
    };
  });
}

function setView(name) {
  const signedIn = Boolean(state.account);
  if (!signedIn) {
    visible("viewSignIn", true);
    visible("viewPlay", false);
    visible("viewAvatars", false);
    visible("viewSettings", false);
    renderAccount(state);
    return;
  }
  const s = state.settings || {};
  const hasPlay = Boolean(s.partyEnabled || s.homeEnabled);
  const hasAvatars = Boolean(s.avatarsEnabled);
  let target = name;
  if (target === "play" && !hasPlay) target = hasAvatars ? "avatars" : "settings";
  if (target === "avatars" && !hasAvatars) target = hasPlay ? "play" : "settings";
  currentView = target;

  visible("viewSignIn", false);
  visible("viewPlay", target === "play");
  visible("viewAvatars", target === "avatars");
  visible("viewSettings", target === "settings");
  renderAccount(state);

  byId("navPlay").setAttribute("aria-current", target === "play" ? "page" : "false");
  byId("navAvatars").setAttribute("aria-current", target === "avatars" ? "page" : "false");
  byId("navSettings").setAttribute("aria-current", target === "settings" ? "page" : "false");

  if (target === "avatars") {
    avatarsUi.sendCtrl({ kind: "snapshot", id: null });
  }
}

function send(action, onError) {
  const run = () => dispatchAction(action, onError);
  dispatchQueue = dispatchQueue.then(run, run);
  return dispatchQueue;
}

async function dispatchAction(action, onError) {
  const seq = stateSeq;
  if (!window.__TAURI__?.core?.invoke) {
    onError?.("Open VRC Together to continue.");
    return false;
  }
  try {
    const next = await window.__TAURI__.core.invoke("dispatch", { action });
    if (next && stateSeq === seq) render(next);
    return true;
  } catch (err) {
    const msg = typeof err === "string" ? err : "Something went wrong.";
    if (action.kind === "switch" || action.kind === "toggleFriend") render(state);
    if (onError) onError(msg);
    else showFeedback(msg, true);
    return false;
  }
}

function renderAccount(s) {
  const signedIn = Boolean(s.account);
  const showSignOut = Boolean(signedIn && currentView === "settings");
  const cfg = s.settings || {};
  visible("navPlay", signedIn && Boolean(cfg.partyEnabled || cfg.homeEnabled));
  visible("navAvatars", signedIn && Boolean(cfg.avatarsEnabled));
  visible("navSettings", signedIn);
  visible("settingsAccountName", showSignOut);
  text("settingsAccountName", s.account || "");
  visible("settingsSignOutBtn", showSignOut);
  byId("settingsSignOutBtn").disabled = Boolean(s.signingOut);
  byId("navSettings").title = s.account ? `Settings · ${s.account}` : "Settings";
  const updReady = Boolean(s.update?.ready);
  visible("signInUpdateBtn", !signedIn && updReady);
  if (updReady) {
    byId("signInUpdateBtn").disabled = Boolean(s.running || s.steamBusy);
  }
  visible("signInQuitBtn", !signedIn);
}

function renderSettings(s) {
  const cfg = s.settings || {};
  byId("swFeatParty").checked = Boolean(cfg.partyEnabled);
  byId("swFeatHomes").checked = Boolean(cfg.homeEnabled);
  byId("swFeatAvatars").checked = Boolean(cfg.avatarsEnabled);

  const launchQueued = s.pendingSteamLaunch !== null && s.pendingSteamLaunch !== undefined;
  byId("swLaunchWithGame").checked = launchQueued ? Boolean(s.pendingSteamLaunch) : Boolean(s.launchWithGame);
  byId("swLaunchWithGame").disabled = Boolean(s.steamBusy);
  byId("swStartup").checked = Boolean(s.startup);
  byId("swShowLaunch").checked = Boolean(cfg.showOnLaunch);

  const home = Boolean(cfg.homeEnabled && cfg.home);
  const hasSteamHome = Boolean(s.steamHome);
  const pendingClearHome = Boolean(s.pendingSteamClearHome);
  visible("playSettings", Boolean(cfg.partyEnabled || home));
  visible("openInvitesRow", Boolean(cfg.partyEnabled));
  visible("autoAcceptRow", Boolean(cfg.partyEnabled && s.account));
  visible("homeSwitches", home);
  visible("steamRow", home || hasSteamHome || pendingClearHome);
  visible("steamClearBtn", hasSteamHome || pendingClearHome);
  visible("steamQueueBtn", home);
  const pendingSteam = Boolean(cfg.pendingSteamUser);
  const statusText = s.steamMessage?.text || (pendingSteam ? "Waiting for Steam to close…" : "");
  visible("steamStatusRow", Boolean(statusText || pendingSteam));
  text("steamStatus", statusText);
  byId("steamStatusRow").classList.toggle("error", Boolean(s.steamMessage?.error));
  visible("steamCancelBtn", pendingSteam);
  byId("steamClearBtn").disabled = Boolean(s.steamBusy || pendingClearHome);
  byId("steamClearBtn").title = "Remove the world link from VRChat’s launch parameters";
  byId("steamQueueBtn").disabled = Boolean(!cfg.home || s.steamBusy || s.pendingSteamHome);
  byId("steamQueueBtn").title = cfg.home
    ? "Start VRChat in your active home when launching from Steam"
    : "Save a home first";

  const upd = s.update || {};
  visible("updatesGroup", Boolean(upd.available || upd.ready));
  byId("brand").title = [upd.version ? `VRC Together ${upd.version}` : "VRC Together", s.running ? "VRChat open" : "VRChat closed"].join(" · ");
  byId("swAutoUpdate").checked = Boolean(cfg.autoUpdates);
  visible("autoUpdateRow", Boolean(upd.available));
  visible("checkUpdateBtn", Boolean(upd.available) && !upd.ready);
  visible("installUpdateBtn", Boolean(upd.ready));
  visible("updateDot", Boolean(upd.ready));
  byId("checkUpdateBtn").disabled = Boolean(upd.busy || !upd.available);
  const blocked = Boolean(s.running || s.steamBusy);
  byId("installUpdateBtn").disabled = blocked;
  byId("installUpdateBtn").title = blocked ? "Close VRChat and finish Steam changes first" : "";
  let message = upd.message || "";
  if (upd.ready) message = `Version ${upd.ready} ready`;
  else if (upd.busy) message = "Checking for updates…";
  text("updateStatus", message);
}

function render(next) {
  const hadAccount = Boolean(state.account);
  state = next;
  const cfg = next.settings || {};
  const signedIn = Boolean(next.account);

  if (!signedIn) {
    for (const dlg of document.querySelectorAll("dialog[open]")) {
      if (hadAccount || dlg.id !== "confirmDialog") closeDialog(dlg.id);
    }
    if (hadAccount && confirmResolve) confirmResolve(false);
  }

  visible("configBanner", Boolean(next.configError));
  text("configError", next.configError || "");
  visible("repairBtn", Boolean(next.canRepair));

  const notice = next.feedback;
  if (notice?.text !== lastNotice?.text || notice?.error !== lastNotice?.error) {
    showFeedback(notice?.text, notice?.error);
    lastNotice = notice;
  }

  renderLogin(next);
  if (!signedIn) {
    visible("queueBanner", false);
    setView(currentView);
    return;
  }

  const bothPlayOff = !cfg.partyEnabled && !cfg.homeEnabled;
  homesUi.renderWorldBar(next);
  partyUi.renderRoster(next);
  partyUi.renderPicker(next);
  homesUi.renderHomes(next, avatarsUi.context());
  renderSettings(next);

  if (!hadAccount) {
    setView(currentView);
    if (cfg.avatarsEnabled) avatarsUi.sendCtrl({ kind: "status" });
  } else {
    renderAccount(next);
    if (currentView === "play" && bothPlayOff) setView(cfg.avatarsEnabled ? "avatars" : "settings");
    if (currentView === "avatars" && !cfg.avatarsEnabled) setView(bothPlayOff ? "settings" : "play");
  }
}

function bindStatic() {
  click("navPlay", () => setView("play"));
  click("navAvatars", () => setView("avatars"));
  click("navSettings", () => setView(currentView === "settings" ? "play" : "settings"));
  click("signInQuitBtn", () => send({ kind: "quit" }));
  click("signInUpdateBtn", () => send({ kind: "installUpdate" }));
  click("feedbackDismiss", () => showFeedback(""));
  click("repairBtn", async () => {
    if (await confirmAction("Reset settings?", "This replaces your unreadable settings file.", "Repair")) {
      send({ kind: "repair" });
    }
  });

  click("settingsSignOutBtn", () => send({ kind: "signOut" }));
  byId("swFeatParty").addEventListener("change", e => send({ kind: "switch", flag: "partyEnabled", enabled: e.target.checked }));
  byId("swFeatHomes").addEventListener("change", e => send({ kind: "switch", flag: "homeEnabled", enabled: e.target.checked }));
  byId("swFeatAvatars").addEventListener("change", e => send({ kind: "switch", flag: "avatarsEnabled", enabled: e.target.checked }));
  byId("swLaunchWithGame").addEventListener("change", async e => {
    const enabled = e.target.checked;
    const title = enabled ? "Launch with VRChat?" : "Stop launching with VRChat?";
    const body = enabled
      ? "Steam will restart once games close so VRC Together starts with VRChat and exits when it closes."
      : "Steam will restart once games close to remove VRC Together from VRChat’s launch options.";
    const okLabel = enabled ? "Enable" : "Remove";
    if (!await confirmAction(title, body, okLabel, false)) {
      renderSettings(state);
      return;
    }
    const ok = await send({ kind: "setLaunchWithGame", enabled });
    if (!ok) renderSettings(state);
  });
  byId("swStartup").addEventListener("change", e => send({ kind: "switch", flag: "startWithWindows", enabled: e.target.checked }));
  byId("swShowLaunch").addEventListener("change", e => send({ kind: "switch", flag: "showOnLaunch", enabled: e.target.checked }));
  byId("swAutoUpdate").addEventListener("change", e => send({ kind: "switch", flag: "autoUpdates", enabled: e.target.checked }));
  click("steamClearBtn", async () => {
    if (state.steamBusy || state.pendingSteamClearHome) return;
    if (!await confirmAction(
      "Clear launch parameters?",
      "Steam will restart once games close to remove the world link from VRChat’s launch parameters.",
      "Clear",
      false
    )) return;
    if (state.steamBusy || state.pendingSteamClearHome) return;
    send({ kind: "clearSteamHome" });
  });
  click("steamQueueBtn", async () => {
    const home = state.settings?.home;
    if (!home || state.steamBusy || state.pendingSteamHome) return;
    const room = home.name || "your active home";
    if (!await confirmAction("Update launch parameters?", `Steam will restart to make ${room} your starting room in VRChat.`, "Set to home", false)) return;
    if (!state.settings?.homeEnabled || home.link !== state.settings.home?.link) {
      showFeedback("Your home changed. Check it before updating Steam.", true);
      return;
    }
    send({ kind: "queueSteam" });
  });
  click("steamCancelBtn", () => send({ kind: "cancelSteam" }));
  click("checkUpdateBtn", () => send({ kind: "checkUpdate" }));
  click("installUpdateBtn", () => send({ kind: "installUpdate" }));
  click("supportBtn", () => send({ kind: "openSupport" }));
  click("quitBtn", () => send({ kind: "quit" }));

  click("importBtn", () => {
    byId("importFile").value = "";
    text("importError", "");
    showDialog("importDialog");
  });
  byId("importFile").addEventListener("change", async e => {
    const file = e.target.files?.[0];
    if (!file) return;
    const dialog = byId("importDialog");
    const session = dialog.session;
    const current = () => dialog.open && dialog.session === session && e.target.files?.[0] === file;
    if (file.size > 65536) {
      text("importError", "That file is too large to import.");
      return;
    }
    try {
      const content = await file.text();
      if (!current()) return;
      const ok = await send({ kind: "import", text: content }, msg => {
        if (current()) text("importError", msg);
      });
      if (ok && current()) closeDialog("importDialog");
    } catch {
      if (current()) text("importError", "Couldn’t read that file.");
    }
  });

  for (const dlg of document.querySelectorAll("dialog")) {
    dlg.addEventListener("close", () => {
      if (dlg.open || dlg.suspended) return;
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

  for (const id of ["confirmCancel", "confirmOk"]) {
    click(id, () => {
      closeDialog("confirmDialog");
      confirmResolve?.(id === "confirmOk");
    });
  }
  byId("confirmDialog").addEventListener("close", e => {
    if (!e.target.open) confirmResolve?.(false);
  });

  document.addEventListener("keydown", e => {
    if (e.defaultPrevented || e.key !== "Escape" || document.querySelector("dialog[open]")) return;
    if (currentView === "play" && !byId("savedHomes").hidden) {
      byId("manageHomesBtn").click();
      byId("manageHomesBtn").focus();
    } else if (currentView === "settings") {
      setView("play");
    }
  });
}

async function boot() {
  bindStatic();
  initSignIn();
  partyUi.init();
  homesUi.init();
  oscControls.init();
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
  await send({ kind: "snapshot" });
}

boot();

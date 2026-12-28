"use strict";

const paramWrites = new Map();

async function sendParam(slot, value) {
  const { activeId: id, epoch } = avatarsUi.context() || {};
  if (!id) return false;
  const action = { kind: "setParam", slot, value, revision: avatarsUi.revision() };
  const key = `${epoch}/${id}/${slot}`;
  const previous = paramWrites.get(key);
  const submit = () => avatarsUi.context()?.epoch === epoch && avatarsUi.sendCtrl({ kind: "send", id, action });
  const write = previous ? previous.then(submit) : submit();
  paramWrites.set(key, write);
  try {
    return Boolean(await write);
  } finally {
    if (paramWrites.get(key) === write) paramWrites.delete(key);
  }
}

function requestMenuIcon(slot) {
  return avatarsUi.sendAction({ kind: "menuIcon", slot, revision: avatarsUi.revision() });
}

const avatarsUi = (() => {
  let ctx = null;
  let contextVersion = 0;
  let activeSubtab = "expr";
  let listOpen = null;
  let currentRev = 0;
  let ownerDraft = null;
  let guestMenu = null;
  let looks = [];
  let canRestore = false;
  let applying = false;
  const tabs = { expr: "tabExpr", lib: "tabLib", access: "tabAccess" };
  const feedbackText = {
    updated: "Updated", changing: "Changing avatar…", unchanged: "No change", wait: "Busy, try again",
    switched: "Switched avatar", notPublic: "Avatar isn’t public", alreadyListed: "Already listed",
    listFull: "Public list is full", unavailable: "Unavailable", denied: "Not allowed", limited: "Try again later"
  };

  function panelState() {
    return {
      ownerDraft, guestMenu, applying, looks, canRestore, currentRev, sendAction,
      remembered: Boolean(ctx?.links?.some(link => link.id === ctx.activeId)),
      liveMode: Boolean(guestMenu || ownerDraft?.live)
    };
  }

  function showError(message) {
    text("avatarsErrorText", message || "");
    visible("avatarsError", Boolean(message));
  }

  async function sendCtrl(command, fail = showError) {
    if (!window.__TAURI__?.core?.invoke) return null;
    const version = command.kind === "send" ? contextVersion : ++contextVersion;
    try {
      const next = await window.__TAURI__.core.invoke("avatar_controls", { epoch: ctx?.epoch ?? 0, command });
      if (next && command.kind !== "send" && version === contextVersion) applyContext(next);
      return next;
    } catch (error) {
      if (version === contextVersion) fail(typeof error === "string" ? error : "Couldn’t complete action.");
      return null;
    }
  }

  async function sendAction(action, fail) {
    if (!ctx?.activeId) return false;
    return Boolean(await sendCtrl({ kind: "send", id: ctx.activeId, action }, fail));
  }

  function setList(open, focus = false) {
    listOpen = open;
    visible("expressionList", open);
    const button = byId("listBtn");
    button.setAttribute("aria-pressed", String(open));
    labelButton(button, open ? "Hide controls list" : "Show controls list");
    if (open && focus) byId("toggleFilter").focus();
  }

  function selectSubtab(tab) {
    if (byId(tabs[tab]).hidden) tab = "expr";
    activeSubtab = tab;
    for (const [name, id] of Object.entries(tabs)) {
      const button = byId(id);
      button.setAttribute("aria-selected", String(name === tab));
      button.tabIndex = name === tab ? 0 : -1;
      visible(button.getAttribute("aria-controls"), name === tab);
    }
    visible("listBtn", tab === "expr");
    if (tab === "lib") avatarLibrary.loadNext();
    if (tab === "expr" && actionMenu.active()) actionMenu.loadIcons();
  }

  function renderWorkspace() {
    const activeLink = ctx.links?.find(link => link.id === ctx.activeId);
    const connected = Boolean(guestMenu || ownerDraft?.live);
    const session = Boolean(guestMenu || ownerDraft);
    const standby = Boolean(ctx.links?.length || ctx.draftActive);
    avatarLinks.render(ctx, connected);
    visible("avatarsEmpty", !session && !standby);
    visible("avatarsStandby", !session && standby);
    visible("avatarsWorkspace", session);
    visible("avatarTabs", session && Boolean(ownerDraft || guestMenu?.avatars?.length || guestMenu?.canAdd || guestMenu?.avatarsPending));
    visible("listBtn", session && activeSubtab === "expr");
    if (!session) {
      if (standby) avatarLinks.renderStandby(ctx);
      return;
    }
    visible("tabAccess", Boolean(ownerDraft));
    visible("tabLib", Boolean(guestMenu?.avatars?.length || guestMenu?.canAdd || guestMenu?.avatarsPending));
    visible("ownerApplyBtn", Boolean(ownerDraft));
    visible("ownerCancelBtn", Boolean(ownerDraft && !ownerDraft.live));
    if (listOpen === null) setList(Boolean(ownerDraft && !ownerDraft.live));
    if (ownerDraft) {
      const label = activeLink?.editing ? "Save changes" : ownerDraft.live ? "Apply changes" : "Create invite";
      text("ownerApplyBtn", label);
    }
    selectSubtab(activeSubtab);
  }

  function clearSession() {
    actionMenu.reset();
    avatarLibrary.reset();
    ownerDraft = guestMenu = null;
    currentRev = 0;
    canRestore = applying = false;
    looks = [];
    byId("toggleFilter").value = "";
    byId("pubInput").value = "";
    byId("looksMenu").hidePopover();
    visible("doneLooksBtn", false);
    for (const id of ["wheel", "toggles", "looksList", "pubList"]) byId(id).replaceChildren();
    for (const id of ["lookDialog", "guestPublicDialog"]) closeDialog(id);
    text("avatarFeedback", "");
    activeSubtab = "expr";
    listOpen = null;
  }

  function renderControls(restart, cached) {
    const ps = panelState();
    avatarPanels.renderLooks(ps);
    if (ownerDraft) avatarPanels.renderAccess(ps);
    if (guestMenu) avatarLibrary.update(guestMenu, currentRev, cached?.previews);
    if (cached?.icons) ps.cachedIcons = cached.icons;
    avatarPanels.renderExpressions(ps, restart);
    renderWorkspace();
  }

  function hydrate(cached) {
    if (!cached || cached.phase === "idle") return;
    looks = cached.looks || [];
    canRestore = Boolean(cached.canRestore);
    currentRev = cached.revision || 0;
    if (cached.phase === "invite" && cached.inviteCode) {
      avatarLinks.showInvite(ctx.activeId, cached.inviteCode);
    } else if (cached.phase === "confirm" && cached.confirmNumber) {
      avatarLinks.confirm(ctx.activeId, cached.confirmNumber, cached.confirmOwner, cached.confirmRemember);
    }
    if (cached.choose) ownerDraft = structuredClone(cached.choose);
    else if (cached.menu) guestMenu = structuredClone(cached.menu);
    if (ownerDraft || guestMenu) renderControls(true, cached);
    else renderWorkspace();
  }

  function applyContext(next, fromPush = false) {
    if (fromPush) contextVersion++;
    const changed = ctx?.activeId !== next.activeId;
    const lost = !next.cached || next.cached.phase === "idle";
    if (changed || (lost && (ownerDraft || guestMenu))) {
      if (!next.draftActive && ctx?.draftActive && byId("pairChoose").hidden) avatarLinks.finishPair();
      clearSession();
      if (changed && next.activeId) showError("");
    }
    ctx = next;
    visible("avatarsLiveDot", (ctx.links || []).some(link => link.live));
    if (ctx.storeError) showError(ctx.storeError);
    if (ctx.cached?.error && lost) avatarLinks.retryPair(ctx.activeId, ctx.cached.error);
    if (!lost && !ownerDraft && !guestMenu) hydrate(ctx.cached);
    else renderWorkspace();
    homesUi.renderHomes(state, ctx);
  }

  function handleEvent(ev) {
    if (ev.kind === "end" && avatarLinks.retryPair(ev.sessionId, ev.message)) {
      sendCtrl({ kind: "status" });
      return;
    }
    if (ev.sessionId && ev.sessionId !== ctx?.activeId) return;
    switch (ev.kind) {
      case "loading":
        byId("avatarFeedback").classList.remove("sr-only");
        applying = true;
        byId("ownerApplyBtn").disabled = true;
        text("avatarFeedback", ev.library ? "Loading avatars…" : "Creating invite…");
        break;
      case "invite":
        avatarLinks.showInvite(ctx.activeId, ev.code);
        break;
      case "confirm":
        avatarLinks.confirm(ctx.activeId, ev.number, ev.owner, ev.remember);
        break;
      case "remembered":
        avatarLinks.finishPair();
        break;
      case "choose": {
        if (ev.live) avatarLinks.finishPair();
        const restart = ev.avatar !== ownerDraft?.avatar;
        if (restart) byId("toggleFilter").value = "";
        if (!restart && !applying && !ev.live && !ownerDraft.live) {
          const selected = new Set(ownerDraft.selected);
          ownerDraft.toggles = ev.toggles;
          ownerDraft.items = ev.items;
          ownerDraft.selected = ev.toggles.map(([name]) => name).filter(name => ownerDraft.allToggles || selected.has(name));
        } else {
          ownerDraft = ev;
        }
        applying = false;
        currentRev = ev.revision;
        guestMenu = null;
        text("avatarFeedback", "");
        renderControls(restart);
        break;
      }
      case "publicList":
        currentRev = ev.revision;
        if (ownerDraft) {
          ownerDraft.items = ev.items;
          avatarPanels.renderAccess(panelState());
          avatarPanels.renderLooks(panelState());
        }
        break;
      case "control":
        avatarLinks.finishPair();
        currentRev = ev.revision;
        guestMenu = ev.menu;
        ownerDraft = null;
        renderControls(false);
        break;
      case "selection":
        if (!guestMenu) return;
        currentRev = ev.revision;
        guestMenu.toggles = ev.toggles;
        guestMenu.current = ev.current;
        guestMenu.expressionMenu = ev.expressionMenu || null;
        renderControls(false);
        break;
      case "values": {
        const active = ownerDraft || guestMenu;
        if (active) {
          ev.values.forEach((value, i) => { if (active.toggles[i]) active.toggles[i][1] = value; });
          if (guestMenu && !actionMenu.active()) avatarPanels.renderFlat(panelState());
        }
        break;
      }
      case "paramValues":
        actionMenu.updateParamValues(ev.values);
        break;
      case "looks":
        if (ev.revision !== undefined && ev.revision !== currentRev) return;
        looks = ev.looks || [];
        canRestore = Boolean(ev.canRestore);
        avatarPanels.renderLooks(panelState());
        break;
      case "feedback":
        byId("avatarFeedback").classList.toggle("sr-only", ["updated", "switched", "unchanged"].includes(ev.result));
        text("avatarFeedback", feedbackText[ev.result] || "");
        break;
      case "image":
        avatarLibrary.receiveImage(ev);
        break;
      case "menuIcon":
        if (ev.revision === currentRev) actionMenu.receiveIcon(ev.slot, ev.data);
        break;
      case "error":
        applying = false;
        if (ownerDraft) avatarPanels.renderFlat(panelState());
        text("avatarFeedback", "");
        showError(ev.message);
        break;
      case "end":
        avatarLinks.finishPair();
        clearSession();
        renderWorkspace();
        if (ev.message) showError(ev.message);
        sendCtrl({ kind: "status" });
        break;
    }
  }

  function bindOwnerActions() {
    click("ownerApplyBtn", async () => {
      if (!ownerDraft || applying) return;
      const draft = ownerDraft;
      applying = true;
      byId("ownerApplyBtn").disabled = true;
      showError("");
      const ok = await sendAction({
        kind: "share", selection: draft.selected, allToggles: draft.allToggles, avatars: draft.avatars,
        public: draft.public, revision: currentRev
      });
      if (!ok && ownerDraft === draft) {
        applying = false;
        avatarPanels.renderFlat(panelState());
      }
    });
    click("ownerCancelBtn", () => {
      if (ownerDraft && ctx?.activeId) sendCtrl({ kind: "stop", id: ctx.activeId });
    });
    byId("selectAllBox").addEventListener("change", e => {
      if (!ownerDraft) return;
      const selected = new Set(ownerDraft.selected);
      for (const { name } of avatarPanels.filteredToggles(ownerDraft.toggles)) {
        if (e.target.checked) selected.add(name);
        else selected.delete(name);
      }
      if (!e.target.checked) {
        ownerDraft.allToggles = false;
        byId("allowAllToggles").checked = false;
      }
      ownerDraft.selected = [...selected];
      avatarPanels.renderFlat(panelState());
    });
    byId("allowAllToggles").addEventListener("change", e => {
      if (!ownerDraft) return;
      ownerDraft.allToggles = e.target.checked;
      if (e.target.checked) ownerDraft.selected = ownerDraft.toggles.map(([name]) => name);
      avatarPanels.renderFlat(panelState());
    });
    byId("allowOwned").addEventListener("change", e => {
      if (!ownerDraft) return;
      ownerDraft.avatars = e.target.checked;
      avatarPanels.renderFlat(panelState());
    });
    for (const id of ["allowPublic", "allowPublicAdd"]) byId(id).addEventListener("change", () => {
      if (!ownerDraft) return;
      const share = byId("allowPublic").checked;
      if (!share) byId("allowPublicAdd").checked = false;
      ownerDraft.public = { share, add: share && byId("allowPublicAdd").checked };
      visible("allowPublicAddRow", share);
      avatarPanels.renderFlat(panelState());
    });
    byId("publicForm").addEventListener("submit", async e => {
      e.preventDefault();
      const field = byId("pubInput");
      const value = field.value.trim();
      if (!value) return field.focus();
      if (await sendAction({ kind: "addPublic", value, revision: currentRev }) && field.value.trim() === value) field.value = "";
    });
    click("pubAddCurrentBtn", () => {
      if (ownerDraft?.avatar) sendAction({ kind: "addPublic", value: ownerDraft.avatar, revision: currentRev });
    });
  }

  function init() {
    avatarLinks.init();
    avatarLibrary.init();
    bindOwnerActions();
    click("listBtn", () => setList(!listOpen, true));
    click("avatarsErrorClose", () => showError(""));
    for (const [tab, id] of Object.entries(tabs)) click(id, () => selectSubtab(tab));
    arrowNavigation(byId("avatarTabs"), '[role="tab"]', button => button.click());
    const wheel = byId("wheel");
    arrowNavigation(wheel, ".wedge", button => {
      for (const wedge of wheel.querySelectorAll(".wedge")) wedge.tabIndex = wedge === button ? 0 : -1;
    });
    wheel.addEventListener("keydown", event => {
      if (!event.defaultPrevented && event.key === "Escape" && !byId("up").hidden) {
        event.preventDefault();
        actionMenu.back();
      }
    });
    document.addEventListener("keydown", event => {
      if (byId("viewAvatars").hidden || document.querySelector("dialog[open]")) return;
      if (event.key.toLowerCase() !== "f" || !event.ctrlKey || byId("avatarsWorkspace").hidden) return;
      if (activeSubtab === "access") return;
      event.preventDefault();
      if (activeSubtab === "expr") setList(true);
      const search = byId(activeSubtab === "lib" ? "avatarSearch" : "toggleFilter");
      search.focus();
      search.select();
    });
    click("up", () => actionMenu.back());
    click("togglePrev", () => avatarPanels.step(panelState(), -1));
    click("toggleNext", () => avatarPanels.step(panelState(), 1));
    const menu = byId("looksMenu");
    menu.addEventListener("click", e => {
      if (e.target.closest("button")) menu.hidePopover();
    });
    menu.addEventListener("keydown", e => {
      const options = [...menu.querySelectorAll("button:not([hidden])")];
      const idx = options.indexOf(document.activeElement);
      const key = { Home: 0, End: options.length - 1, ArrowDown: idx + 1, ArrowUp: idx < 1 ? options.length - 1 : idx - 1 };
      if (Object.hasOwn(key, e.key)) {
        e.preventDefault();
        options[key[e.key] % options.length].focus();
      }
    });
    click("editLooksBtn", () => {
      visible("doneLooksBtn", true);
      avatarPanels.renderLooks(panelState());
      byId("doneLooksBtn").focus();
    });
    click("doneLooksBtn", () => {
      visible("doneLooksBtn", false);
      avatarPanels.renderLooks(panelState());
      byId("looksMenuBtn").focus();
    });
    click("saveLookBtn", () => {
      menu.hidePopover();
      byId("looksMenuBtn").focus();
      byId("lookNameInput").value = "";
      text("lookFormError", "");
      showDialog("lookDialog");
    });
    formAction(byId("lookForm"), "lookFormError", async fail => {
      const field = byId("lookNameInput");
      const name = field.value.trim();
      if (!name) return fail("Enter a name for this look.", field);
      const revision = currentRev;
      const session = ctx.activeId;
      const existing = looks.find(look => look.toLowerCase() === name.toLowerCase());
      if (existing && !await confirmAction("Replace look?", existing, "Replace")) {
        field.focus();
        return false;
      }
      if (ctx.activeId !== session || currentRev !== revision) return fail("Your avatar changed. Save the look again.");
      return sendAction({ kind: "saveLook", name, revision }, fail);
    });
    click("restoreLookBtn", () => sendAction({ kind: "restoreLook", revision: currentRev }));
    byId("toggleFilter").addEventListener("input", () => {
      if (actionMenu.active()) actionMenu.filter();
      else if (ownerDraft || guestMenu) avatarPanels.renderFlat(panelState(), 0);
    });
  }

  return { init, applyContext, handleEvent, sendCtrl, sendAction, context: () => ctx, revision: () => currentRev };
})();

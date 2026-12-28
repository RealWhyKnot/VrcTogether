"use strict";

function sendParam(slot, value) {
  avatarsUi.sendAction({ kind: "setParam", slot, value, revision: avatarsUi.revision() });
}

function requestMenuIcon(slot) {
  avatarsUi.sendAction({ kind: "menuIcon", slot, revision: avatarsUi.revision() });
}

const avatarsUi = (() => {
  let ctx = null;
  let ctxSeq = 0;
  let activeSessionId = null;
  let activeSubtab = "expr";
  let currentRev = 0;
  let ownerMode = false;
  let liveMode = false;
  let ownerDraft = null;
  let guestMenu = null;
  let looks = [];
  let canRestore = false;
  const previews = new Map();
  const requestedPreviews = new Set();
  const cachedIcons = new Map();
  let selectedAvatar = -1;
  let libCategory = "all";
  let pairMode = "host";
  let confirmNumber = "";
  let inviteCode = "";
  let manageLinkId = null;

  const feedbackText = {
    updated: "Updated",
    changing: "Changing avatar…",
    unchanged: "No change",
    wait: "Busy, try again",
    switched: "Switched avatar",
    notPublic: "Avatar isn’t public",
    alreadyListed: "Already listed",
    listFull: "Public list is full",
    unavailable: "Unavailable",
    denied: "Not allowed",
    limited: "Rate limited"
  };

  function panelState() {
    return {
      ownerDraft,
      guestMenu,
      liveMode,
      looks,
      canRestore,
      currentRev,
      previews,
      requestedPreviews,
      cachedIcons,
      selectedAvatar,
      libCategory,
      setSelectedAvatar(slot) { selectedAvatar = slot; },
      sendAction
    };
  }

  function sendCtrl(command) {
    if (!window.__TAURI__?.core?.invoke) return Promise.resolve(ctx);
    const seq = ctxSeq;
    return window.__TAURI__.core
      .invoke("avatar_controls", { epoch: ctx?.epoch ?? 0, command })
      .then(next => {
        if (next && ctxSeq === seq) applyContext(next);
        return next;
      })
      .catch(err => {
        showError(typeof err === "string" ? err : "Couldn’t complete action.");
        return null;
      });
  }

  function sendAction(action) {
    if (!activeSessionId) return;
    sendCtrl({ kind: "send", id: activeSessionId, action });
  }

  function showError(msg) {
    text("avatarsErrorText", msg || "");
    visible("avatarsError", Boolean(msg));
  }

  function selectSubtab(tab) {
    activeSubtab = tab;
    const map = { expr: "tabExpr", lib: "tabLib", access: "tabAccess" };
    const panels = { expr: "panelExpr", lib: "panelLib", access: "panelAccess" };
    for (const key of Object.keys(map)) {
      const btn = byId(map[key]);
      const panel = byId(panels[key]);
      if (btn) btn.setAttribute("aria-selected", String(key === tab));
      if (panel) panel.hidden = key !== tab;
    }
    if (tab === "expr" && actionMenu.active()) actionMenu.loadIcons();
  }

  function renderPills() {
    const bar = byId("linkPills");
    const links = ctx?.links || [];
    const nodes = [];

    for (const link of links) {
      const pill = element("button", "link-pill");
      pill.type = "button";
      pill.setAttribute("aria-pressed", String(activeSessionId === link.id));
      const dot = element("span", "status-dot" + (link.live ? " on" : link.connecting ? " warn" : ""));
      const role = link.owner ? "Sharing" : "Control";
      pill.append(dot, element("span", "clip", `${link.label} · ${role}`));
      pill.addEventListener("click", () => sendCtrl({ kind: "select", id: link.id }));
      nodes.push(pill);
    }

    if (ctx?.draftActive) {
      const pill = element("button", "link-pill");
      pill.type = "button";
      pill.setAttribute("aria-pressed", String(activeSessionId === "draft"));
      pill.append(element("span", "status-dot warn"), element("span", "", "New connection"));
      pill.addEventListener("click", () => sendCtrl({ kind: "select", id: "draft" }));
      nodes.push(pill);
    }
    bar.replaceChildren(...nodes);

    const activeLink = links.find(l => l.id === activeSessionId);
    visible("linkPauseBtn", Boolean(activeLink || ctx?.draftActive));
    if (activeLink) {
      text("linkPauseBtn", activeLink.live || activeLink.connecting || activeLink.editing ? "Pause" : "Resume");
    } else if (ctx?.draftActive) {
      text("linkPauseBtn", "Stop");
    }
    visible("linkManageBtn", Boolean(activeLink));
  }

  function renderWorkspace() {
    renderPills();
    const links = ctx?.links || [];
    const activeLink = links.find(l => l.id === activeSessionId);
    const hasSession = Boolean(ownerDraft || guestMenu);

    if (!links.length && !ctx?.draftActive && !hasSession) {
      visible("avatarsEmpty", true);
      visible("avatarsStandby", false);
      visible("avatarsWorkspace", false);
      return;
    }

    if (!hasSession) {
      visible("avatarsEmpty", false);
      visible("avatarsWorkspace", false);
      visible("avatarsStandby", true);
      if (activeLink) {
        if (activeLink.paused) {
          text("standbyTitle", `${activeLink.label} is paused`);
          text("standbyHint", activeLink.owner ? "Resume to share controls again." : "Resume to reconnect.");
        } else if (activeLink.owner && !activeLink.ready) {
          text("standbyTitle", "Waiting for VRChat");
          text("standbyHint", !ctx.running ? "Start VRChat to connect automatically." : !ctx.available ? "Enable OSC in VRChat’s Action Menu." : "Open VRChat with the matching account.");
        } else {
          text("standbyTitle", `Waiting for ${activeLink.label}…`);
          text("standbyHint", "Connects automatically when your friend is online.");
        }
        visible("standbyResumeBtn", activeLink.paused);
        visible("standbyEditBtn", activeLink.owner);
      } else {
        text("standbyTitle", "Connecting…");
        text("standbyHint", "");
        visible("standbyResumeBtn", false);
        visible("standbyEditBtn", false);
      }
      return;
    }

    visible("avatarsEmpty", false);
    visible("avatarsStandby", false);
    visible("avatarsWorkspace", true);
    visible("tabAccess", ownerMode);
    visible("tabLib", !ownerMode && Boolean(guestMenu?.avatars?.length || guestMenu?.canAdd));
    if (ownerMode && activeSubtab === "lib") selectSubtab("expr");
    if (!ownerMode && activeSubtab === "access") selectSubtab("expr");

    visible("ownerApplyBtn", ownerMode);
    visible("ownerCancelBtn", ownerMode && !liveMode);
    if (ownerMode) {
      const label = activeLink?.editing ? "Save changes" : (liveMode ? "Apply changes" : "Create invite");
      text("ownerApplyBtn", label);
    }

    const ps = panelState();
    avatarPanels.renderLooks(ps);
    if (ownerMode) {
      avatarPanels.renderOwnerToggles(ps);
      avatarPanels.renderAccess(ps);
    } else {
      avatarPanels.renderGuestExpressions(ps);
      avatarPanels.renderLibrary(ps);
    }
  }

  function hydrateCached(cached) {
    ownerDraft = null;
    guestMenu = null;
    previews.clear();
    requestedPreviews.clear();
    cachedIcons.clear();
    looks = cached?.looks || [];
    canRestore = Boolean(cached?.canRestore);
    currentRev = cached?.revision || 0;
    if (!cached) return;

    if (cached.phase === "invite" && cached.inviteCode) {
      inviteCode = cached.inviteCode;
      showPairPhase("invite");
    } else if (cached.phase === "confirm" && cached.confirmNumber) {
      confirmNumber = cached.confirmNumber;
      showPairPhase("confirm", cached.confirmOwner, cached.confirmRemember);
    }

    if (cached.choose) {
      ownerMode = true;
      liveMode = Boolean(cached.choose.live);
      ownerDraft = structuredClone(cached.choose);
    } else if (cached.menu) {
      ownerMode = false;
      liveMode = true;
      guestMenu = structuredClone(cached.menu);
      for (const [slot, jpg] of Object.entries(cached.previews || {})) {
        previews.set(Number(slot), jpg);
      }
      for (const [slot, data] of Object.entries(cached.icons || {})) {
        cachedIcons.set(Number(slot), data);
      }
      if (guestMenu.current !== null && guestMenu.current !== undefined) {
        selectedAvatar = guestMenu.current;
      }
    }
  }

  function applyContext(next, fromPush = false) {
    if (fromPush) ctxSeq++;
    const prevActive = activeSessionId;
    ctx = next;
    activeSessionId = next.activeId || null;
    if (prevActive !== activeSessionId || (!ownerDraft && !guestMenu && next.cached)) {
      hydrateCached(next.cached);
    }
    visible("avatarsLiveDot", (next.links || []).some(l => l.live));
    if (next.storeError) showError(next.storeError);
    renderWorkspace();
    homesUi.renderHomes(state, ctx);
  }

  function handleEvent(ev) {
    if (ev.sessionId && activeSessionId && ev.sessionId !== activeSessionId) {
      if (ev.kind === "remembered") sendCtrl({ kind: "status" });
      return;
    }
    if (!activeSessionId && ev.sessionId) activeSessionId = ev.sessionId;
    switch (ev.kind) {
      case "invite":
        inviteCode = ev.code;
        showPairPhase("invite");
        break;
      case "confirm":
        confirmNumber = ev.number;
        showPairPhase("confirm", ev.owner, ev.remember);
        break;
      case "remembered":
        closeDialog("pairDialog");
        sendCtrl({ kind: "status" });
        break;
      case "choose":
        if (ev.live) closeDialog("pairDialog");
        ownerMode = true;
        liveMode = Boolean(ev.live);
        currentRev = ev.revision;
        ownerDraft = {
          avatar: ev.avatar,
          toggles: ev.toggles,
          selected: ev.selected,
          allToggles: ev.allToggles,
          avatars: ev.avatars,
          public: ev.public,
          items: ev.items,
          live: ev.live
        };
        guestMenu = null;
        renderWorkspace();
        break;
      case "publicList":
        currentRev = ev.revision;
        if (ownerDraft) {
          ownerDraft.items = ev.items;
          avatarPanels.renderAccess(panelState());
        }
        break;
      case "control":
        closeDialog("pairDialog");
        ownerMode = false;
        liveMode = true;
        currentRev = ev.revision;
        guestMenu = ev.menu;
        ownerDraft = null;
        previews.clear();
        requestedPreviews.clear();
        cachedIcons.clear();
        selectedAvatar = ev.menu.current ?? (ev.menu.avatars?.length ? 0 : -1);
        renderWorkspace();
        break;
      case "selection":
        currentRev = ev.revision;
        if (guestMenu) {
          guestMenu.toggles = ev.toggles;
          guestMenu.current = ev.current;
          guestMenu.expressionMenu = ev.expressionMenu || null;
          cachedIcons.clear();
          avatarPanels.renderGuestExpressions(panelState());
          avatarPanels.renderLibrary(panelState());
        }
        break;
      case "values":
        if (guestMenu) {
          ev.values.forEach((v, i) => { if (guestMenu.toggles[i]) guestMenu.toggles[i][1] = v; });
          if (!actionMenu.active()) avatarPanels.renderGuestExpressions(panelState());
        } else if (ownerDraft) {
          ev.values.forEach((v, i) => { if (ownerDraft.toggles[i]) ownerDraft.toggles[i][1] = v; });
        }
        break;
      case "paramValues":
        actionMenu.updateParamValues(ev.values);
        break;
      case "looks":
        looks = ev.looks || [];
        canRestore = Boolean(ev.canRestore);
        avatarPanels.renderLooks(panelState());
        break;
      case "feedback":
        text("avatarFeedback", feedbackText[ev.result] || "");
        break;
      case "image":
        if (ev.revision === currentRev && ev.jpeg) {
          previews.set(ev.slot, ev.jpeg);
          avatarPanels.renderLibrary(panelState());
        }
        break;
      case "menuIcon":
        if (ev.revision === currentRev) {
          cachedIcons.set(ev.slot, ev.data);
          actionMenu.receiveIcon(ev.slot, ev.data);
        }
        break;
      case "error":
        showError(ev.message);
        break;
      case "end":
        closeDialog("pairDialog");
        ownerDraft = null;
        guestMenu = null;
        looks = [];
        canRestore = false;
        if (ev.message) showError(ev.message);
        sendCtrl({ kind: "status" });
        break;
    }
  }

  function openPairDialog(mode) {
    pairMode = mode;
    byId("pairModeHost").setAttribute("aria-pressed", String(mode === "host"));
    byId("pairModeJoin").setAttribute("aria-pressed", String(mode === "join"));
    visible("pairJoinFields", mode === "join");
    visible("pairChoose", true);
    visible("pairInvite", false);
    visible("pairConfirm", false);
    byId("pairLabel").value = "";
    byId("pairCodeInput").value = "";
    text("pairError", "");
    text("pairStartBtn", mode === "host" ? "Choose controls" : "Join");
    showDialog("pairDialog");
    (mode === "join" ? byId("pairCodeInput") : byId("pairLabel")).focus();
  }

  function showPairPhase(phase, isOwner = false, canRemember = false) {
    visible("pairChoose", false);
    visible("pairInvite", phase === "invite");
    visible("pairConfirm", phase === "confirm");
    if (phase === "confirm") {
      text("matchDigits", confirmNumber);
      visible("pairConfirmRememberRow", Boolean(isOwner && canRemember));
      visible("pairApproveBtn", Boolean(isOwner));
    }
    showDialog("pairDialog");
  }

  function openManageLink() {
    const link = (ctx?.links || []).find(l => l.id === activeSessionId);
    if (!link) return;
    manageLinkId = link.id;
    byId("linkLabelInput").value = link.label;
    byId("linkSyncHome").checked = Boolean(link.syncHome);
    byId("linkFollowFriend").checked = Boolean(link.followFriend);
    text("linkFollowLabel", link.owner ? "Share world hops" : "Follow friend’s worlds");
    text("linkFormError", "");
    showDialog("linkDialog");
    byId("linkLabelInput").focus();
  }

  function init() {
    click("avatarsErrorClose", () => showError(""));
    click("pairNewBtn", () => openPairDialog("host"));
    click("startHostBtn", () => openPairDialog("host"));
    click("startJoinBtn", () => openPairDialog("join"));
    click("pairModeHost", () => openPairDialog("host"));
    click("pairModeJoin", () => openPairDialog("join"));
    click("pairStartBtn", async () => {
      const label = byId("pairLabel").value.trim();
      if (pairMode === "host") {
        const res = await sendCtrl({ kind: "host", label });
        if (res) closeDialog("pairDialog");
      } else {
        const code = byId("pairCodeInput").value.trim();
        if (!code) {
          text("pairError", "Paste the invite code from your friend.");
          return;
        }
        await sendCtrl({ kind: "join", code, remember: byId("pairJoinRemember").checked, label });
      }
    });
    copyLink(byId("copyInviteBtn"), () => inviteCode, "Copied invite code");
    click("pairCancelWait", () => { closeDialog("pairDialog"); sendCtrl({ kind: "stop", id: activeSessionId }); });
    click("pairDeclineBtn", () => { closeDialog("pairDialog"); sendCtrl({ kind: "stop", id: activeSessionId }); });
    click("pairApproveBtn", () => sendAction({
      kind: "approve",
      number: confirmNumber,
      remember: !byId("pairConfirmRememberRow").hidden && byId("pairConfirmRemember").checked
    }));
    click("linkPauseBtn", () => {
      const activeLink = (ctx?.links || []).find(l => l.id === activeSessionId);
      if (!activeLink) sendCtrl({ kind: "stop", id: activeSessionId });
      else if (activeLink.live || activeLink.connecting || activeLink.editing) sendCtrl({ kind: "pause", id: activeLink.id });
      else sendCtrl({ kind: "resume", id: activeLink.id });
    });
    click("linkManageBtn", openManageLink);
    click("standbyResumeBtn", () => { if (activeSessionId) sendCtrl({ kind: "resume", id: activeSessionId }); });
    click("standbyEditBtn", () => { if (activeSessionId) sendCtrl({ kind: "edit", id: activeSessionId }); });
    click("standbyForgetBtn", async () => {
      const link = (ctx?.links || []).find(l => l.id === activeSessionId);
      if (link && await confirmAction(`Forget ${link.label}?`, "A new invite code will be needed to reconnect.", "Forget")) {
        sendCtrl({ kind: "forget", id: link.id });
      }
    });
    byId("linkForm").addEventListener("submit", async e => {
      e.preventDefault();
      if (!manageLinkId) return;
      const res = await sendCtrl({
        kind: "updateLink",
        id: manageLinkId,
        label: byId("linkLabelInput").value.trim(),
        syncHome: byId("linkSyncHome").checked,
        followFriend: byId("linkFollowFriend").checked
      });
      if (res) closeDialog("linkDialog");
    });
    click("linkForgetBtn", async () => {
      if (manageLinkId && await confirmAction("Forget friend?", "A new invite code will be needed to reconnect.", "Forget")) {
        closeDialog("linkDialog");
        sendCtrl({ kind: "forget", id: manageLinkId });
      }
    });
    const tabs = [["tabExpr", "expr"], ["tabLib", "lib"], ["tabAccess", "access"]];
    for (const [id, key] of tabs) click(id, () => selectSubtab(key));
    byId("avatarTabs").addEventListener("keydown", e => {
      if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
      const visibleTabs = tabs.filter(([id]) => !byId(id).hidden);
      const cur = visibleTabs.findIndex(([, key]) => key === activeSubtab);
      if (cur < 0) return;
      e.preventDefault();
      const next = visibleTabs[(cur + (e.key === "ArrowRight" ? 1 : -1) + visibleTabs.length) % visibleTabs.length];
      selectSubtab(next[1]);
      byId(next[0]).focus();
    });
    click("up", () => actionMenu.back());
    click("togglePrev", () => actionMenu.prevPage());
    click("toggleNext", () => actionMenu.nextPage());
    click("ownerApplyBtn", () => {
      if (!ownerDraft) return;
      sendAction({
        kind: "share",
        selection: ownerDraft.selected,
        allToggles: byId("allowAllToggles").checked,
        avatars: byId("allowOwned").checked,
        public: { share: byId("allowPublic").checked, add: byId("allowPublic").checked && byId("allowPublicAdd").checked },
        revision: currentRev
      });
    });
    click("ownerCancelBtn", () => sendCtrl({ kind: "stop", id: activeSessionId }));
    byId("selectAllBox").addEventListener("change", e => {
      if (!ownerDraft) return;
      const filter = byId("toggleFilter").value.trim().toLowerCase();
      const sel = new Set(ownerDraft.selected);
      for (const [name] of ownerDraft.toggles) {
        if (avatarPanels.matchesOscFilter(name, filter)) {
          e.target.checked ? sel.add(name) : sel.delete(name);
        }
      }
      if (!e.target.checked) { ownerDraft.allToggles = false; byId("allowAllToggles").checked = false; }
      ownerDraft.selected = [...sel];
      avatarPanels.renderOwnerToggles(panelState());
    });
    byId("allowAllToggles").addEventListener("change", e => {
      if (!ownerDraft) return;
      ownerDraft.allToggles = e.target.checked;
      if (e.target.checked) ownerDraft.selected = ownerDraft.toggles.map(([n]) => n);
      avatarPanels.renderOwnerToggles(panelState());
    });
    byId("allowOwned").addEventListener("change", e => {
      if (!ownerDraft) return;
      ownerDraft.avatars = e.target.checked;
      avatarPanels.renderOwnerToggles(panelState());
    });
    byId("allowPublic").addEventListener("change", e => {
      if (ownerDraft) ownerDraft.public = { share: e.target.checked, add: e.target.checked && byId("allowPublicAdd").checked };
      visible("allowPublicAddRow", e.target.checked);
      if (!e.target.checked) byId("allowPublicAdd").checked = false;
      avatarPanels.renderOwnerToggles(panelState());
    });
    click("pubAddBtn", () => {
      const value = byId("pubInput").value.trim();
      if (!value) return;
      sendAction({ kind: "addPublic", value, revision: currentRev });
      byId("pubInput").value = "";
    });
    click("pubAddCurrentBtn", () => { if (ownerDraft?.avatar) sendAction({ kind: "addPublic", value: ownerDraft.avatar, revision: currentRev }); });
    click("saveLookBtn", () => { byId("lookNameInput").value = ""; text("lookFormError", ""); showDialog("lookDialog"); byId("lookNameInput").focus(); });
    byId("lookForm").addEventListener("submit", e => {
      e.preventDefault();
      const name = byId("lookNameInput").value.trim();
      if (!name) { text("lookFormError", "Enter a name for this look."); return; }
      sendAction({ kind: "saveLook", name, revision: currentRev });
      closeDialog("lookDialog");
    });
    click("restoreLookBtn", () => sendAction({ kind: "restoreLook", revision: currentRev }));
    byId("toggleFilter").addEventListener("input", () => {
      if (ownerMode) avatarPanels.renderOwnerToggles(panelState());
      else if (actionMenu.active()) actionMenu.filter();
      else avatarPanels.renderGuestExpressions(panelState());
    });
    byId("avatarSearch").addEventListener("input", () => avatarPanels.renderLibrary(panelState()));
    byId("avatarCat").addEventListener("change", e => {
      libCategory = e.target.value;
      avatarPanels.renderLibrary(panelState());
    });
    click("wearBtn", () => { if (selectedAvatar >= 0) sendAction({ kind: "wear", slot: selectedAvatar, revision: currentRev }); });
    click("guestAddPubBtn", () => { byId("guestPubInput").value = ""; text("guestPubError", ""); showDialog("guestPublicDialog"); byId("guestPubInput").focus(); });
    byId("guestPubForm").addEventListener("submit", e => {
      e.preventDefault();
      const value = byId("guestPubInput").value.trim();
      if (!value) { text("guestPubError", "Paste an avatar link or avtr_ ID."); return; }
      sendAction({ kind: "addPublic", value, revision: currentRev });
      closeDialog("guestPublicDialog");
    });
  }

  return {
    init,
    applyContext,
    handleEvent,
    sendCtrl,
    sendAction,
    context: () => ctx,
    revision: () => currentRev,
    openPairDialog,
    openManageLink,
    selectSubtab
  };
})();

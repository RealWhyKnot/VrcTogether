"use strict";

const avatarLinks = (() => {
  let phase = "";
  let mode = "host";
  let pendingId = null;
  let invite = "";
  let number = "";
  let editing = null;
  let standbyPending = 0;
  let standbyDraft = null;
  let standbyDraftId = null;

  function activeLink() {
    const ctx = avatarsUi.context();
    return ctx?.links?.find(link => link.id === ctx.activeId);
  }

  function render(ctx, connected) {
    const links = ctx.links || [];
    const choices = links.map(link => ({
      id: link.id,
      name: `${link.label} · ${link.owner ? "Sharing" : "Control"}`,
      status: link.live ? "Connected" : link.paused ? "Paused" : link.editing ? "Editing access" : "Waiting"
    }));
    if (ctx.draftActive) {
      choices.push({ id: "draft", name: connected ? "Temporary connection" : "New connection", status: connected ? "Connected" : "Pairing" });
    }
    const current = choices.find(choice => choice.id === ctx.activeId);
    const link = activeLink();
    visible("avatarsBar", choices.length > 0);
    visible("pairNewBtn", !ctx.draftActive);
    visible("linkSelect", choices.length > 1);
    visible("linkName", choices.length === 1);
    const select = byId("linkSelect");
    reconcileRows(select, choices, choice => choice.id, choice => new Option(choice.name, choice.id), (option, choice) => {
      if (option.text !== choice.name) option.text = choice.name;
    });
    select.value = ctx.activeId || "";
    select.title = current ? `${current.name} · ${current.status}` : "Paired friend";
    text("linkName", current?.name || "");
    const dot = byId("linkDot");
    dot.className = "status-dot" + (connected || link?.live ? " on" : link?.connecting ? " warn" : "");
    dot.title = current?.status || "";
    const canPause = Boolean(link?.live || link?.connecting || link?.editing);
    visible("linkPauseBtn", link ? canPause || (!link.paused && link.ready) : ctx.draftActive && connected);
    text("linkPauseBtn", link ? canPause ? "Pause" : "Resume" : "Stop");
    visible("linkManageBtn", Boolean(link));
  }

  function renderStandby(ctx) {
    const link = activeLink();
    visible("standbyResumeBtn", Boolean(link?.paused));
    visible("standbyEditBtn", Boolean(link?.owner && link.ready && !link.editing));
    if (link?.paused) {
      text("standbyTitle", `${link.label} is paused`);
      text("standbyHint", "");
    } else if (link?.owner && !link.ready) {
      text("standbyTitle", "Waiting for VRChat");
      text("standbyHint", !ctx.running ? "Start VRChat to connect." : !ctx.available ? "Enable OSC in VRChat’s Action Menu." : "Open VRChat with the matching account.");
    } else {
      text("standbyTitle", link ? `Waiting for ${link.label}…` : "Connecting…");
      text("standbyHint", "");
    }
    const showAccess = Boolean(link?.owner && link.access);
    visible("standbyAccess", showAccess);
    if (showAccess) {
      const a = standbyPending > 0 && standbyDraft && standbyDraftId === link.id ? standbyDraft : link.access;
      const osc = a.osc || {};
      byId("standbyAllToggles").checked = Boolean(a.allToggles);
      byId("standbyOwned").checked = Boolean(a.owned);
      byId("standbyPublic").checked = Boolean(a.public?.share);
      visible("standbyPublicAddRow", Boolean(a.public?.share));
      byId("standbyPublicAdd").checked = Boolean(a.public?.add);
      byId("standbyHeight").checked = Boolean(osc.height);
      byId("standbyChatbox").checked = Boolean(osc.chatbox);
      byId("standbyMovement").checked = Boolean(osc.movement);
      byId("standbyVoice").checked = Boolean(osc.voice);
      byId("standbyCamera").checked = Boolean(osc.camera);
      const avatarsExprOn = Boolean(a.allToggles && a.owned && a.public?.share && a.public?.add);
      byId("standbyQuickAvatarsExprBtn").setAttribute("aria-pressed", String(avatarsExprOn));
      const allOn = Boolean(
        avatarsExprOn
        && osc.height && osc.chatbox && osc.movement && osc.voice && osc.camera
      );
      text("standbyToggleAllBtn", allOn ? "Turn all off" : "Allow all");
    }
  }

  function standbyAccessBase(link) {
    const src = standbyPending > 0 && standbyDraft && standbyDraftId === link.id ? standbyDraft : link.access;
    return {
      allToggles: Boolean(src?.allToggles),
      owned: Boolean(src?.owned),
      public: { share: Boolean(src?.public?.share), add: Boolean(src?.public?.add) },
      osc: {
        height: Boolean(src?.osc?.height),
        chatbox: Boolean(src?.osc?.chatbox),
        movement: Boolean(src?.osc?.movement),
        voice: Boolean(src?.osc?.voice),
        camera: Boolean(src?.osc?.camera)
      }
    };
  }

  function pushStandbyAccess(patch) {
    const link = activeLink();
    if (!link?.owner || !link.access) return;
    const merged = standbyAccessBase(link);
    if (patch.allToggles !== undefined) merged.allToggles = patch.allToggles;
    if (patch.owned !== undefined) merged.owned = patch.owned;
    if (patch.public !== undefined) merged.public = { share: Boolean(patch.public.share), add: Boolean(patch.public.add) };
    if (patch.osc !== undefined) merged.osc = { ...merged.osc, ...patch.osc };
    standbyDraft = merged;
    standbyDraftId = link.id;
    standbyPending++;
    renderStandby(avatarsUi.context());
    const cmd = { kind: "updateAccess", id: link.id };
    if (patch.allToggles !== undefined) cmd.allToggles = merged.allToggles;
    if (patch.owned !== undefined) cmd.owned = merged.owned;
    if (patch.public !== undefined) cmd.public = { ...merged.public };
    if (patch.osc !== undefined) cmd.osc = { ...merged.osc };
    avatarsUi.sendCtrl(cmd).finally(() => {
      standbyPending = Math.max(0, standbyPending - 1);
      if (standbyPending === 0) {
        standbyDraft = null;
        standbyDraftId = null;
        renderStandby(avatarsUi.context());
      }
    });
  }

  function choose(next) {
    mode = next;
    const joining = mode === "join";
    byId("pairModeHost").setAttribute("aria-pressed", String(!joining));
    byId("pairModeJoin").setAttribute("aria-pressed", String(joining));
    visible("pairJoinFields", joining);
    text("pairStartBtn", joining ? "Join" : "Choose controls");
    text("pairError", "");
    byId("pairCodeInput").removeAttribute("aria-invalid");
    byId(joining ? "pairCodeInput" : "pairLabel").focus();
  }

  function showPhase(next) {
    phase = next;
    visible("pairChoose", phase === "choose");
    visible("pairInvite", phase === "invite" || phase === "joining");
    visible("pairConfirm", phase === "confirm");
    visible("copyInviteBtn", phase === "invite");
    text("pairInviteStatus", phase === "joining" ? "Connecting…" : "Waiting for friend…");
    showDialog("pairDialog");
  }

  function openPairDialog(next) {
    if (byId("pairDialog").open || avatarsUi.context()?.draftActive) return;
    byId("pairLabel").value = "";
    byId("pairCodeInput").value = "";
    showPhase("choose");
    choose(next);
  }

  function showInvite(id, code) {
    pendingId = id;
    invite = code;
    showPhase("invite");
    byId("copyInviteBtn").focus();
  }

  function confirm(id, digits, owner, remember) {
    pendingId = id;
    number = digits;
    text("matchDigits", digits);
    visible("pairConfirmRememberRow", Boolean(owner && remember));
    visible("pairApproveBtn", Boolean(owner));
    byId("pairApproveBtn").disabled = false;
    showPhase("confirm");
    byId("pairDeclineBtn").focus();
  }

  function retryPair(id, message) {
    const dialog = byId("pairDialog");
    if (id !== pendingId || !dialog.open || !message) return false;
    pendingId = null;
    invite = number = "";
    text("matchDigits", "");
    showPhase("choose");
    choose(mode);
    text("pairError", message);
    if (mode === "join") {
      byId("pairCodeInput").setAttribute("aria-invalid", "true");
      byId("pairCodeInput").select();
    }
    return true;
  }

  function finishPair() {
    phase = "";
    pendingId = null;
    invite = "";
    number = "";
    byId("pairCodeInput").value = "";
    text("matchDigits", "");
    closeDialog("pairDialog");
  }

  function cancelPair() {
    const id = pendingId;
    finishPair();
    if (id) avatarsUi.sendCtrl({ kind: "stop", id });
  }

  function openManageLink() {
    const link = activeLink();
    if (!link) return;
    editing = link.id;
    byId("linkLabelInput").value = link.label;
    byId("linkSyncHome").checked = Boolean(link.syncHome);
    byId("linkFollowFriend").checked = Boolean(link.followFriend);
    text("linkFormError", "");
    showDialog("linkDialog");
    byId("linkLabelInput").focus();
  }

  async function startPair(fail) {
    const label = byId("pairLabel").value.trim();
    const field = byId("pairCodeInput");
    const code = field.value.trim();
    const join = mode === "join";
    if (join && !code) return fail("Paste the invite code from your friend.", field);
    const session = byId("pairDialog").session;
    pendingId = "draft";
    const command = join ? { kind: "join", code, remember: byId("pairJoinRemember").checked, label } : { kind: "host", label };
    const result = await avatarsUi.sendCtrl(command, fail);
    if (!byId("pairDialog").open || byId("pairDialog").session !== session || phase !== "choose") return;
    if (!result) pendingId = null;
    else if (!pendingId) return;
    else if (join) {
      showPhase("joining");
      byId("pairCancelWait").focus();
    }
    else finishPair();
  }

  function init() {
    byId("linkSelect").addEventListener("change", e => {
      avatarsUi.sendCtrl({ kind: "select", id: e.target.value });
    });
    click("pairNewBtn", () => openPairDialog("host"));
    click("startHostBtn", () => openPairDialog("host"));
    click("startJoinBtn", () => openPairDialog("join"));
    click("pairModeHost", () => choose("host"));
    click("pairModeJoin", () => choose("join"));
    formAction(byId("pairChoose"), "pairError", startPair);
    copyLink(byId("copyInviteBtn"), () => invite, "Copied invite code", () => text("pairInviteStatus", "Couldn’t copy the code. Try again."));
    for (const id of ["pairCancelWait", "pairDeclineBtn"]) click(id, cancelPair);
    byId("pairDialog").addEventListener("close", () => {
      if (phase && !byId("pairDialog").open) cancelPair();
    });
    click("pairApproveBtn", async () => {
      const button = byId("pairApproveBtn");
      button.disabled = true;
      const ok = await avatarsUi.sendAction({
        kind: "approve", number,
        remember: !byId("pairConfirmRememberRow").hidden && byId("pairConfirmRemember").checked
      });
      if (!ok) button.disabled = false;
    });
    click("linkPauseBtn", () => {
      const link = activeLink();
      if (link) {
        const kind = link.live || link.connecting || link.editing ? "pause" : "resume";
        avatarsUi.sendCtrl({ kind, id: link.id });
      } else if (avatarsUi.context()?.draftActive) {
        avatarsUi.sendCtrl({ kind: "stop", id: "draft" });
      }
    });
    click("linkManageBtn", openManageLink);
    click("standbyResumeBtn", () => {
      const link = activeLink();
      if (link?.paused) avatarsUi.sendCtrl({ kind: "resume", id: link.id });
    });
    click("standbyEditBtn", () => {
      const link = activeLink();
      if (link?.owner) avatarsUi.sendCtrl({ kind: "edit", id: link.id });
    });
    byId("standbyAllToggles").addEventListener("change", e => pushStandbyAccess({ allToggles: e.target.checked }));
    byId("standbyOwned").addEventListener("change", e => pushStandbyAccess({ owned: e.target.checked }));
    for (const id of ["standbyPublic", "standbyPublicAdd"]) {
      byId(id).addEventListener("change", () => {
        const share = byId("standbyPublic").checked;
        if (!share) byId("standbyPublicAdd").checked = false;
        visible("standbyPublicAddRow", share);
        pushStandbyAccess({ public: { share, add: share && byId("standbyPublicAdd").checked } });
      });
    }
    for (const [id, key] of [
      ["standbyHeight", "height"],
      ["standbyChatbox", "chatbox"],
      ["standbyMovement", "movement"],
      ["standbyVoice", "voice"],
      ["standbyCamera", "camera"]
    ]) {
      byId(id).addEventListener("change", e => pushStandbyAccess({ osc: { [key]: e.target.checked } }));
    }
    click("standbyQuickAvatarsExprBtn", () => {
      const link = activeLink();
      if (!link?.owner || !link.access) return;
      const a = standbyAccessBase(link);
      const on = Boolean(a.allToggles && a.owned && a.public.share && a.public.add);
      const enable = !on;
      pushStandbyAccess({
        allToggles: enable,
        owned: enable,
        public: { share: enable, add: enable }
      });
    });
    click("standbyToggleAllBtn", () => {
      const link = activeLink();
      if (!link?.owner || !link.access) return;
      const a = standbyAccessBase(link);
      const osc = a.osc;
      const allOn = Boolean(
        a.allToggles && a.owned && a.public.share && a.public.add
        && osc.height && osc.chatbox && osc.movement && osc.voice && osc.camera
      );
      const enable = !allOn;
      pushStandbyAccess({
        allToggles: enable,
        owned: enable,
        public: { share: enable, add: enable },
        osc: { height: enable, chatbox: enable, movement: enable, voice: enable, camera: enable }
      });
    });
    formAction(byId("linkForm"), "linkFormError", fail => {
      if (!editing) return false;
      return avatarsUi.sendCtrl({
        kind: "updateLink", id: editing, label: byId("linkLabelInput").value.trim(),
        syncHome: byId("linkSyncHome").checked, followFriend: byId("linkFollowFriend").checked
      }, fail);
    });
    click("linkForgetBtn", async () => {
      const id = editing;
      if (!id || !await confirmAction("Forget friend?", "You’ll need a new invite code to reconnect.", "Forget")) return;
      const next = await avatarsUi.sendCtrl({ kind: "forget", id }, msg => text("linkFormError", msg));
      if (next && editing === id) closeDialog("linkDialog");
    });
  }

  return { init, render, renderStandby, showInvite, confirm, finishPair, retryPair };
})();

"use strict";

const avatarLinks = (() => {
  let phase = "";
  let mode = "host";
  let pendingId = null;
  let invite = "";
  let number = "";
  let editing = null;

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

"use strict";

const homesUi = (() => {
  let editingHomeLink = null;
  let draftLink = "";

  function renderWorldBar(s) {
    const worldTitle = s.world || (s.running ? "Not in a world" : "VRChat closed");
    text("worldName", worldTitle);

    const info = s.roomInfo;
    if (s.world && info && (info.capacity > 0 || info.region)) {
      const parts = [];
      if (info.capacity > 0) parts.push(`${info.users}/${info.capacity}`);
      if (info.region) parts.push(info.region);
      text("roomInfo", parts.join(" · "));
      visible("roomInfo", true);
    } else {
      visible("roomInfo", false);
    }

    const present = s.presentNames || [];
    if (s.world && present.length) {
      const shown = present.slice(0, 3).join(", ");
      const extra = present.length > 3 ? ` +${present.length - 3}` : "";
      text("presentText", `Here: ${shown}${extra}`);
      visible("presentText", true);
    } else {
      visible("presentText", false);
    }

    const recent = s.recentRooms || [];
    const showRejoin = recent.length > 0 && (!s.world || !s.running);
    visible("rejoinBtn", showRejoin);
    if (showRejoin) {
      text("rejoinLabel", `Rejoin ${recent[0].name}`);
      byId("rejoinBtn").disabled = Boolean(s.opening);
    }

    const showCopyWorld = Boolean(s.worldLink) && !s.atHome;
    visible("copyWorldBtn", showCopyWorld);

    if (s.queueReady) {
      text("queueText", `Queue ready: ${s.queueReady.world}`);
      visible("queueBanner", true);
    } else {
      visible("queueBanner", false);
    }
  }

  function renderHomes(s, avatarCtx) {
    const enabled = Boolean(s.settings?.homeEnabled);
    visible("homesSection", enabled);
    if (!enabled) return;

    const active = s.settings.home || null;
    const saved = s.settings.homes?.length ? s.settings.homes : (active ? [active] : []);
    const hasHome = Boolean(active || saved.length);

    text("homesCount", saved.length ? `${saved.length}/8` : "");
    visible("homesEmpty", !hasHome);
    visible("activeHomeCard", Boolean(active));
    visible("homeSwitches", Boolean(active));

    const canSync = Boolean(
      active && (avatarCtx?.links || []).some(l => l.live && l.syncHome)
    );
    visible("syncHomeBtn", canSync);

    if (active) {
      text("activeHomeName", active.name || "Shared home");
      const btn = byId("openHomeBtn");
      btn.disabled = Boolean(s.opening || s.atHome);
      btn.querySelector("span").textContent = s.atHome ? "At home" : (s.running ? "Open home" : "Launch home");
      byId("swRedirectHome").checked = Boolean(s.settings.redirectHome);
    }

    const list = byId("homesList");
    const others = saved.filter(h => !active || h.link !== active.link);
    visible("homesList", others.length > 0);
    if (others.length > 0) {
      const nodes = others.map(home => {
        const row = element("div", "home-row");
        const nameEl = element("span", "home-row-name clip", home.name || "Saved home");
        nameEl.title = home.name || "Saved home";
        const actions = element("div", "roster-actions");
        const useBtn = element("button", "ghost sm", "Use");
        useBtn.type = "button";
        useBtn.addEventListener("click", () => send({ kind: "selectHome", link: home.link }));
        const openBtn = element("button", "sm", "Open");
        openBtn.type = "button";
        openBtn.disabled = Boolean(s.opening);
        openBtn.addEventListener("click", () => send({ kind: "openInstance", link: home.link }));
        const editBtn = element("button", "ghost icon-btn sm");
        editBtn.type = "button";
        labelButton(editBtn, "Edit home");
        editBtn.append(glyph("edit"));
        editBtn.addEventListener("click", () => openEdit(home));
        actions.append(useBtn, openBtn, editBtn);
        row.append(nameEl, actions);
        return row;
      });
      list.replaceChildren(...nodes);
    } else {
      list.replaceChildren();
    }
  }

  function setHomeSource(useCurrent) {
    byId("homeSrcCurrent").setAttribute("aria-pressed", String(useCurrent));
    byId("homeSrcLink").setAttribute("aria-pressed", String(!useCurrent));
    const linkInput = byId("homeLinkInput");
    const nameInput = byId("homeNameInput");
    if (useCurrent && state.worldLink) {
      if (linkInput.value && linkInput.value !== formatLaunchHttps(state.worldLink)) {
        draftLink = linkInput.value;
      }
      linkInput.value = formatLaunchHttps(state.worldLink);
      if (!nameInput.value.trim() && state.world) nameInput.value = state.world;
    } else {
      linkInput.value = draftLink;
    }
    text("homeFormError", "");
  }

  function openAdd() {
    editingHomeLink = null;
    draftLink = "";
    text("homeDlgTitle", state.settings?.home ? "Add home" : "Set home");
    visible("homeSourceRow", Boolean(state.worldLink));
    visible("homeRemoveBtn", false);
    visible("homeActivateRow", Boolean(state.settings?.home));
    byId("homeActivateBox").checked = true;
    byId("homeLinkInput").value = "";
    byId("homeNameInput").value = "";
    text("homeFormError", "");
    if (state.worldLink) setHomeSource(true);
    else setHomeSource(false);
    showDialog("homeDialog");
    (state.worldLink ? byId("homeNameInput") : byId("homeLinkInput")).focus();
  }

  function openEdit(home) {
    if (!home) return;
    editingHomeLink = home.link;
    draftLink = formatLaunchHttps(home.link);
    text("homeDlgTitle", "Edit home");
    visible("homeSourceRow", Boolean(state.worldLink));
    visible("homeRemoveBtn", true);
    visible("homeActivateRow", false);
    byId("homeSrcCurrent").setAttribute("aria-pressed", "false");
    byId("homeSrcLink").setAttribute("aria-pressed", "true");
    byId("homeLinkInput").value = draftLink;
    byId("homeNameInput").value = home.name || "";
    text("homeFormError", "");
    showDialog("homeDialog");
    byId("homeNameInput").focus();
  }

  function init() {
    click("addHomeBtn", openAdd);
    click("addFirstHomeBtn", openAdd);
    click("editActiveHomeBtn", () => openEdit(state.settings?.home));
    click("openHomeBtn", () => send({ kind: "openHome" }));
    click("syncHomeBtn", () => send({ kind: "syncHome", linkId: null }));
    click("rejoinBtn", () => {
      const target = state.recentRooms?.[0];
      if (target) send({ kind: "openInstance", link: target.link });
    });
    click("queueJoin", () => {
      if (state.queueReady) send({ kind: "openInstance", link: state.queueReady.link });
    });
    click("queueDismiss", () => send({ kind: "dismissQueue" }));
    copyLink(
      byId("copyWorldBtn"),
      () => formatLaunchHttps(state.worldLink),
      "Copied current world link",
      () => showFeedback("Couldn’t copy link.", true)
    );
    copyLink(
      byId("copyHomeBtn"),
      () => formatLaunchHttps(state.settings?.home?.link),
      "Copied home link",
      () => showFeedback("Couldn’t copy link.", true)
    );
    byId("swRedirectHome").addEventListener("change", e => {
      send({ kind: "switch", flag: "redirectHome", enabled: e.target.checked });
    });
    click("homeSrcCurrent", () => setHomeSource(true));
    click("homeSrcLink", () => setHomeSource(false));
    byId("homeForm").addEventListener("submit", async e => {
      e.preventDefault();
      const link = byId("homeLinkInput").value.trim();
      const name = byId("homeNameInput").value.trim();
      const action = editingHomeLink
        ? { kind: "editHome", current: editingHomeLink, link, name }
        : { kind: "addHome", link, name, activate: byId("homeActivateBox").checked };
      const ok = await send(action, null, msg => text("homeFormError", msg));
      if (ok) closeDialog("homeDialog");
    });
    click("homeRemoveBtn", async () => {
      if (!editingHomeLink) return;
      const ok = await confirmAction("Remove saved home?", "This removes the home from your list.", "Remove");
      if (!ok) return;
      if (await send({ kind: "removeSavedHome", link: editingHomeLink }, null, msg => text("homeFormError", msg))) {
        closeDialog("homeDialog");
      }
    });
  }

  return { init, renderWorldBar, renderHomes, openAdd };
})();

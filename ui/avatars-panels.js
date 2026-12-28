"use strict";

function paginate(prefix, page, total) {
  const pages = Math.max(1, total || 1);
  visible(prefix + "Pager", pages > 1);
  text(prefix + "Page", `${page + 1} / ${pages}`);
  const prev = byId(prefix + "Prev");
  const next = byId(prefix + "Next");
  if (prev) prev.disabled = page <= 0;
  if (next) next.disabled = page + 1 >= pages;
}

const avatarPanels = (() => {
  function displayOscName(raw) {
    return String(raw || "").replace(/\\u([0-9a-fA-F]{4})/g, (_, hex) => String.fromCharCode(Number("0x" + hex)));
  }

  function matchesOscFilter(name, filter) {
    const tokens = filter ? filter.split(/\s+/).filter(Boolean) : [];
    if (!tokens.length) return true;
    const raw = name.toLowerCase();
    const decoded = displayOscName(name).toLowerCase();
    const norm = decoded.replace(/[/_-]+/g, " ");
    return tokens.every(tok => raw.includes(tok) || decoded.includes(tok) || norm.includes(tok));
  }

  function makeWheelCenter(title, sub) {
    const center = element("div", "wheel-center");
    center.setAttribute("aria-hidden", "true");
    center.append(element("span", "center-title", title), element("span", "center-sub", sub));
    return center;
  }

  function renderLooks(state) {
    const show = Boolean(state.liveMode && (state.guestMenu || state.ownerDraft));
    visible("looksBar", show);
    if (!show) return;
    visible("restoreLookBtn", state.canRestore);
    const list = byId("looksList");
    const nodes = state.looks.map((name, slot) => {
      const chip = element("div", "look-chip");
      const applyBtn = element("button", "look-apply", name);
      applyBtn.type = "button";
      applyBtn.title = name;
      applyBtn.addEventListener("click", () => state.sendAction({ kind: "applyLook", slot, revision: state.currentRev }));
      const delBtn = element("button", "look-del");
      delBtn.type = "button";
      labelButton(delBtn, `Remove look ${name}`);
      delBtn.append(glyph("x"));
      delBtn.addEventListener("click", () => state.sendAction({ kind: "deleteLook", slot, revision: state.currentRev }));
      chip.append(applyBtn, delBtn);
      return chip;
    });
    list.replaceChildren(...nodes);
  }

  function renderOwnerToggles(state) {
    const draft = state.ownerDraft;
    if (!draft) return;
    actionMenu.reset();
    byId("expressions").dataset.vrcMenu = "false";
    byId("wheel").classList.remove("vrc-wheel");
    visible("wheelCaption", false);
    visible("up", false);
    visible("crumbs", false);
    visible("folder", true);
    text("folder", "Toggles");
    visible("ownerScopeRow", true);
    visible("togglePager", false);

    const filter = byId("toggleFilter").value.trim().toLowerCase();
    const list = byId("toggles");
    const wheel = byId("wheel");
    const items = draft.toggles.filter(([name]) => matchesOscFilter(name, filter));
    const sel = new Set(draft.selected);

    const allInView = items.length > 0 && items.every(([n]) => sel.has(n));
    const someInView = items.some(([n]) => sel.has(n));
    const scopeBox = byId("selectAllBox");
    scopeBox.checked = allInView;
    scopeBox.indeterminate = !allInView && someInView;
    scopeBox.disabled = items.length === 0;
    visible("ownerScopeRow", items.length > 0);
    text("selectAllLabel", filter ? `All matching (${items.length})` : `All toggles (${items.length})`);
    const canShare = Boolean(
      sel.size > 0 ||
      draft.allToggles ||
      byId("allowOwned").checked ||
      byId("allowPublic").checked
    );
    byId("ownerApplyBtn").disabled = !canShare;

    visible("noMatches", !items.length);
    visible("wheel", items.length > 0);
    visible("blankWheel", !items.length);
    text("noToggles", filter ? "No toggles match your search" : "No toggles on this avatar");

    const toggleItem = name => {
      if (sel.has(name)) {
        sel.delete(name);
        draft.allToggles = false;
        byId("allowAllToggles").checked = false;
      } else {
        sel.add(name);
      }
      draft.selected = [...sel];
      renderOwnerToggles(state);
    };

    const rows = items.map(([name]) => {
      const row = element("label", "switch-row");
      const span = element("span", "clip", displayOscName(name));
      span.title = name;
      const box = element("input");
      box.type = "checkbox";
      box.checked = sel.has(name);
      box.addEventListener("change", () => toggleItem(name));
      row.append(span, box);
      return row;
    });
    list.replaceChildren(...rows);

    const slice = items.slice(0, 8);
    const count = slice.length;
    const arc = count > 0 ? (Math.PI * 2) / count : 0;
    const wheelNodes = slice.map(([name], i) => {
      const angle = i * arc;
      const btn = element("button", "wedge");
      btn.type = "button";
      btn.setAttribute("role", "switch");
      btn.setAttribute("aria-checked", String(sel.has(name)));
      const label = displayOscName(name);
      labelButton(btn, label);
      if (count > 1) btn.style.clipPath = actionPuppets.sector(angle, arc);
      const content = element("span", "wedge-content");
      const [x, y] = actionPuppets.point(angle, 35);
      content.style.left = x + "%";
      content.style.top = y + "%";
      content.append(element("span", "wedge-name", label));
      btn.append(content);
      btn.addEventListener("click", () => toggleItem(name));
      return btn;
    });
    wheel.classList.toggle("dense", count >= 8);
    wheel.replaceChildren(
      ...wheelNodes,
      makeWheelCenter("Shared", `${sel.size} / ${draft.toggles.length}`)
    );
  }

  function renderGuestExpressions(state) {
    const guest = state.guestMenu;
    if (!guest) return;
    visible("ownerScopeRow", false);
    if (guest.expressionMenu?.items?.length) {
      byId("expressions").dataset.vrcMenu = "true";
      byId("wheel").classList.add("vrc-wheel");
      actionMenu.open(guest.expressionMenu);
      for (const [slot, data] of state.cachedIcons) {
        actionMenu.receiveIcon(slot, data);
      }
      actionMenu.loadIcons();
      return;
    }
    actionMenu.reset();
    byId("expressions").dataset.vrcMenu = "false";
    byId("wheel").classList.remove("vrc-wheel");
    visible("wheelCaption", false);
    visible("up", false);
    visible("crumbs", false);
    visible("folder", true);
    text("folder", "Expressions");
    visible("togglePager", false);

    const filter = byId("toggleFilter").value.trim().toLowerCase();
    const entries = guest.toggles
      .map(([name, val], slot) => ({ name, val: Boolean(val), slot }))
      .filter(item => matchesOscFilter(item.name, filter));

    visible("noMatches", !entries.length);
    visible("wheel", entries.length > 0);
    visible("blankWheel", !entries.length);
    text("noToggles", filter ? "No controls match your search" : "No controls shared");

    const rows = entries.map(item => {
      const row = element("label", "switch-row");
      const span = element("span", "clip", item.name);
      span.title = item.name;
      const input = element("input");
      input.type = "checkbox";
      input.setAttribute("role", "switch");
      input.checked = item.val;
      input.addEventListener("change", () => {
        state.sendAction({ kind: "set", slot: item.slot, enabled: input.checked, revision: state.currentRev });
      });
      row.append(span, input);
      return row;
    });
    byId("toggles").replaceChildren(...rows);

    const slice = entries.slice(0, 8);
    const count = slice.length;
    const arc = count > 0 ? (Math.PI * 2) / count : 0;
    const wheelNodes = slice.map((item, i) => {
      const angle = i * arc;
      const btn = element("button", "wedge");
      btn.type = "button";
      btn.setAttribute("role", "switch");
      btn.setAttribute("aria-checked", String(item.val));
      labelButton(btn, item.name);
      if (count > 1) btn.style.clipPath = actionPuppets.sector(angle, arc);
      const content = element("span", "wedge-content");
      const [x, y] = actionPuppets.point(angle, 35);
      content.style.left = x + "%";
      content.style.top = y + "%";
      content.append(element("span", "wedge-name", item.name));
      btn.append(content);
      btn.addEventListener("click", () => {
        state.sendAction({ kind: "set", slot: item.slot, enabled: !item.val, revision: state.currentRev });
      });
      return btn;
    });
    const wheel = byId("wheel");
    wheel.classList.toggle("dense", count >= 8);
    wheel.replaceChildren(...wheelNodes, makeWheelCenter("Expressions", `${entries.length}`));
  }

  function renderLibrary(state) {
    const avatars = state.guestMenu?.avatars || [];
    visible("guestAddPubBtn", Boolean(state.guestMenu?.canAdd));

    let up = 0, pur = 0, pub = 0;
    for (const a of avatars) {
      if (a.public) pub++;
      else if (a.purchased) pur++;
      else up++;
    }
    const sel = byId("avatarCat");
    if (sel) {
      const labels = {
        all: `All (${avatars.length})`,
        uploads: `Uploaded (${up})`,
        purchases: `Purchased (${pur})`,
        public: `Public (${pub})`
      };
      for (const opt of sel.options) {
        if (labels[opt.value]) opt.textContent = labels[opt.value];
      }
      sel.value = state.libCategory;
    }

    const query = byId("avatarSearch").value.trim().toLowerCase();
    const filtered = avatars
      .map((a, slot) => ({ ...a, slot }))
      .filter(a => {
        if (state.libCategory === "uploads" && (a.public || a.purchased)) return false;
        if (state.libCategory === "purchases" && !a.purchased) return false;
        if (state.libCategory === "public" && !a.public) return false;
        return !query || a.name.toLowerCase().includes(query);
      });

    const grid = byId("avatarGrid");
    if (!filtered.length) {
      grid.replaceChildren(element("p", "count-text", avatars.length ? "No matching avatars." : "No avatars shared."));
    } else {
      const cards = filtered.map(item => {
        const card = element("button", "avatar-card");
        card.type = "button";
        card.setAttribute("aria-pressed", String(state.selectedAvatar === item.slot));
        const thumb = element("div", "avatar-thumb");
        const jpg = state.previews.get(item.slot);
        if (jpg) {
          const img = element("img");
          img.src = "data:image/jpeg;base64," + jpg;
          img.alt = "";
          thumb.append(img);
        } else {
          thumb.append(glyph("avatar"));
          if (item.preview && !state.requestedPreviews.has(item.slot)) {
            state.requestedPreviews.add(item.slot);
            state.sendAction({ kind: "preview", slot: item.slot, revision: state.currentRev });
          }
        }
        const label = element("span", "avatar-card-name clip", item.name);
        label.title = item.name;
        card.append(thumb, label);
        card.addEventListener("click", () => {
          state.setSelectedAvatar(item.slot);
          renderLibrary(state);
        });
        return card;
      });
      grid.replaceChildren(...cards);
    }

    const picked = avatars[state.selectedAvatar];
    const pImg = byId("previewImg");
    if (picked) {
      const jpg = state.previews.get(state.selectedAvatar);
      if (jpg) {
        const img = element("img");
        img.src = "data:image/jpeg;base64," + jpg;
        img.alt = picked.name;
        pImg.replaceChildren(img);
      } else {
        pImg.replaceChildren(glyph("avatar"));
      }
      text("previewName", picked.name);
      const isWearing = state.guestMenu.current === state.selectedAvatar;
      text("previewKind", isWearing ? "Currently wearing" : picked.public ? "Public" : picked.purchased ? "Purchased" : "Uploaded");
      control("wearBtn", isWearing ? "Wearing" : "Change Into Avatar", isWearing);
    } else {
      pImg.replaceChildren(glyph("avatar"));
      text("previewName", "Select an avatar");
      text("previewKind", "");
      control("wearBtn", "Change Into Avatar", true);
    }
  }

  function renderAccess(state) {
    const draft = state.ownerDraft;
    if (!draft) return;
    byId("allowAllToggles").checked = Boolean(draft.allToggles);
    byId("allowOwned").checked = Boolean(draft.avatars);
    byId("allowPublic").checked = Boolean(draft.public?.share);
    visible("allowPublicAddRow", Boolean(draft.public?.share));
    byId("allowPublicAdd").checked = Boolean(draft.public?.add);

    const list = byId("pubList");
    const items = draft.items || [];
    const nodes = items.map(item => {
      const row = element("div", "pub-row");
      const name = element("span", "clip", item.name);
      name.title = item.name;
      const btns = element("div", "roster-actions");
      const cp = element("button", "ghost icon-btn sm");
      cp.type = "button";
      labelButton(cp, "Copy avatar link");
      cp.append(glyph("copy"));
      copyLink(cp, () => `https://vrchat.com/home/avatar/${item.id}`, "Copied avatar link");
      const rm = element("button", "ghost icon-btn sm");
      rm.type = "button";
      labelButton(rm, `Remove ${item.name}`);
      rm.append(glyph("x"));
      rm.addEventListener("click", () => state.sendAction({ kind: "removePublic", id: item.id, revision: state.currentRev }));
      btns.append(cp, rm);
      row.append(name, btns);
      return row;
    });
    list.replaceChildren(...nodes);
  }

  return { renderLooks, renderOwnerToggles, renderGuestExpressions, renderLibrary, renderAccess, matchesOscFilter };
})();

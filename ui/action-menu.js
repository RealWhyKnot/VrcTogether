"use strict";

const actionMenu = (() => {
  const perPage = 8;
  const iconCache = new Map();
  const iconNodes = new Map();
  let menu = null;
  let params = [];
  let path = [];
  let page = 0;
  let puppet = null;
  let iconLoading;
  let busy = false;
  let hoveredItem = null;
  let draggingSlot = -1;
  let liveWedges = [];
  let liveRows = [];
  let liveRadials = [];
  let axisUpdater = null;
  let pageCount = 1;
  const floatState = new Map();

  function clearFloats() {
    for (const state of floatState.values()) clearTimeout(state.timer);
    floatState.clear();
  }

  function sendFloat(slot, value, final = false) {
    const clamped = Math.max(-1, Math.min(1, Number(value) || 0));
    if (params[slot]) params[slot].value = { kind: "float", value: clamped };
    let state = floatState.get(slot);
    if (!state) {
      state = { next: 0, timer: 0, value: clamped };
      floatState.set(slot, state);
    }
    state.value = clamped;
    const now = performance.now();
    const fire = () => {
      state.timer = 0;
      state.next = performance.now() + 125;
      sendParam(slot, { kind: "float", value: state.value }, true);
    };
    if (final) {
      if (state.timer) {
        clearTimeout(state.timer);
        state.timer = 0;
      }
      fire();
    } else if (now >= state.next && !state.timer) {
      fire();
    } else if (!state.timer) {
      state.timer = setTimeout(fire, Math.max(0, state.next - now));
    }
  }

  function mimeOf(base64) {
    if (base64.startsWith("iVBOR")) return "image/png";
    if (base64.startsWith("UklGR")) return "image/webp";
    return "image/jpeg";
  }

  function dataUrl(slot) {
    const raw = iconCache.get(slot);
    return raw ? "data:" + mimeOf(raw) + ";base64," + raw : "";
  }

  function mountArt(wrap, slot, fallbackGlyph) {
    const cached = slot !== undefined && slot !== null ? iconCache.get(slot) : undefined;
    if (cached) {
      const img = element("img", "wedge-art");
      img.alt = "";
      img.decoding = "async";
      img.src = dataUrl(slot);
      wrap.replaceChildren(img);
    } else {
      wrap.replaceChildren(glyph(fallbackGlyph));
    }
    if (slot !== undefined && slot !== null) {
      let set = iconNodes.get(slot);
      if (!set) {
        set = new Set();
        iconNodes.set(slot, set);
      }
      set.add({ wrap, fallbackGlyph });
    }
  }

  function loadNextIcon() {
    if (iconLoading !== undefined || !menu || byId("expressions").hidden) return;
    for (const slot of iconNodes.keys()) {
      if (!iconCache.has(slot)) {
        iconLoading = slot;
        requestMenuIcon(slot);
        return;
      }
    }
  }

  function receiveIcon(slot, data) {
    if (iconLoading === slot) iconLoading = undefined;
    if (iconCache.size >= 512) iconCache.delete(iconCache.keys().next().value);
    iconCache.set(slot, data || "");
    const nodes = iconNodes.get(slot);
    if (nodes && data) {
      const src = dataUrl(slot);
      for (const { wrap } of nodes) {
        if (!wrap.isConnected) continue;
        const img = element("img", "wedge-art");
        img.alt = "";
        img.decoding = "async";
        img.src = src;
        wrap.replaceChildren(img);
      }
    }
    loadNextIcon();
  }

  function paramOf(slot) {
    return slot !== undefined && slot !== null ? params[slot] : null;
  }

  function isActive(item) {
    const p = paramOf(item.param);
    if (!p) return false;
    const target = item.value ?? 1;
    if (p.value.kind === "bool") return p.value.value === (target !== 0);
    if (p.value.kind === "int") return p.value.value === Math.round(target);
    return Math.abs(p.value.value - target) < 0.01;
  }

  function floatOf(slot, fallback = 0) {
    const p = paramOf(slot);
    if (!p) return fallback;
    if (p.value.kind === "float") return p.value.value;
    if (p.value.kind === "int") return p.value.value;
    return p.value.value ? 1 : 0;
  }

  function percentText(value) {
    return Math.round(Math.max(0, Math.min(1, value)) * 100) + "%";
  }

  function triggerToggle(item) {
    if (busy || item.param === undefined || item.param === null) return;
    const p = paramOf(item.param);
    if (!p) return;
    const activeNow = isActive(item);
    const target = item.value ?? 1;
    if (p.value.kind === "bool") {
      sendParam(item.param, { kind: "bool", value: !p.value.value }, false, true);
    } else if (p.value.kind === "int") {
      sendParam(item.param, { kind: "int", value: activeNow ? 0 : Math.round(target) }, false, true);
    } else {
      sendFloat(item.param, activeNow ? 0 : target, true);
      updateLive();
    }
  }

  function setButtonParam(item, pressed) {
    if (item.param === undefined || item.param === null) return;
    const p = paramOf(item.param);
    if (!p) return;
    const target = item.value ?? 1;
    if (p.value.kind === "bool") {
      sendParam(item.param, { kind: "bool", value: pressed ? target !== 0 : false }, false, true);
    } else if (p.value.kind === "int") {
      sendParam(item.param, { kind: "int", value: pressed ? Math.round(target) : 0 }, false, true);
    } else {
      sendFloat(item.param, pressed ? target : 0, true);
      updateLive();
    }
  }

  function enterTrail(target, segs) {
    if (segs && segs.length) {
      path = [];
      let cur = menu.items || [];
      for (const seg of segs) {
        const found = cur.find(n => n.kind === "subMenu" && n.name === seg);
        if (!found) break;
        path.push(found);
        cur = found.items || [];
      }
    }
    enterSubmenu(target);
  }

  function currentItems() {
    let list = menu ? menu.items : [];
    for (const node of path) list = node.items || [];
    return list;
  }

  function enterSubmenu(item) {
    if (item.param !== undefined && item.param !== null) {
      setButtonParam(item, true);
    }
    puppet = null;
    path.push(item);
    page = 0;
    byId("toggleFilter").value = "";
    draw();
    byId("wheel").querySelector("button")?.focus({ preventScroll: true });
  }

  function popSubmenu() {
    if (puppet) {
      const held = puppet.item;
      if (held.param !== undefined && held.param !== null) setButtonParam(held, false);
      puppet = null;
      draggingSlot = -1;
      draw();
      byId("wheel").querySelector("button")?.focus({ preventScroll: true });
      return;
    }
    if (page > 0) {
      page--;
      draw();
      return;
    }
    const left = path.pop();
    if (left && left.param !== undefined && left.param !== null) {
      setButtonParam(left, false);
    }
    page = 0;
    draw();
    const target = left ? [...byId("wheel").querySelectorAll("button")]
      .find(btn => btn.dataset.name === left.name) : null;
    (target || byId("wheel").querySelector("button"))?.focus({ preventScroll: true });
  }

  function jumpTo(depth) {
    if (puppet) {
      if (puppet.item.param !== undefined && puppet.item.param !== null) setButtonParam(puppet.item, false);
      puppet = null;
      draggingSlot = -1;
    }
    while (path.length > depth) {
      const left = path.pop();
      if (left && left.param !== undefined && left.param !== null) setButtonParam(left, false);
    }
    page = 0;
    byId("toggleFilter").value = "";
    draw();
  }

  function openPuppet(item) {
    if (item.param !== undefined && item.param !== null) setButtonParam(item, true);
    puppet = { item };
    draw();
  }

  function setCenterTitle(primary, secondary) {
    const center = byId("wheel").querySelector(".wheel-center");
    if (!center) return;
    center.querySelector(".center-title").textContent = primary;
    center.querySelector(".center-sub").textContent = secondary || "";
  }

  function hintFor(item) {
    if (!item) return "";
    if (item.kind === "radial" && item.subParams?.length) return percentText(floatOf(item.subParams[0]));
    if (item.kind === "toggle") return isActive(item) ? "On" : "Off";
    if (item.kind === "subMenu") return "Menu";
    return "";
  }

  function makeCenter() {
    const center = element("div", "wheel-center");
    center.setAttribute("aria-hidden", "true");
    const heading = element("span", "center-title", path.at(-1)?.name || menu?.name || "Expressions");
    const sub = element("span", "center-sub", hintFor(hoveredItem));
    center.append(heading, sub);
    return center;
  }

  function makeWedge(slice, index, count) {
    const arc = (Math.PI * 2) / count;
    const angle = index * arc;
    const button = element("button", "wedge");
    button.type = "button";
    if (count > 1) button.style.clipPath = actionPuppets.sector(angle, arc);
    const content = element("span", "wedge-content");
    const [x, y] = actionPuppets.point(angle, 35);
    content.style.left = x + "%";
    content.style.top = y + "%";

    if (slice.back) {
      labelButton(button, "Back");
      button.classList.add("is-back");
      const media = element("span", "wedge-media");
      const wrap = element("span", "wedge-art-wrap");
      wrap.append(glyph("vrc-back"));
      media.append(wrap);
      content.append(media, element("span", "wedge-name", "Back"));
      button.append(content);
      button.addEventListener("click", popSubmenu);
      button.addEventListener("mouseenter", () => setCenterTitle(path.at(-1)?.name || "Expressions", "Back"));
      button.addEventListener("mouseleave", () => setCenterTitle(path.at(-1)?.name || "Expressions", ""));
      return button;
    }

    const item = slice.item;
    button.dataset.name = item.name;
    labelButton(button, item.name);
    if (item.kind === "toggle") button.setAttribute("role", "switch");
    const activeNow = item.kind === "toggle" && isActive(item);
    if (item.kind === "toggle") button.setAttribute("aria-checked", String(activeNow));

    const media = element("span", "wedge-media");
    const ring = element("span", "wedge-active-ring");
    ring.append(glyph("vrc-active-ring"));
    ring.hidden = !activeNow;

    const wrap = element("span", "wedge-art-wrap");
    mountArt(wrap, item.icon, actionPuppets.fallbackFor(item));

    const badge = element("span", "vrc-badge");
    badge.append(glyph(actionPuppets.badgeGlyph(item, activeNow)));
    if (activeNow) badge.classList.add("is-active");

    media.append(ring, wrap, badge);
    const nameEl = element("span", "wedge-name", item.name);
    content.append(media, nameEl);

    if (item.kind === "radial" && item.subParams?.length) {
      const pct = element("span", "wedge-value", percentText(floatOf(item.subParams[0])));
      pct.dataset.radialSlot = String(item.subParams[0]);
      liveRadials.push({ slot: item.subParams[0], pct });
      content.append(pct);
    }

    button.append(content);
    button.addEventListener("mouseenter", () => {
      hoveredItem = item;
      setCenterTitle(item.name, hintFor(item));
    });
    button.addEventListener("mouseleave", () => {
      if (hoveredItem === item) hoveredItem = null;
      setCenterTitle(path.at(-1)?.name || menu?.name || "Expressions", "");
    });

    if (item.kind === "subMenu") {
      button.setAttribute("role", "menuitem");
      button.addEventListener("click", () => slice.trail ? enterTrail(item, slice.trail) : enterSubmenu(item));
    } else if (item.kind === "toggle") {
      button.dataset.paramSlot = String(item.param ?? "");
      liveWedges.push({ item, btn: button, ring, badge });
      button.addEventListener("click", () => triggerToggle(item));
    } else if (item.kind === "button") {
      actionPuppets.bindHold(button, () => busy, pressed => {
        button.classList.toggle("is-held", pressed);
        setButtonParam(item, pressed);
      });
    } else {
      button.addEventListener("click", () => openPuppet(item));
    }
    return button;
  }

  function searchAll(items, trail, query, out) {
    for (const item of items) {
      const pNames = [];
      if (item.param !== undefined && item.param !== null) pNames.push(paramOf(item.param)?.name || "");
      for (const sp of item.subParams || []) pNames.push(paramOf(sp)?.name || "");
      const hay = (trail.join(" ") + " " + item.name + " " + pNames.join(" ").replace(/_/g, " ")).toLowerCase();
      if (item.kind !== "subMenu" && hay.includes(query)) {
        out.push({ item, trail });
      }
      if (item.items?.length) {
        if (item.name.toLowerCase().includes(query)) out.push({ item, trail });
        searchAll(item.items, [...trail, item.name], query, out);
      }
    }
  }

  function makeRow(item, trail) {
    return actionPuppets.makeRow(item, trail, {
      mountArt,
      isActive,
      isBusy: () => busy,
      floatOf,
      sendFloat,
      triggerToggle,
      setButtonParam,
      openPuppet,
      updateLive,
      setDragging: s => { draggingSlot = s; },
      trackRow: entry => liveRows.push(entry),
      trackRadial: entry => liveRadials.push(entry),
      enterTrail
    });
  }

  function draw() {
    if (!menu) return;
    iconNodes.clear();
    liveWedges = [];
    liveRows = [];
    liveRadials = [];
    axisUpdater = null;
    hoveredItem = null;
    const wheel = byId("wheel");
    const list = byId("toggles");
    const filter = byId("toggleFilter").value.trim().toLowerCase();
    const items = currentItems();

    actionPuppets.renderCrumbs(menu.name, path, puppet, jumpTo);
    const showCap = Boolean(puppet || path.length > 0 || page > 0 || filter);
    visible("wheelCaption", showCap);
    visible("up", !!puppet || path.length > 0 || page > 0);
    text("folder", puppet ? puppet.item.name : filter ? "Search results" : path.at(-1)?.name || menu.name || "Expressions");

    if (puppet) {
      pageCount = 1;
      paginate("toggle", 0, 1);
      visible("wheel", true);
      visible("blankWheel", false);
      const api = { floatOf, mountArt, sendFloat, close: popSubmenu, setDragging: s => { draggingSlot = s; } };
      if (puppet.item.kind === "radial") actionPuppets.renderRadial(wheel, puppet.item, api);
      else axisUpdater = actionPuppets.renderAxis(wheel, puppet.item, api);
    } else if (filter) {
      const hits = [];
      searchAll(menu.items, [], filter, hits);
      pageCount = Math.max(1, Math.ceil(hits.length / perPage));
      page = Math.max(0, Math.min(page, pageCount - 1));
      const start = page * perPage;
      const sliceItems = hits.slice(start, start + perPage);
      const slices = sliceItems.map(h => ({ item: h.item, trail: h.trail }));
      wheel.replaceChildren(...slices.map((s, i) => makeWedge(s, i, slices.length)), makeCenter());
      wheel.classList.toggle("dense", slices.length >= 8);
      list.replaceChildren(...hits.slice(0, 128).map(h => makeRow(h.item, h.trail)));
      paginate("toggle", page, Math.ceil(hits.length / perPage));
      visible("wheel", hits.length > 0);
      visible("blankWheel", !hits.length);
      visible("noMatches", !hits.length);
      text("noToggles", "No controls match your search");
      text("toggleHint", "");
      text("toggleCount", hits.length + (hits.length === 1 ? " match" : " matches"));
      loadNextIcon();
      return;
    } else {
      pageCount = Math.max(1, Math.ceil(items.length / perPage));
      page = Math.max(0, Math.min(page, pageCount - 1));
      const start = page * perPage;
      const pageSlice = items.slice(start, start + perPage);
      const hasBack = path.length > 0 || page > 0;
      const slices = (hasBack ? [{ back: true }] : []).concat(pageSlice.map(item => ({ item })));
      wheel.replaceChildren(...slices.map((s, i) => makeWedge(s, i, slices.length)), makeCenter());
      wheel.classList.toggle("dense", slices.length >= 8);
      list.replaceChildren(...items.map(item => makeRow(item, [])));
      list.scrollTop = 0;
      paginate("toggle", page, Math.ceil(items.length / perPage));
      visible("wheel", items.length > 0);
      visible("blankWheel", !items.length);
      visible("noMatches", false);
      text("noToggles", "No controls shared");
      text("toggleHint", "");
      text("toggleCount", items.length + (items.length === 1 ? " item" : " items"));
    }
    loadNextIcon();
  }

  function updateLive() {
    if (!menu) return;
    if (puppet?.item.kind === "radial") {
      const slot = puppet.item.subParams[0];
      if (slot !== draggingSlot) {
        const box = byId("wheel").querySelector(".radial-puppet");
        if (box) {
          const val = Math.max(0, Math.min(1, floatOf(slot)));
          const arc = box.querySelector(".radial-arc");
          const circ = 2 * Math.PI * 42;
          arc?.setAttribute("stroke-dashoffset", (circ * (1 - val)).toFixed(2));
          const pct = box.querySelector(".puppet-pct");
          if (pct) pct.textContent = percentText(val);
        }
      }
    } else if (axisUpdater) {
      axisUpdater();
    }
    for (const { item, btn, ring, badge } of liveWedges) {
      const on = isActive(item);
      btn.setAttribute("aria-checked", String(on));
      btn.setAttribute("aria-disabled", String(busy));
      if (ring) ring.hidden = !on;
      if (badge) {
        badge.classList.toggle("is-active", on);
        badge.querySelector("use")?.setAttribute("href", on ? "#glyph-vrc-play-solid" : "#glyph-vrc-play");
      }
    }
    for (const { item, input, row, state } of liveRows) {
      const on = isActive(item);
      input.checked = on;
      input.disabled = busy;
      row.classList.toggle("on", on);
      if (state) state.textContent = on ? "On" : "Off";
    }
    for (const entry of liveRadials) {
      if (entry.slot === draggingSlot) continue;
      const val = floatOf(entry.slot);
      if (entry.slider && document.activeElement !== entry.slider) {
        entry.slider.value = String(Math.round(Math.max(0, Math.min(1, val)) * 100));
      }
      if (entry.pct) entry.pct.textContent = percentText(val);
    }
    if (hoveredItem) setCenterTitle(hoveredItem.name, hintFor(hoveredItem));
  }

  function open(nextMenu) {
    clearFloats();
    const prevNames = path.map(n => n.name);
    const prevPage = page;
    const prevPuppet = puppet?.item;
    const sameAvatar = !!menu && (
      (menu.name && menu.name === nextMenu.name) ||
      (!menu.name && !nextMenu.name &&
        (menu.items || []).map(i => i.name).join("\0") === (nextMenu.items || []).map(i => i.name).join("\0"))
    );
    menu = nextMenu;
    params = (nextMenu.params || []).map(p => ({ name: p.name, value: { ...p.value } }));
    iconCache.clear();
    path = [];
    if (sameAvatar) {
      let cur = menu.items || [];
      for (const seg of prevNames) {
        const hit = cur.find(n => n.kind === "subMenu" && n.name === seg);
        if (!hit) break;
        path.push(hit);
        cur = hit.items || [];
      }
    }
    const keptPath = sameAvatar && path.length === prevNames.length;
    page = keptPath ? prevPage : 0;
    const keptPuppet = keptPath && prevPuppet
      ? currentItems().find(n => n.name === prevPuppet.name && n.kind === prevPuppet.kind)
      : null;
    puppet = keptPuppet ? { item: keptPuppet } : null;
    iconLoading = undefined;
    busy = false;
    draggingSlot = -1;
    if (!sameAvatar) byId("toggleFilter").value = "";
    draw();
  }

  function updateParamValues(values) {
    if (!menu || values.length !== params.length) return;
    for (let i = 0; i < values.length; i++) {
      if (i === draggingSlot) continue;
      params[i].value = values[i];
    }
    updateLive();
  }

  function reset() {
    clearFloats();
    menu = null;
    params = [];
    path = [];
    page = 0;
    pageCount = 1;
    puppet = null;
    liveWedges = [];
    liveRows = [];
    liveRadials = [];
    axisUpdater = null;
    hoveredItem = null;
    iconCache.clear();
    iconNodes.clear();
    iconLoading = undefined;
    busy = false;
    draggingSlot = -1;
    byId("crumbs").hidden = true;
    byId("crumbs").replaceChildren();
    byId("folder").hidden = false;
  }

  return {
    active: () => !!menu,
    open,
    reset,
    draw,
    back: popSubmenu,
    prevPage() { if (page > 0) { page--; draw(); } },
    nextPage() { if (page + 1 < pageCount) { page++; draw(); } },
    filter() { page = 0; draw(); },
    receiveIcon,
    loadIcons: loadNextIcon,
    updateParamValues,
    setBusy(v) { busy = v; updateLive(); }
  };
})();

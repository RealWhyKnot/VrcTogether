"use strict";

const actionPuppets = (() => {
  function mountIcon(wrap, data, fallback) {
    if (!data) {
      wrap.replaceChildren(glyph(fallback));
      return;
    }
    const mime = data.startsWith("iVBOR") ? "png" : data.startsWith("UklGR") ? "webp" : "jpeg";
    const img = element("img", "wedge-art");
    img.alt = "";
    img.decoding = "async";
    img.addEventListener("error", () => img.replaceWith(glyph(fallback)), { once: true });
    img.src = "data:image/" + mime + ";base64," + data;
    wrap.replaceChildren(img);
  }

  function percentText(value) {
    return Math.round(Math.max(0, Math.min(1, value)) * 100) + "%";
  }

  function renderRadial(wheel, item, api) {
    const slot = item.subParams[0];
    const initial = Math.max(0, Math.min(1, api.floatOf(slot)));
    const panel = element("div", "vrc-puppet");
    const box = element("div", "radial-puppet");
    box.tabIndex = 0;
    box.setAttribute("role", "slider");
    box.setAttribute("aria-label", item.name);
    box.setAttribute("aria-valuemin", "0");
    box.setAttribute("aria-valuemax", "100");
    box.setAttribute("aria-valuenow", String(Math.round(initial * 100)));

    const r = 42;
    const circ = 2 * Math.PI * r;
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("viewBox", "0 0 100 100");
    svg.setAttribute("class", "radial-svg");
    const track = document.createElementNS(ns, "circle");
    track.setAttribute("cx", "50");
    track.setAttribute("cy", "50");
    track.setAttribute("r", String(r));
    track.setAttribute("class", "radial-track");
    const arc = document.createElementNS(ns, "circle");
    arc.setAttribute("cx", "50");
    arc.setAttribute("cy", "50");
    arc.setAttribute("r", String(r));
    arc.setAttribute("class", "radial-arc");
    arc.setAttribute("stroke-dasharray", circ.toFixed(2));
    svg.append(track, arc);

    const readout = element("div", "puppet-center");
    const art = element("span", "wedge-art-wrap");
    api.mountArt(art, item.icon, "vrc-radial");
    const pct = element("strong", "puppet-pct", percentText(initial));
    const title = element("span", "puppet-title", item.name);
    const done = element("button", "puppet-done", "Done");
    done.type = "button";
    done.addEventListener("click", e => { e.stopPropagation(); api.close(); });
    readout.append(art, pct, title, done);

    box.append(svg);
    panel.append(box, readout);
    wheel.replaceChildren(panel);

    const paint = value => {
      const clamped = Math.max(0, Math.min(1, value));
      arc.setAttribute("stroke-dashoffset", (circ * (1 - clamped)).toFixed(2));
      pct.textContent = percentText(clamped);
      box.setAttribute("aria-valuenow", String(Math.round(clamped * 100)));
      const slider = byId("toggles").querySelector(`input[data-radial-slot="${slot}"]`);
      if (slider && document.activeElement !== slider) slider.value = String(Math.round(clamped * 100));
      const label = byId("toggles").querySelector(`small[data-radial-slot="${slot}"]`);
      if (label) label.textContent = percentText(clamped);
    };
    paint(initial);

    const fromEvent = e => {
      const rect = box.getBoundingClientRect();
      const dx = e.clientX - (rect.left + rect.width / 2);
      const dy = e.clientY - (rect.top + rect.height / 2);
      let angle = Math.atan2(dx, -dy);
      if (angle < 0) angle += Math.PI * 2;
      return angle / (Math.PI * 2);
    };

    let activePointer = null;
    box.addEventListener("pointerdown", e => {
      if (e.button !== 0 || activePointer !== null) return;
      activePointer = e.pointerId;
      api.setDragging(slot);
      try { box.setPointerCapture(e.pointerId); } catch {}
      const val = fromEvent(e);
      paint(val);
      api.sendFloat(slot, val, false);
    });
    box.addEventListener("pointermove", e => {
      if (activePointer !== e.pointerId) return;
      const val = fromEvent(e);
      paint(val);
      api.sendFloat(slot, val, false);
    });
    const finish = e => {
      if (activePointer !== e.pointerId) return;
      activePointer = null;
      api.setDragging(-1);
      const val = fromEvent(e);
      paint(val);
      api.sendFloat(slot, val, true);
    };
    box.addEventListener("pointerup", finish);
    box.addEventListener("pointercancel", finish);
    box.addEventListener("keydown", e => {
      if (e.key === "Escape" || e.key === "Backspace") {
        e.preventDefault();
        return api.close();
      }
      const step = e.shiftKey ? 0.01 : 0.05;
      const cur = api.floatOf(slot);
      if (e.key === "ArrowRight" || e.key === "ArrowUp") {
        e.preventDefault();
        const next = Math.min(1, cur + step);
        paint(next);
        api.sendFloat(slot, next, true);
      } else if (e.key === "ArrowLeft" || e.key === "ArrowDown") {
        e.preventDefault();
        const next = Math.max(0, cur - step);
        paint(next);
        api.sendFloat(slot, next, true);
      }
    });
    box.focus({ preventScroll: true });
  }

  function renderAxis(wheel, item, api) {
    const four = item.kind === "fourAxis";
    const box = element("div", "vrc-puppet axis-puppet");
    box.tabIndex = 0;
    box.setAttribute("aria-label", item.name);
    const crossH = element("span", "axis-cross-h");
    const crossV = element("span", "axis-cross-v");
    const puck = element("span", "axis-puck");
    const dirs = ["axis-n", "axis-e", "axis-s", "axis-w"];
    const labels = dirs.map((cls, i) => element("span", "axis-dir " + cls, item.labels?.[i]?.name || ""));
    const footer = element("div", "axis-actions");
    const resetBtn = element("button", "puppet-reset", "Center");
    resetBtn.type = "button";
    const doneBtn = element("button", "puppet-done", "Done");
    doneBtn.type = "button";
    footer.append(resetBtn, doneBtn);
    box.append(crossH, crossV, ...labels, puck, footer);
    wheel.replaceChildren(box);

    const currentXY = () => {
      if (!four) {
        return [
          item.subParams[0] !== undefined ? api.floatOf(item.subParams[0]) : 0,
          item.subParams[1] !== undefined ? api.floatOf(item.subParams[1]) : 0
        ];
      }
      const n = item.subParams[0] !== undefined ? api.floatOf(item.subParams[0]) : 0;
      const e = item.subParams[1] !== undefined ? api.floatOf(item.subParams[1]) : 0;
      const s = item.subParams[2] !== undefined ? api.floatOf(item.subParams[2]) : 0;
      const w = item.subParams[3] !== undefined ? api.floatOf(item.subParams[3]) : 0;
      return [e - w, n - s];
    };

    const place = (x, y) => {
      puck.style.left = (50 + x * 40) + "%";
      puck.style.top = (50 - y * 40) + "%";
    };

    const emitXY = (x, y, final) => {
      place(x, y);
      if (!four) {
        if (item.subParams[0] !== undefined) api.sendFloat(item.subParams[0], x, final);
        if (item.subParams[1] !== undefined) api.sendFloat(item.subParams[1], y, final);
      } else {
        const vals = [Math.max(0, y), Math.max(0, x), Math.max(0, -y), Math.max(0, -x)];
        vals.forEach((v, i) => {
          if (item.subParams[i] !== undefined) api.sendFloat(item.subParams[i], v, final);
        });
      }
    };

    const [startX, startY] = currentXY();
    place(startX, startY);

    const fromEvent = e => {
      const rect = box.getBoundingClientRect();
      const radius = rect.width * 0.42;
      let x = (e.clientX - (rect.left + rect.width / 2)) / radius;
      let y = -((e.clientY - (rect.top + rect.height / 2)) / radius);
      const len = Math.hypot(x, y);
      if (len > 1) { x /= len; y /= len; }
      return [x, y];
    };

    let ptr = null;
    box.addEventListener("pointerdown", e => {
      if (footer.contains(e.target) || e.button !== 0 || ptr !== null) return;
      ptr = e.pointerId;
      try { box.setPointerCapture(e.pointerId); } catch {}
      const [x, y] = fromEvent(e);
      emitXY(x, y, false);
    });
    box.addEventListener("pointermove", e => {
      if (ptr !== e.pointerId) return;
      const [x, y] = fromEvent(e);
      emitXY(x, y, false);
    });
    const end = e => {
      if (ptr !== e.pointerId) return;
      ptr = null;
      const [x, y] = fromEvent(e);
      emitXY(x, y, true);
    };
    box.addEventListener("pointerup", end);
    box.addEventListener("pointercancel", end);
    box.setAttribute("role", "group");
    resetBtn.addEventListener("click", () => emitXY(0, 0, true));
    doneBtn.addEventListener("click", api.close);
    box.addEventListener("keydown", e => {
      if (e.key === "Escape" || e.key === "Backspace") {
        e.preventDefault();
        api.close();
        return;
      }
      const step = e.shiftKey ? 0.01 : 0.05;
      const offsets = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
      if (!Object.hasOwn(offsets, e.key)) return;
      e.preventDefault();
      const [dx, dy] = offsets[e.key];
      const [x, y] = currentXY();
      const scale = Math.max(1, Math.hypot(x + dx, y + dy));
      emitXY((x + dx) / scale, (y + dy) / scale, true);
    });
    box.focus({ preventScroll: true });
    return () => {
      if (ptr !== null) return;
      const [x, y] = currentXY();
      place(x, y);
    };
  }

  function bindHold(el, isBusy, onHold) {
    let held = false;
    let ptr = null;
    const down = e => {
      if (held || isBusy() || (e && e.button !== 0)) return;
      held = true;
      if (e && e.pointerId !== undefined) {
        ptr = e.pointerId;
        try { el.setPointerCapture(e.pointerId); } catch {}
      }
      onHold(true);
    };
    const up = e => {
      if (!held) return;
      if (e && ptr !== null && e.pointerId !== undefined && e.pointerId !== ptr) return;
      held = false;
      ptr = null;
      onHold(false);
    };
    el.addEventListener("pointerdown", down);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
    el.addEventListener("lostpointercapture", up);
    el.addEventListener("blur", up);
    el.addEventListener("keydown", e => {
      if (e.key === " " || e.key === "Enter") { e.preventDefault(); down(); }
    });
    el.addEventListener("keyup", e => {
      if (e.key === " " || e.key === "Enter") { e.preventDefault(); up(); }
    });
  }

  function makeRow(item, trail, api) {
    const title = trail.length ? [...trail, item.name].join(" › ") : item.name;
    const makeThumb = glyphName => {
      const thumb = element("span", "row-thumb");
      api.mountArt(thumb, item.icon, glyphName);
      return thumb;
    };
    const makeMeta = () => {
      const meta = element("span", "row-meta");
      meta.append(element("span", "clip", item.name));
      if (trail.length) meta.append(element("small", "clip row-path", trail.join(" › ")));
      return meta;
    };
    if (item.kind === "subMenu") {
      const btn = element("button", "row folder vrc-row");
      btn.type = "button";
      btn.title = title;
      btn.append(makeThumb("vrc-folder"), makeMeta(), glyph("chevron-right"));
      btn.addEventListener("click", () => api.enterTrail(item, trail));
      return btn;
    }
    if (item.kind === "toggle") {
      const activeNow = api.isActive(item);
      const label = element("label", "row parameter switch vrc-row" + (activeNow ? " on" : ""));
      label.title = title;
      const input = element("input");
      input.type = "checkbox";
      input.checked = activeNow;
      input.disabled = api.isBusy();
      input.setAttribute("role", "switch");
      input.setAttribute("aria-label", item.name);
      input.dataset.paramSlot = String(item.param ?? "");
      input.addEventListener("change", () => api.triggerToggle(item));
      label.append(makeThumb("vrc-person"), makeMeta(), input);
      api.trackRow({ item, input, row: label });
      return label;
    }
    if (item.kind === "radial" && item.subParams?.length) {
      const slot = item.subParams[0];
      const val = api.floatOf(slot);
      const row = element("div", "row vrc-row vrc-radial-row");
      row.title = title;
      const meta = element("div", "row-meta radial-meta");
      const top = element("div", "radial-head");
      top.append(element("span", "clip", item.name));
      const pct = element("small", "radial-pct", percentText(val));
      pct.dataset.radialSlot = String(slot);
      top.append(pct);
      const slider = element("input", "radial-range");
      slider.type = "range";
      slider.min = "0";
      slider.max = "100";
      slider.value = String(Math.round(Math.max(0, Math.min(1, val)) * 100));
      slider.setAttribute("aria-label", item.name);
      slider.dataset.radialSlot = String(slot);
      let activeDrag = false;
      slider.addEventListener("click", e => e.stopPropagation());
      slider.addEventListener("pointerdown", e => {
        e.stopPropagation();
        activeDrag = true;
        api.setDragging?.(slot);
        if (item.param !== undefined && item.param !== null) api.setButtonParam(item, true);
      });
      const finishDrag = () => {
        if (!activeDrag) return;
        activeDrag = false;
        api.setDragging?.(-1);
        if (item.param !== undefined && item.param !== null) api.setButtonParam(item, false);
      };
      slider.addEventListener("pointerup", finishDrag);
      slider.addEventListener("pointercancel", finishDrag);
      slider.addEventListener("blur", finishDrag);
      slider.addEventListener("input", () => {
        const next = Number(slider.value) / 100;
        pct.textContent = percentText(next);
        api.sendFloat(slot, next, false);
        api.updateLive();
      });
      slider.addEventListener("change", () => {
        const next = Number(slider.value) / 100;
        pct.textContent = percentText(next);
        api.sendFloat(slot, next, true);
        finishDrag();
      });
      row.addEventListener("click", () => api.openPuppet(item));
      meta.append(top, slider);
      row.append(makeThumb("vrc-radial"), meta);
      api.trackRadial?.({ slot, slider, pct });
      return row;
    }
    if (item.kind === "button") {
      const btn = element("button", "row vrc-row vrc-btn-row");
      btn.type = "button";
      btn.title = title;
      btn.append(makeThumb("vrc-button"), makeMeta(), element("small", "row-state", "Hold"));
      bindHold(btn, api.isBusy, pressed => api.setButtonParam(item, pressed));
      return btn;
    }
    const btn = element("button", "row folder vrc-row");
    btn.type = "button";
    btn.title = title;
    btn.append(makeThumb("vrc-axis"), makeMeta(), glyph("chevron-right"));
    btn.addEventListener("click", () => api.openPuppet(item));
    return btn;
  }

  function point(angle, radius) {
    return [50 + Math.sin(angle) * radius, 50 - Math.cos(angle) * radius];
  }

  function sector(angle, arc) {
    const pts = ["50% 50%"];
    const steps = Math.ceil(arc * 22);
    for (let i = 0; i <= steps; i++) {
      const [x, y] = point(angle + (arc - 0.008) * (i / steps - 0.5), 51);
      pts.push(x.toFixed(3) + "% " + y.toFixed(3) + "%");
    }
    return "polygon(" + pts.join(",") + ")";
  }

  function fallbackFor(item) {
    if (item.kind === "subMenu") return "vrc-folder";
    if (item.kind === "radial") return "vrc-radial";
    if (item.kind === "twoAxis" || item.kind === "fourAxis") return "vrc-axis";
    if (item.kind === "button") return "vrc-button";
    return "vrc-person";
  }

  function badgeGlyph(item, activeNow) {
    if (item.kind === "subMenu") return "vrc-submenu";
    if (item.kind === "toggle") return activeNow ? "vrc-play-solid" : "vrc-play";
    if (item.kind === "button") return "vrc-button";
    if (item.kind === "radial") return "vrc-radial";
    return "vrc-axis";
  }

  function renderCrumbs(menuName, path, puppet, jumpTo) {
    const nav = byId("crumbs");
    const trail = [{ name: menuName || "Expressions", depth: 0 }, ...path.map((n, i) => ({ name: n.name, depth: i + 1 }))];
    if (puppet) trail.push({ name: puppet.item.name, depth: -1 });
    nav.hidden = trail.length <= 1;
    byId("folder").hidden = !nav.hidden;
    nav.replaceChildren(...trail.flatMap((step, i) => {
      const nodes = [];
      if (i > 0) nodes.push(element("span", "crumb-sep", "›"));
      if (i === trail.length - 1) {
        const cur = element("span", "crumb-current clip", step.name);
        cur.title = step.name;
        nodes.push(cur);
      } else {
        const btn = element("button", "text crumb", step.name);
        btn.type = "button";
        btn.addEventListener("click", () => jumpTo(step.depth));
        nodes.push(btn);
      }
      return nodes;
    }));
  }

  return { mountIcon, renderRadial, renderAxis, makeRow, bindHold, percentText, point, sector, fallbackFor, badgeGlyph, renderCrumbs };
})();

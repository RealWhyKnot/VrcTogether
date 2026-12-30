"use strict";

const oscControls = (() => {
  const CORE_SLIDERS = [
    { key: "zoom", osc: "Zoom", label: "Zoom", min: 20, max: 150, step: 1, def: 45, unit: "" },
    { key: "exposure", osc: "Exposure", label: "Exposure", min: -10, max: 4, step: 0.1, def: 0, unit: "" },
    { key: "focalDistance", osc: "FocalDistance", label: "Focus", min: 0, max: 10, step: 0.1, def: 1.5, unit: "m" },
    { key: "aperture", osc: "Aperture", label: "Aperture", min: 1.4, max: 32, step: 0.1, def: 15, unit: "" }
  ];

  const EXTRA_SLIDERS = [
    { key: "smoothingStrength", osc: "SmoothingStrength", label: "Smoothing", min: 0.1, max: 10, step: 0.1, def: 5, unit: "" },
    { key: "flySpeed", osc: "FlySpeed", label: "Fly speed", min: 0.1, max: 15, step: 0.1, def: 3, unit: "" },
    { key: "turnSpeed", osc: "TurnSpeed", label: "Turn speed", min: 0.1, max: 5, step: 0.1, def: 1, unit: "" },
    { key: "lookAtMeXOffset", osc: "LookAtMeXOffset", label: "Look X", min: -25, max: 25, step: 0.5, def: 0, unit: "" },
    { key: "lookAtMeYOffset", osc: "LookAtMeYOffset", label: "Look Y", min: -25, max: 25, step: 0.5, def: 0, unit: "" },
    { key: "hue", osc: "Hue", label: "Green hue", min: 0, max: 360, step: 1, def: 120, unit: "" },
    { key: "saturation", osc: "Saturation", label: "Saturation", min: 0, max: 100, step: 1, def: 100, unit: "" },
    { key: "lightness", osc: "Lightness", label: "Lightness", min: 0, max: 100, step: 1, def: 50, unit: "" },
    { key: "photoRate", osc: "PhotoRate", label: "Photo rate", min: 0.1, max: 2, step: 0.1, def: 1, unit: "" },
    { key: "duration", osc: "Duration", label: "Duration", min: 0.1, max: 60, step: 0.5, def: 2, unit: "s" }
  ];

  const CORE_TOGGLES = [
    { key: "lookAtMe", osc: "LookAtMe", label: "Look at me" },
    { key: "lock", osc: "Lock", label: "Lock camera" },
    { key: "smoothMovement", osc: "SmoothMovement", label: "Smooth motion" },
    { key: "flying", osc: "Flying", label: "Flying" }
  ];

  const EXTRA_TOGGLES = [
    { key: "greenScreen", osc: "GreenScreen", label: "Green screen" },
    { key: "showUiInCamera", osc: "ShowUIInCamera", label: "Show UI" },
    { key: "localPlayer", osc: "LocalPlayer", label: "Local player" },
    { key: "remotePlayer", osc: "RemotePlayer", label: "Remote players" },
    { key: "environment", osc: "Environment", label: "Environment" },
    { key: "orientationIsLandscape", osc: "OrientationIsLandscape", label: "Landscape" },
    { key: "cameraEars", osc: "CameraEars", label: "Camera audio" },
    { key: "showFocus", osc: "ShowFocus", label: "Focus guide" },
    { key: "autoLevelRoll", osc: "AutoLevelRoll", label: "Auto-level roll" },
    { key: "autoLevelPitch", osc: "AutoLevelPitch", label: "Auto-level pitch" },
    { key: "rollWhileFlying", osc: "RollWhileFlying", label: "Roll while flying" },
    { key: "triggerTakesPhotos", osc: "TriggerTakesPhotos", label: "Trigger takes photo" },
    { key: "dollyPathsStayVisible", osc: "DollyPathsStayVisible", label: "Show dolly paths" },
    { key: "streaming", osc: "Streaming", label: "Spout stream" }
  ];

  let activeMenu = null;
  let heightTimer = 0;
  let sliderTimers = new Map();
  let padTimer = 0;
  let padKeepalive = 0;
  let padX = 0;
  let padY = 0;
  let padPtr = null;
  let holdReleasers = [];
  let voiceBusy = false;
  let built = false;

  function syncRange(input) {
    input.style.setProperty("--attr-min", input.min || "0");
    input.style.setProperty("--attr-max", input.max || "100");
    input.style.setProperty("--control-value", input.value);
  }

  function send(action) {
    return avatarsUi.sendAction({ ...action, revision: avatarsUi.revision() });
  }

  function hasAny(osc) {
    return Boolean(osc && (osc.height || osc.chatbox || osc.movement || osc.voice || osc.camera));
  }

  function formatMeters(v) {
    const n = Number(v);
    return Number.isFinite(n) ? `${n.toFixed(2)} m` : "-";
  }

  function applyHeight(meters, immediate) {
    const clamped = Math.max(0.1, Math.min(100, Number(meters)));
    if (!Number.isFinite(clamped)) return;
    const range = byId("oscHeightRange");
    const num = byId("oscHeightNum");
    range.value = String(Math.max(Number(range.min), Math.min(Number(range.max), clamped)));
    range.setAttribute("aria-valuetext", `${clamped.toFixed(2)} meters`);
    syncRange(range);
    if (document.activeElement !== num) num.value = clamped.toFixed(2);
    text("oscHeightValue", formatMeters(clamped));
    clearTimeout(heightTimer);
    if (immediate) {
      send({ kind: "setHeight", meters: clamped });
    } else {
      heightTimer = setTimeout(() => send({ kind: "setHeight", meters: clamped }), 60);
    }
  }

  function updateHeight(height) {
    if (!height) return;
    const range = byId("oscHeightRange");
    const num = byId("oscHeightNum");
    const min = Math.max(0.1, Number(height.min) || 0.2);
    const max = Math.max(min + 0.1, Math.min(100, Number(height.max) || 5.0));
    const current = Number(height.current) || 1.6;
    const allowed = height.allowed !== false;
    range.min = String(min);
    range.max = String(max);
    if (document.activeElement !== range) {
      range.value = String(Math.max(min, Math.min(max, current)));
      range.setAttribute("aria-valuetext", `${current.toFixed(2)} meters`);
      syncRange(range);
    }
    if (document.activeElement !== num) num.value = current.toFixed(2);
    text("oscHeightValue", formatMeters(current));
    range.disabled = !allowed;
    num.disabled = !allowed;
    byId("oscHeightReset").disabled = !allowed;
    visible("oscHeightBlocked", !allowed);
    for (const btn of byId("oscHeightPresets").querySelectorAll("button")) {
      btn.disabled = !allowed;
    }
  }

  function updateCamera(camera) {
    if (!camera) return;
    const mode = byId("oscCamMode");
    if (document.activeElement !== mode) mode.value = String(camera.mode ?? 0);
    const toggles = camera.toggles || {};
    for (const def of [...CORE_TOGGLES, ...EXTRA_TOGGLES]) {
      const box = byId("oscCamTgl_" + def.key);
      if (box && Object.hasOwn(toggles, def.osc)) box.checked = Boolean(toggles[def.osc]);
    }
    const sliders = camera.sliders || {};
    for (const def of [...CORE_SLIDERS, ...EXTRA_SLIDERS]) {
      const range = byId("oscCamSld_" + def.key);
      if (!range || !Object.hasOwn(sliders, def.osc)) continue;
      const val = Number(sliders[def.osc]);
      if (!Number.isFinite(val)) continue;
      if (document.activeElement !== range) {
        range.value = String(val);
        syncRange(range);
      }
      text("oscCamVal_" + def.key, formatSliderVal(def, val));
    }
  }

  function formatSliderVal(def, val) {
    const fixed = def.step < 1 ? Number(val).toFixed(1) : String(Math.round(Number(val)));
    return def.unit ? `${fixed}${def.unit}` : fixed;
  }

  function buildCameraControls() {
    const mountSliders = (containerId, list) => {
      const host = byId(containerId);
      for (const def of list) {
        const row = element("div", "osc-slider-row");
        const label = element("label", "", def.label);
        label.htmlFor = "oscCamSld_" + def.key;
        const input = document.createElement("input");
        input.id = "oscCamSld_" + def.key;
        input.type = "range";
        input.className = "osc-range";
        input.min = String(def.min);
        input.max = String(def.max);
        input.step = String(def.step);
        input.value = String(def.def);
        syncRange(input);
        const valEl = element("span", "osc-slider-val", formatSliderVal(def, def.def));
        valEl.id = "oscCamVal_" + def.key;
        input.addEventListener("input", () => {
          const val = Number(input.value);
          syncRange(input);
          valEl.textContent = formatSliderVal(def, val);
          clearTimeout(sliderTimers.get(def.key));
          sliderTimers.set(def.key, setTimeout(() => {
            send({ kind: "setCameraSlider", slider: def.key, value: val });
          }, 60));
        });
        input.addEventListener("change", () => {
          clearTimeout(sliderTimers.get(def.key));
          send({ kind: "setCameraSlider", slider: def.key, value: Number(input.value) });
        });
        row.append(label, input, valEl);
        host.append(row);
      }
    };
    const mountToggles = (containerId, list) => {
      const host = byId(containerId);
      for (const def of list) {
        const row = element("label", "switch-row");
        const span = element("span", "clip", def.label);
        const input = document.createElement("input");
        input.id = "oscCamTgl_" + def.key;
        input.type = "checkbox";
        input.setAttribute("role", "switch");
        input.addEventListener("change", () => {
          send({ kind: "setCameraToggle", toggle: def.key, enabled: input.checked });
        });
        row.append(span, input);
        host.append(row);
      }
    };
    mountSliders("oscCamSlidersCore", CORE_SLIDERS);
    mountSliders("oscCamSlidersExtra", EXTRA_SLIDERS);
    mountToggles("oscCamTogglesCore", CORE_TOGGLES);
    mountToggles("oscCamTogglesExtra", EXTRA_TOGGLES);
  }

  function placePad(x, y) {
    const knob = byId("oscMoveKnob");
    knob.style.setProperty("--pad-x", `${(x * 56).toFixed(1)}px`);
    knob.style.setProperty("--pad-y", `${(-y * 56).toFixed(1)}px`);
  }

  function flushPad(x, y, force) {
    padX = x;
    padY = y;
    placePad(x, y);
    clearTimeout(padTimer);
    const emit = () => {
      send({ kind: "setInputAxis", axis: "horizontal", value: padX });
      send({ kind: "setInputAxis", axis: "vertical", value: padY });
    };
    if (force) {
      emit();
    } else {
      padTimer = setTimeout(emit, 55);
    }
  }

  function stopPad(sendRelease = true) {
    clearInterval(padKeepalive);
    padKeepalive = 0;
    clearTimeout(padTimer);
    if (padPtr !== null || padX !== 0 || padY !== 0) {
      padPtr = null;
      if (sendRelease && activeMenu) {
        flushPad(0, 0, true);
      } else {
        padX = 0;
        padY = 0;
        placePad(0, 0);
      }
    }
  }

  function bindMovePad() {
    const pad = byId("oscMovePad");
    const calc = e => {
      const r = pad.getBoundingClientRect();
      const radius = Math.max(1, r.width / 2 - 12);
      let x = (e.clientX - (r.left + r.width / 2)) / radius;
      let y = -((e.clientY - (r.top + r.height / 2)) / radius);
      const len = Math.hypot(x, y);
      if (len > 1) { x /= len; y /= len; }
      return [x, y];
    };
    pad.addEventListener("pointerdown", e => {
      if (e.button !== 0 || padPtr !== null) return;
      padPtr = e.pointerId;
      if (pad.hasPointerCapture && !pad.hasPointerCapture(e.pointerId)) {
        try { pad.setPointerCapture(e.pointerId); } catch (err) { if (!(err instanceof DOMException)) throw err; }
      }
      const [x, y] = calc(e);
      flushPad(x, y, true);
      clearInterval(padKeepalive);
      padKeepalive = setInterval(() => {
        if (padPtr !== null && (Math.abs(padX) > 0.01 || Math.abs(padY) > 0.01)) {
          send({ kind: "setInputAxis", axis: "horizontal", value: padX });
          send({ kind: "setInputAxis", axis: "vertical", value: padY });
        }
      }, 900);
    });
    pad.addEventListener("pointermove", e => {
      if (padPtr !== e.pointerId) return;
      const [x, y] = calc(e);
      flushPad(x, y, false);
    });
    pad.addEventListener("pointerup", e => { if (padPtr === e.pointerId) stopPad(true); });
    pad.addEventListener("pointercancel", e => { if (padPtr === e.pointerId) stopPad(true); });
    pad.addEventListener("lostpointercapture", () => stopPad(true));
    pad.addEventListener("blur", () => stopPad(true));
  }

  function releaseMovement(sendRelease = true) {
    stopPad(sendRelease);
    for (const rel of holdReleasers) rel(sendRelease);
  }

  function bindHoldButtons() {
    holdReleasers = [];
    for (const btn of document.querySelectorAll("[data-osc-btn]")) {
      const button = btn.dataset.oscBtn;
      let held = false;
      let ptr = null;
      let keepalive = 0;
      const press = e => {
        if (held || (e && e.button !== undefined && e.button !== 0)) return;
        held = true;
        if (e?.pointerId !== undefined) {
          ptr = e.pointerId;
          try { btn.setPointerCapture(e.pointerId); } catch (err) { if (!(err instanceof DOMException)) throw err; }
        }
        btn.setAttribute("aria-pressed", "true");
        send({ kind: "setInputButton", button, pressed: true });
        clearInterval(keepalive);
        keepalive = setInterval(() => {
          if (held && activeMenu) send({ kind: "setInputButton", button, pressed: true });
        }, 900);
      };
      const release = (e, sendRelease = true) => {
        if (!held) return;
        if (e && ptr !== null && e.pointerId !== undefined && e.pointerId !== ptr) return;
        held = false;
        ptr = null;
        clearInterval(keepalive);
        keepalive = 0;
        btn.setAttribute("aria-pressed", "false");
        if (sendRelease && activeMenu) send({ kind: "setInputButton", button, pressed: false });
      };
      holdReleasers.push(sendRelease => release(null, sendRelease));
      btn.addEventListener("pointerdown", press);
      btn.addEventListener("pointerup", e => release(e, true));
      btn.addEventListener("pointercancel", e => release(e, true));
      btn.addEventListener("lostpointercapture", () => release(null, true));
      btn.addEventListener("blur", () => release(null, true));
      btn.addEventListener("keydown", e => {
        if ((e.key === " " || e.key === "Enter") && !e.repeat) { e.preventDefault(); press(); }
      });
      btn.addEventListener("keyup", e => {
        if (e.key === " " || e.key === "Enter") { e.preventDefault(); release(null, true); }
      });
    }
    window.addEventListener("blur", () => releaseMovement(true));
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) releaseMovement(true);
    });
  }

  function init() {
    if (built) return;
    built = true;
    buildCameraControls();
    bindMovePad();
    bindHoldButtons();

    const range = byId("oscHeightRange");
    syncRange(range);
    range.addEventListener("input", () => applyHeight(range.value, false));
    range.addEventListener("change", () => applyHeight(range.value, true));
    const num = byId("oscHeightNum");
    num.addEventListener("change", () => applyHeight(num.value, true));
    click("oscHeightReset", () => {
      const target = activeMenu?.height?.defaultHeight || 1.6;
      applyHeight(target, true);
    });
    for (const btn of byId("oscHeightPresets").querySelectorAll("button[data-height]")) {
      btn.addEventListener("click", () => applyHeight(btn.dataset.height, true));
    }

    const chatInput = byId("oscChatInput");
    const updateCount = () => text("oscChatCount", `${chatInput.value.length} / 144`);
    chatInput.addEventListener("input", updateCount);
    chatInput.addEventListener("keydown", e => {
      if (e.key === "Enter" && !e.shiftKey) {
        e.preventDefault();
        byId("oscChatForm").requestSubmit();
      }
    });
    byId("oscChatForm").addEventListener("submit", e => {
      e.preventDefault();
      send({
        kind: "sendChatbox",
        text: chatInput.value,
        immediate: true,
        sound: byId("oscChatSound").checked
      });
      byId("oscChatTyping").checked = false;
    });
    click("oscChatClear", () => {
      chatInput.value = "";
      updateCount();
      byId("oscChatTyping").checked = false;
      send({ kind: "sendChatbox", text: "", immediate: true, sound: false });
    });
    byId("oscChatTyping").addEventListener("change", e => {
      send({ kind: "setChatboxTyping", typing: e.target.checked });
    });

    click("oscVoiceBtn", async () => {
      if (voiceBusy) return;
      voiceBusy = true;
      byId("oscVoiceBtn").disabled = true;
      try {
        await send({ kind: "setInputButton", button: "voice", pressed: true });
        await new Promise(resolve => setTimeout(resolve, 90));
        await send({ kind: "setInputButton", button: "voice", pressed: false });
      } finally {
        voiceBusy = false;
        byId("oscVoiceBtn").disabled = false;
      }
    });

    byId("oscCamMode").addEventListener("change", e => {
      send({ kind: "setCameraMode", mode: Number(e.target.value) });
    });
    click("oscCamCapture", () => send({ kind: "triggerCamera", action: "capture" }));
    click("oscCamCaptureDelayed", () => send({ kind: "triggerCamera", action: "captureDelayed" }));
    click("oscCamClose", () => send({ kind: "triggerCamera", action: "close" }));
    click("oscDollyPlay", () => send({ kind: "setDollyPlay", play: true }));
    click("oscDollyStop", () => send({ kind: "setDollyPlay", play: false }));
  }

  function render(menu) {
    activeMenu = menu || null;
    const osc = menu?.osc || {};
    visible("oscHeightGroup", Boolean(osc.height));
    visible("oscChatboxGroup", Boolean(osc.chatbox));
    visible("oscMoveGroup", Boolean(osc.movement));
    if (!osc.movement) releaseMovement(false);
    visible("oscVoiceGroup", Boolean(osc.voice));
    visible("oscCameraGroup", Boolean(osc.camera));
    if (osc.height) updateHeight(menu.height || { current: 1.6, min: 0.2, max: 5.0, defaultHeight: 1.6, allowed: true });
    if (osc.camera && menu.camera) updateCamera(menu.camera);
  }

  function reset() {
    activeMenu = null;
    releaseMovement(false);
    clearTimeout(heightTimer);
    for (const timer of sliderTimers.values()) clearTimeout(timer);
    sliderTimers.clear();
    const chat = byId("oscChatInput");
    if (chat) {
      chat.value = "";
      text("oscChatCount", "0 / 144");
    }
    const typing = byId("oscChatTyping");
    if (typing) typing.checked = false;
  }

  return { init, render, reset, releaseMovement, updateHeight, updateCamera, hasAny };
})();

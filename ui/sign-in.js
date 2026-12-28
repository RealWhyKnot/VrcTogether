"use strict";

const verificationLabels = {
  emailOtp: "Code from your email",
  totp: "Code from your authenticator app",
  otp: "Recovery code"
};

let loginReturn;
let wantsQr = false;
let verificationMethod = null;
let loginAttempt = null;
let loginFailure = "";

async function submitLogin(action) {
  const dialog = byId("login");
  if (loginAttempt || !dialog.open) return;
  const attempt = Symbol();
  loginAttempt = attempt;
  loginFailure = "";
  renderLogin(state);
  await send(action, message => {
    if (dialog.open && loginAttempt === attempt) loginFailure = message;
  });
  if (loginAttempt === attempt) {
    loginAttempt = null;
    if (dialog.open) renderLogin(state);
  }
}

function revealPassword(show) {
  byId("loginPass").type = show ? "text" : "password";
  const label = show ? "Hide" : "Show";
  const button = byId("reveal");
  labelButton(button, label + " password");
  button.querySelector("use").setAttribute("href", show ? "#glyph-eye-off" : "#glyph-eye");
}

function clearSecrets() {
  revealPassword(false);
  byId("loginPass").value = "";
  byId("twoFactorCode").value = "";
  text("code", "");
  const canvas = byId("qr");
  canvas.getContext("2d").clearRect(0, 0, canvas.width, canvas.height);
}

function openLogin(onReturn) {
  if (state.account || byId("login").open) return;
  if (wantsQr || verificationMethod || loginAttempt) cancelLogin();
  loginFailure = "";
  loginReturn = onReturn;
  wantsQr = false;
  verificationMethod = null;
  clearSecrets();
  byId("loginUser").value = "";
  for (const id of ["loginUser", "loginPass", "twoFactorCode"]) {
    byId(id).removeAttribute("aria-invalid");
  }
  text("loginError", "");
  text("twoFactorError", "");
  renderLogin(state);
  showDialog("login");
  if (state.twoFactor?.length) byId("twoFactorCode").focus();
  else if (!state.approval) byId("loginUser").focus();
}

function displayCode(data) {
  const { userCode, pixels } = data;
  if (byId("code").textContent === userCode) return;
  const canvas = byId("qr");
  const width = Math.sqrt(pixels.length);
  const scale = Math.floor(canvas.width / (width + 8));
  if (!Number.isInteger(width) || width <= 0 || scale < 1) return;
  const ctx = canvas.getContext("2d");
  const inset = Math.floor((canvas.width - width * scale) / 2);
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "#000000";
  pixels.forEach((bit, i) => {
    if (bit) {
      ctx.fillRect(inset + (i % width) * scale, inset + Math.floor(i / width) * scale, scale, scale);
    }
  });
  text("code", userCode);
}

function showVerification(methods, working) {
  const previous = verificationMethod;
  if (!methods.includes(previous)) verificationMethod = methods[0];
  const recovery = verificationMethod === "otp";
  text("twoFactorLabel", verificationLabels[verificationMethod]);
  const input = byId("twoFactorCode");
  input.placeholder = recovery ? "XXXX-XXXX" : "000000";
  input.inputMode = recovery ? "text" : "numeric";
  input.readOnly = working;
  visible("methods", methods.length > 1);
  for (const radio of byId("methods").querySelectorAll("input")) {
    radio.parentElement.hidden = !methods.includes(radio.value);
    radio.checked = verificationMethod === radio.value;
    radio.disabled = working;
  }
  control("verifySubmit", working ? "Verifying…" : "Verify", working);
  byId("twoFactorBack").disabled = working;
  if (previous !== verificationMethod) {
    input.value = "";
    input.removeAttribute("aria-invalid");
    input.focus();
  }
}

function renderLogin(next) {
  const dialog = byId("login");
  if (next.account) {
    if (dialog.open) {
      const done = loginReturn;
      loginReturn = undefined;
      closeDialog("login");
      clearSecrets();
      done?.();
    }
    return;
  }
  const twoFactor = next.twoFactor?.length ? next.twoFactor : null;
  const approval = next.approval || null;
  const qrMode = !twoFactor && (wantsQr || Boolean(approval));
  visible("loginForm", !twoFactor && !qrMode);
  visible("twoFactorForm", Boolean(twoFactor));
  visible("approval", qrMode);

  const working = Boolean(next.authBusy || loginAttempt);
  const error = loginFailure || (working ? "" : next.accountError || "");
  if (twoFactor) {
    revealPassword(false);
    byId("loginPass").value = "";
    showVerification(twoFactor, working);
    text("twoFactorError", error);
  } else if (qrMode) {
    const failed = !working && !approval && Boolean(error);
    text("qrStatus", error || (approval ? "Scan with a signed-in device." : "Connecting to VRChat…"));
    visible("qrBox", Boolean(approval));
    visible("openBrowser", Boolean(approval));
    visible("retryQr", failed);
    if (approval) displayCode(approval);
    if (dialog.open && (!dialog.contains(document.activeElement) || document.activeElement.closest("[hidden]"))) {
      byId("usePassword").focus();
    }
  } else {
    byId("loginUser").readOnly = working;
    byId("loginPass").readOnly = working;
    byId("useQr").disabled = working;
    control("loginSubmit", working ? "Signing in…" : "Sign in", working);
    text("loginError", error);
  }
}

function cancelLogin() {
  const pending = loginAttempt;
  loginAttempt = null;
  loginFailure = "";
  wantsQr = false;
  verificationMethod = null;
  clearSecrets();
  if (pending || state.authBusy || state.twoFactor?.length || state.approval || state.accountError) {
    send({ kind: "cancelSignIn" }).catch(() => {});
  }
}

function initSignIn() {
  for (const id of ["loginUser", "loginPass", "twoFactorCode"]) {
    byId(id).addEventListener("input", e => {
      loginFailure = "";
      e.target.removeAttribute("aria-invalid");
      text(id === "twoFactorCode" ? "twoFactorError" : "loginError", "");
    });
  }
  click("reveal", () => revealPassword(byId("loginPass").type === "password"));
  const requestCode = () => {
    wantsQr = true;
    clearSecrets();
    submitLogin({ kind: "signInQr" });
  };
  click("useQr", requestCode);
  click("retryQr", requestCode);
  const usePassword = async () => {
    const dialog = byId("login");
    const session = dialog.session;
    wantsQr = false;
    verificationMethod = null;
    loginAttempt = null;
    loginFailure = "";
    clearSecrets();
    await send({ kind: "cancelSignIn" });
    if (dialog.open && dialog.session === session) {
      renderLogin(state);
      byId("loginUser").focus();
    }
  };
  click("usePassword", usePassword);
  click("twoFactorBack", usePassword);
  click("openBrowser", () => send({ kind: "openSignIn" }, message => text("qrStatus", message)));
  byId("methods").addEventListener("change", e => {
    if (e.target.name === "method" && e.target.checked) {
      verificationMethod = e.target.value;
      loginFailure = "";
      const input = byId("twoFactorCode");
      input.value = "";
      input.removeAttribute("aria-invalid");
      text("twoFactorError", "");
      showVerification(state.twoFactor || [], Boolean(state.authBusy));
      input.focus();
    }
  });
  byId("loginForm").addEventListener("submit", async e => {
    e.preventDefault();
    const username = byId("loginUser").value.trim();
    const password = byId("loginPass").value;
    if (!username || !password) {
      byId("loginUser").setAttribute("aria-invalid", String(!username));
      byId("loginPass").setAttribute("aria-invalid", String(!password));
      text("loginError", "Enter your username and password.");
      byId(!username ? "loginUser" : "loginPass").focus();
      return;
    }
    byId("loginUser").removeAttribute("aria-invalid");
    byId("loginPass").removeAttribute("aria-invalid");
    text("loginError", "");
    byId("loginPass").value = "";
    revealPassword(false);
    await submitLogin({ kind: "signIn", username, password });
  });
  byId("twoFactorForm").addEventListener("submit", async e => {
    e.preventDefault();
    const code = byId("twoFactorCode").value.trim();
    if (!code) {
      byId("twoFactorCode").setAttribute("aria-invalid", "true");
      text("twoFactorError", "Enter the verification code.");
      byId("twoFactorCode").focus();
      return;
    }
    byId("twoFactorCode").removeAttribute("aria-invalid");
    text("twoFactorError", "");
    await submitLogin({ kind: "verifyTwoFactor", method: verificationMethod, code });
  });
  byId("login").addEventListener("close", () => {
    if (byId("login").open) return;
    byId("login").returnValue = "";
    if (!state.account) cancelLogin();
    loginReturn = undefined;
  });
}

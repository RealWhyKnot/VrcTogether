"use strict";

const verificationLabels = {
  emailOtp: "Code from your email",
  totp: "Code from your authenticator app",
  otp: "Recovery code"
};

let loginReturn;
let wantsQr = false;
let verificationMethod;

function revealPassword(show) {
  byId("loginPass").type = show ? "text" : "password";
  const label = show ? "Hide" : "Show";
  text("reveal", label);
  byId("reveal").setAttribute("aria-label", label + " password");
}

function clearSecrets() {
  revealPassword(false);
  byId("loginPass").value = "";
  byId("twoFactorCode").value = "";
  text("code", "");
  const canvas = byId("qr");
  canvas.getContext("2d").clearRect(0, 0, canvas.width, canvas.height);
}

function login(onReturn) {
  if (state.account || byId("login").open) return;
  if (wantsQr || verificationMethod || busy.has("loginSubmit")) cancelLogin();
  loginReturn = onReturn;
  wantsQr = false;
  verificationMethod = null;
  clearSecrets();
  byId("loginUser").value = "";
  for (const id of ["loginUser", "loginPass", "twoFactorCode"]) byId(id).removeAttribute("aria-invalid");
  text("loginError", "");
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
  ctx.fillStyle = "white";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "black";
  pixels.forEach((bit, i) => {
    if (bit) ctx.fillRect(inset + (i % width) * scale, inset + Math.floor(i / width) * scale, scale, scale);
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

function renderLogin(next, previous) {
  const dialog = byId("login");
  if (next.account) {
    clearSecrets();
    dialog.close();
    return;
  }
  const verify = !!next.twoFactor?.length;
  const qr = !verify && (wantsQr || !!next.approval);
  const working = next.authBusy || busy.has("loginBack") || busy.has("cancelLogin");
  const changed = !previous || previous.accountError !== next.accountError;
  const wasPassword = !byId("loginForm").hidden;
  visible("loginMark", !verify);
  visible("twoFactorBack", verify);
  visible("loginForm", !verify && !qr);
  visible("twoFactorForm", verify);
  visible("approval", qr);
  if (changed) text("loginNotice", next.accountError);
  text("loginTitle", verify ? "Verify your sign-in" : qr ? "Sign in with a QR code" : "Sign in to VRChat");
  const messages = byId("loginMessages");
  if (qr && messages.parentElement !== byId("qrFrame")) byId("retryQr").before(messages);
  if (!qr && messages.parentElement !== dialog) dialog.append(messages);
  if (verify) {
    showVerification(next.twoFactor, working);
    if (changed && next.accountError) byId("twoFactorCode").focus();
  } else if (qr) {
    const data = next.approval;
    const retry = !data && !working && !busy.has("useQr") && !busy.has("retryQr") && !!(next.accountError || byId("loginError").textContent);
    visible("qrStatus", !data && !retry);
    visible("qrBox", !!data);
    visible("openBrowser", !!data);
    visible("retryQr", retry);
    byId("usePassword").disabled = busy.has("loginBack");
    if (data) displayCode(data);
    if (retry && changed) byId("retryQr").focus();
  } else {
    control("loginSubmit", working ? "Signing in…" : "Sign in", working);
    for (const id of ["loginUser", "loginPass"]) byId(id).readOnly = working;
    byId("useQr").disabled = working;
    byId("reveal").disabled = working;
    if (!wasPassword && dialog.open) byId("loginUser").focus();
    else if (changed && next.accountError && dialog.open) byId("loginPass").focus();
  }
}

function startQr(event) {
  clearSecrets();
  wantsQr = true;
  text("loginError", "");
  const request = act({ kind: "signInQr" }, event.currentTarget.id, "loginError");
  renderLogin(state);
  byId("qrCancel").focus();
  return request;
}

async function resetToPassword() {
  if (busy.has("loginBack")) return;
  text("loginError", "");
  if (await act({ kind: "cancelSignIn" }, "loginBack", "loginError") && byId("login").open) {
    wantsQr = false;
    verificationMethod = null;
    clearSecrets();
    renderLogin(state);
    byId("loginUser").focus();
  }
}

function cancelLogin() {
  if (!state.account && (wantsQr || state.authBusy || state.approval || state.twoFactor || state.accountError || busy.has("loginSubmit"))) {
    act({ kind: "cancelSignIn" }, "cancelLogin");
  }
}

function setupLogin() {
  click("reveal", () => revealPassword(byId("loginPass").type === "password"));
  window.addEventListener("blur", () => {
    if (byId("loginPass").type === "text") revealPassword(false);
  });
  byId("loginForm").addEventListener("submit", async event => {
    event.preventDefault();
    if (state.authBusy || busy.has("loginSubmit")) return;
    const user = byId("loginUser");
    const pass = byId("loginPass");
    const username = user.value.trim();
    const password = pass.value;
    if (!username) return invalid(user, "loginError", "Enter your username or email.");
    if (!password) return invalid(pass, "loginError", "Enter your password.");
    clearSecrets();
    const ok = await act({ kind: "signIn", username, password }, "loginSubmit", "loginError");
    if (ok === false) pass.focus();
  });
  byId("twoFactorForm").addEventListener("submit", async event => {
    event.preventDefault();
    if (state.authBusy || busy.has("verifySubmit")) return;
    const input = byId("twoFactorCode");
    const code = input.value.trim();
    if (!code) return invalid(input, "loginError", "Enter the verification code.");
    input.value = "";
    const ok = await act({ kind: "verifyTwoFactor", method: verificationMethod, code }, "verifySubmit", "loginError");
    if (ok === false) input.focus();
  });
  byId("methods").addEventListener("change", event => {
    verificationMethod = event.target.value;
    const input = byId("twoFactorCode");
    input.value = "";
    input.removeAttribute("aria-invalid");
    text("loginError", "");
    text("loginNotice", "");
    renderLogin(state, state);
    if (!event.target.matches(":focus-visible")) input.focus();
  });
  click("useQr", startQr);
  click("retryQr", startQr);
  click("usePassword", resetToPassword);
  click("twoFactorBack", resetToPassword);
  click("openBrowser", () => act({ kind: "openSignIn" }, "openBrowser", "loginError"));
  byId("login").addEventListener("close", () => {
    if (byId("login").open) return;
    cancelLogin();
    const resume = loginReturn;
    loginReturn = null;
    wantsQr = false;
    verificationMethod = null;
    clearSecrets();
    byId("loginUser").value = "";
    resume?.();
  });
}

import { ApiError, postEmpty, postJson, requestJson } from "./api/request";
export { ApiError as AuthRequestError } from "./api/request";
export interface Authentication {
  enabled: boolean; authenticated: boolean; guest?: boolean; setupRequired?: boolean;
  username?: string; csrfToken?: string; canChangePassword?: boolean;
}
export function isAuthentication(value: unknown): value is Authentication {
  if (!value || typeof value !== "object") return false;
  const auth = value as Authentication;
  if (typeof auth.enabled !== "boolean" || typeof auth.authenticated !== "boolean") return false;
  return !auth.enabled || !auth.authenticated || (typeof auth.username === "string"
    && typeof auth.csrfToken === "string" && /^[a-f0-9]{64}$/.test(auth.csrfToken));
}
function readAuthentication(): Authentication | null {
  const element = document.getElementById("pixhelf-auth");
  try {
    const value: unknown = JSON.parse(element?.textContent ?? "null");
    return isAuthentication(value) ? value : null;
  } catch { return null; }
  finally { element?.remove(); }
}
const injected = readAuthentication();
export const authentication: Authentication = injected ?? { enabled: true, authenticated: false };
export async function initializeAuthentication() {
  if (!injected) Object.assign(authentication, await requestJson("/api/auth/session", isAuthentication));
}
let redirecting = false;
let channel: BroadcastChannel | undefined;
let checking = false;

export function requireLogin(expired = true): void {
  redirectToLogin(expired && !authentication.guest ? "expired" : "logout");
}

function redirectToLogin(reason: "expired" | "logout" | "account-changed"): void {
  if (!authentication.enabled || window.location.pathname === "/login" || redirecting) return;
  redirecting = true;
  document.documentElement.dataset.authRedirect = "true";
  window.location.replace(reason === "expired" ? "/login?expired=1"
    : reason === "account-changed" ? "/login?accountChanged=1" : "/login");
}


export async function authenticate(mode: "login" | "setup", username: string, password: string) {
  try {
    const result = await postJson(`/api/auth/${mode}`, { username, password }, isAuthentication);
    if (!result.enabled || !result.authenticated) throw new ApiError("服务器返回了无效登录结果", 502);
    location.replace("/");
  } catch (error) {
    if (mode === "setup" && error instanceof ApiError && error.status === 409) location.replace("/login");
    else throw error;
  }
}
export async function logout() {
  try { await postEmpty("/api/auth/logout"); }
  catch (error) { if (!(error instanceof ApiError) || error.status !== 401) throw error; }
  channel?.postMessage("logout"); requireLogin(false);
}
export async function updateAccount(username: string, currentPassword: string, newPassword: string) {
  await postEmpty("/api/auth/password", { username, currentPassword, newPassword });
  channel?.postMessage("account-changed"); redirectToLogin("account-changed");
}
export async function getGuestMode(signal: AbortSignal): Promise<boolean> {
  return (await requestJson("/api/auth/guest", (value): value is { enabled: boolean } => Boolean(value
    && typeof value === "object" && "enabled" in value && typeof value.enabled === "boolean"), signal)).enabled;
}
export async function setGuestMode(enabled: boolean) { await postEmpty("/api/auth/guest", { enabled }); }
export async function checkAuthentication(): Promise<void> {
  if (!authentication.enabled || (!authentication.authenticated && !authentication.guest)
    || checking || redirecting || document.visibilityState !== "visible") return;
  checking = true;
  try {
    const response = await fetch("/api/auth/session", { cache: "no-store", signal: AbortSignal.timeout(10_000) });
    if (response.ok) {
      const session: unknown = await response.json();
      if (!isAuthentication(session)) return;
      if (authentication.guest) {
        if (session.authenticated) window.location.reload();
        else if (session.guest !== true) requireLogin(false);
      } else if (!session.authenticated) requireLogin();
      else if (typeof session.csrfToken === "string") authentication.csrfToken = session.csrfToken;
    } else if (response.status === 401) requireLogin();
  } catch { /* Preserve the page on a temporary network failure. */ }
  finally { checking = false; }
}

export function watchAuthentication(): void {
  if (!authentication.enabled || (!authentication.authenticated && !authentication.guest)) return;
  if ("BroadcastChannel" in window) {
    channel = new BroadcastChannel("pixhelf-auth");
    channel.onmessage = (event) => {
      if (authentication.guest) { void checkAuthentication(); return; }
      if (event.data === "logout") requireLogin(false);
      if (event.data === "account-changed" || event.data === "password-changed") redirectToLogin("account-changed");
    };
  }
  document.addEventListener("visibilitychange", () => { void checkAuthentication(); });
  window.addEventListener("focus", () => { void checkAuthentication(); });
  // Native <img> errors do not expose HTTP status. Confirm expiry before treating an image failure as logout.
  document.addEventListener("error", (event) => {
    if (!(event.target instanceof HTMLImageElement)) return;
    const source = new URL(event.target.currentSrc || event.target.src, window.location.href);
    if (source.origin === window.location.origin && source.pathname.startsWith("/api/images/")) void checkAuthentication();
  }, true);
  window.addEventListener("pageshow", (event) => {
    if (!event.persisted) return;
    document.documentElement.dataset.authRedirect = "true";
    window.location.reload();
  });
}

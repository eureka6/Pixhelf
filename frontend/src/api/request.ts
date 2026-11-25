import { authentication, requireLogin } from "../auth";

export const REQUEST_TIMEOUT_MS = 15_000;
export type JsonValidator<T> = (value: unknown) => value is T;
export class ApiError extends Error {
  constructor(message: string, readonly status = 0, readonly retryAfter = 0, readonly code?: string) { super(message); }
}
export function writeHeaders(contentType = "application/json"): Record<string, string> {
  return { "Content-Type": contentType, "X-Pixhelf-Origin": location.origin,
    ...(authentication.csrfToken ? { "X-CSRF-Token": authentication.csrfToken } : {}) };
}
async function request<T>(url: string, validate: JsonValidator<T> | null, signal?: AbortSignal,
  timeoutMs = REQUEST_TIMEOUT_MS, init?: RequestInit): Promise<T> {
  const controller = new AbortController();
  let timedOut = false;
  const abort = () => controller.abort(signal?.reason);
  if (signal?.aborted) abort(); else signal?.addEventListener("abort", abort, { once: true });
  const timer = window.setTimeout(() => { timedOut = true; controller.abort(); }, timeoutMs);
  try {
    controller.signal.throwIfAborted();
    const headers = new Headers(init?.headers);
    headers.set("Accept", "application/json");
    if (init?.method && init.method !== "GET") {
      for (const [key, value] of Object.entries(writeHeaders())) if (!headers.has(key)) headers.set(key, value);
    }
    const response = await fetch(url, { credentials: "same-origin", cache: "no-store", redirect: "error", ...init,
      headers, signal: controller.signal });
    if (!response.ok) {
      if (response.status === 401 && !/^\/api\/auth\/(login|setup|logout|session)$/.test(url)) requireLogin();
      const payload = await response.json().catch(() => { controller.signal.throwIfAborted(); return null; });
      const retry = Number(response.headers.get("Retry-After"));
      throw new ApiError(typeof payload?.error === "string" ? payload.error : `请求失败 (${response.status})`,
        response.status, Number.isFinite(retry) ? Math.min(300, Math.max(0, retry)) : 0,
        typeof payload?.code === "string" ? payload.code : undefined);
    }
    if (!validate) {
      if (response.status !== 204) throw new ApiError("未能确认操作结果，请重试", 502);
      return undefined as T;
    }
    if (!response.headers.get("content-type")?.includes("application/json")) throw new ApiError("服务器返回了无效数据", 502);
    const payload: unknown = await response.json();
    controller.signal.throwIfAborted();
    if (!validate(payload)) throw new ApiError("服务器返回了无效数据", 502);
    return payload;
  } catch (error) {
    if (timedOut) throw new ApiError("请求超时，请稍后重试");
    if (signal?.aborted) throw signal.reason;
    if (error instanceof ApiError) throw error;
    throw new ApiError("暂时无法连接，请检查网络后重试");
  } finally { clearTimeout(timer); signal?.removeEventListener("abort", abort); }
}
export function requestJson<T>(url: string, validate: JsonValidator<T>, signal?: AbortSignal,
  timeoutMs = REQUEST_TIMEOUT_MS, init?: RequestInit) { return request(url, validate, signal, timeoutMs, init); }
export function postJson<T>(url: string, body: unknown, validate: JsonValidator<T>, signal?: AbortSignal, timeout = REQUEST_TIMEOUT_MS) {
  return requestJson(url, validate, signal, timeout, { method: "POST", body: JSON.stringify(body) });
}
export function postEmpty(url: string, body: unknown = {}, signal?: AbortSignal) {
  return request<void>(url, null, signal, REQUEST_TIMEOUT_MS, { method: "POST", body: JSON.stringify(body) });
}

/* KomarOS HTTP client. Bearer token, JSON errors, SSE streaming. No dependencies. */

const TOKEN_KEY = "komaros.token";
const USER_KEY = "komaros.user";
let unauthorizedHandler = null;

export class ApiError extends Error {
  constructor(message, { status = 0, code = "network_error", detail = "", payload = null } = {}) {
    super(message || "Nieznany błąd");
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.detail = detail;
    this.payload = payload;
  }
}

export function getToken() {
  try { return localStorage.getItem(TOKEN_KEY) || ""; } catch { return ""; }
}
export function setToken(token) {
  try { localStorage.setItem(TOKEN_KEY, token); } catch { /* storage disabled */ }
}
export function clearToken() {
  try {
    localStorage.removeItem(TOKEN_KEY);
    localStorage.removeItem(USER_KEY);
  } catch { /* ignore */ }
}
export function getStoredUser() {
  try { return JSON.parse(localStorage.getItem(USER_KEY) || "null"); } catch { return null; }
}
export function setStoredUser(user) {
  try { localStorage.setItem(USER_KEY, JSON.stringify(user || null)); } catch { /* ignore */ }
}
export function onUnauthorized(fn) { unauthorizedHandler = fn; }

export function apiUrl(path) {
  if (!path) return location.origin;
  if (/^https?:\/\//i.test(path)) return path;
  return new URL(path, location.origin).toString();
}

function abortWithTimeout(signal, timeout) {
  const controller = new AbortController();
  let timedOut = false;
  const timer = timeout > 0 ? setTimeout(() => { timedOut = true; controller.abort(); }, timeout) : null;
  const onAbort = () => controller.abort();
  if (signal) {
    if (signal.aborted) controller.abort();
    else signal.addEventListener("abort", onAbort, { once: true });
  }
  return {
    signal: controller.signal,
    cleanup() {
      if (timer) clearTimeout(timer);
      if (signal) signal.removeEventListener("abort", onAbort);
    },
    didTimeout: () => timedOut,
  };
}

async function readBody(res) {
  const text = await res.text().catch(() => "");
  if (!text) return null;
  const type = (res.headers.get("content-type") || "").toLowerCase();
  if (type.includes("json")) {
    try { return JSON.parse(text); } catch { return text; }
  }
  // Some endpoints return JSON without a content-type.
  if (/^\s*[\[{]/.test(text)) {
    try { return JSON.parse(text); } catch { return text; }
  }
  return text;
}

function parseApiError(payload, status) {
  if (payload && typeof payload === "object") {
    const e = payload.error;
    if (e && typeof e === "object") {
      return {
        message: String(e.message || payload.message || `HTTP ${status}`),
        code: String(e.code || e.kind || "api_error"),
        detail: String(e.detail || e.details || ""),
      };
    }
    if (typeof e === "string") return { message: e, code: "api_error", detail: "" };
    if (payload.message) {
      return { message: String(payload.message), code: String(payload.code || "api_error"), detail: "" };
    }
  }
  if (typeof payload === "string" && payload.trim()) {
    return { message: payload.trim().slice(0, 1200), code: "http_error", detail: "" };
  }
  return { message: `Żądanie nie powiodło się (HTTP ${status})`, code: "http_error", detail: "" };
}

export async function request(path, options = {}) {
  const {
    method = "GET", body, headers = {}, signal, timeout = 30000, auth = true, raw = false,
  } = options;
  const finalHeaders = { Accept: "application/json", ...headers };
  if (body !== undefined && !(body instanceof FormData) && typeof body !== "string") {
    finalHeaders["Content-Type"] = "application/json";
  }
  if (auth) {
    const token = getToken();
    if (token) finalHeaders.Authorization = `Bearer ${token}`;
  }
  const guard = abortWithTimeout(signal, timeout);
  let res;
  try {
    res = await fetch(apiUrl(path), {
      method,
      headers: finalHeaders,
      body: body === undefined ? undefined : (typeof body === "string" || body instanceof FormData ? body : JSON.stringify(body)),
      signal: guard.signal,
      credentials: "same-origin",
      cache: "no-store",
    });
  } catch (err) {
    guard.cleanup();
    if (err && err.name === "AbortError") {
      if (guard.didTimeout()) throw new ApiError(`Przekroczono limit czasu (${Math.round(timeout / 1000)} s)`, { code: "timeout" });
      throw new ApiError("Żądanie anulowane", { code: "aborted" });
    }
    document.dispatchEvent(new CustomEvent("komaros:transport", { detail: { ok: false, status: 0 } }));
    throw new ApiError(`Brak połączenia z API KomarOS (${location.host}). Sprawdź, czy serwer działa.`, { code: "network_error" });
  }
  guard.cleanup();

  const payload = raw ? await res.text().catch(() => "") : await readBody(res);
  if (!res.ok) {
    document.dispatchEvent(new CustomEvent("komaros:transport", { detail: { ok: false, status: res.status } }));
    const parsed = parseApiError(payload, res.status);
    if (res.status === 401 && unauthorizedHandler) unauthorizedHandler(parsed);
    throw new ApiError(parsed.message, {
      status: res.status,
      code: parsed.code,
      detail: parsed.detail,
      payload,
    });
  }
  document.dispatchEvent(new CustomEvent("komaros:transport", { detail: { ok: true, status: res.status } }));
  return payload;
}

export const api = {
  get: (path, opts = {}) => request(path, { ...opts, method: "GET" }),
  post: (path, body, opts = {}) => request(path, { ...opts, method: "POST", body }),
  put: (path, body, opts = {}) => request(path, { ...opts, method: "PUT", body }),
  patch: (path, body, opts = {}) => request(path, { ...opts, method: "PATCH", body }),
  delete: (path, opts = {}) => request(path, { ...opts, method: "DELETE" }),
  request,
};

/** Extract a useful message from any thrown value without inventing success. */
export function errorMessage(err) {
  if (err instanceof ApiError) {
    return err.detail ? `${err.message} (${err.detail})` : err.message;
  }
  if (err && err.message) return String(err.message);
  return String(err || "Nieznany błąd");
}

export function authStatus() {
  return request("/api/auth/status", { auth: false });
}

export function setupAccount(username, password) {
  return request("/api/auth/setup", {
    method: "POST", auth: false,
    body: { username, password },
  });
}

export function login(username, password) {
  return request("/api/auth/login", {
    method: "POST", auth: false,
    body: { username, password },
  });
}

export function whoami() {
  return request("/api/auth/me");
}

export function logoutRemote() {
  return request("/api/auth/logout", { method: "POST" }).catch(() => null);
}

export function wsUrl() {
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  const token = encodeURIComponent(getToken());
  return `${proto}//${location.host}/ws${token ? `?token=${token}` : ""}`;
}

/* ---------------------------------------------------------------- SSE chat */

function normalizeChunk(obj, ctx) {
  if (!obj || typeof obj !== "object") return;
  if (obj.error) {
    const msg = typeof obj.error === "string" ? obj.error : (obj.error.message || JSON.stringify(obj.error));
    throw new ApiError(msg, { code: obj.error.code || "stream_error", payload: obj });
  }
  const type = obj.type || obj.event || "";
  if (type === "error") {
    throw new ApiError(obj.message || obj.error?.message || "Błąd strumienia", { code: "stream_error", payload: obj });
  }
  if (type === "done" || type === "completed") return;
  if (type === "tool_call" || type === "tool-call") {
    ctx.toolCalls.push({
      id: obj.id || obj.call_id || "", name: obj.name || obj.tool || "tool",
      arguments: obj.arguments ?? obj.args ?? "", result: null,
    });
    if (ctx.onToolCall) ctx.onToolCall(ctx.toolCalls[ctx.toolCalls.length - 1]);
    return;
  }
  if (type === "tool_result" || type === "tool-result") {
    const entry = { id: obj.id || obj.call_id || "", name: obj.name || obj.tool || "tool", arguments: "", result: obj.result ?? obj.output ?? obj.content ?? "" };
    ctx.toolCalls.push(entry);
    if (ctx.onToolResult) ctx.onToolResult(entry);
    return;
  }
  if (type === "meta" || type === "usage" || type === "model") {
    if (ctx.onMeta) ctx.onMeta(obj);
  }

  // OpenAI-compatible shape.
  const choice = Array.isArray(obj.choices) ? obj.choices[0] : null;
  if (choice) {
    const delta = choice.delta || choice.message || {};
    const piece = delta.content;
    if (typeof piece === "string" && piece.length) {
      ctx.content += piece;
      if (ctx.onDelta) ctx.onDelta(piece, ctx.content);
    }
    if (Array.isArray(delta.tool_calls)) {
      for (const tc of delta.tool_calls) {
        const fn = tc.function || {};
        const name = fn.name || tc.name || "tool";
        const args = fn.arguments ?? tc.arguments ?? "";
        let entry = ctx.toolCalls.find((t) => t.id && t.id === tc.id);
        if (!entry) {
          entry = { id: tc.id || "", name, arguments: "" };
          ctx.toolCalls.push(entry);
          if (ctx.onToolCall) ctx.onToolCall(entry);
        }
        if (name && name !== "tool") entry.name = name;
        entry.arguments += typeof args === "string" ? args : JSON.stringify(args);
      }
    }
    if (choice.finish_reason) ctx.finishReason = choice.finish_reason;
    if (obj.usage && ctx.onMeta) ctx.onMeta({ type: "usage", usage: obj.usage });
    return;
  }

  // Simple KomarOS/custom shapes.
  const piece = obj.content ?? obj.text ?? obj.delta ?? obj.token;
  if (typeof piece === "string" && piece.length) {
    ctx.content += piece;
    if (ctx.onDelta) ctx.onDelta(piece, ctx.content);
  }
  if (obj.model && ctx.onMeta) ctx.onMeta({ type: "model", model: obj.model });
}

/**
 * Stream a chat completion. Works with standard OpenAI SSE (`data: {...}`)
 * and newline-delimited JSON. Calls onDelta for every text fragment.
 */
export async function streamChat(payload, opts = {}) {
  const { signal, timeout = 0, onDelta, onToolCall, onToolResult, onMeta } = opts;
  const headers = { "Content-Type": "application/json", Accept: "text/event-stream" };
  const token = getToken();
  if (token) headers.Authorization = `Bearer ${token}`;
  const guard = abortWithTimeout(signal, timeout);
  const ctx = { content: "", toolCalls: [], finishReason: null, onDelta, onToolCall, onToolResult, onMeta };

  let res;
  try {
    res = await fetch(apiUrl("/v1/chat/completions"), {
      method: "POST", headers, body: JSON.stringify({ ...payload, stream: true }),
      signal: guard.signal, credentials: "same-origin", cache: "no-store",
    });
  } catch (err) {
    guard.cleanup();
    if (err && err.name === "AbortError") throw new ApiError("Generowanie anulowane", { code: "aborted" });
    throw new ApiError("Brak połączenia z API czatu. Sprawdź serwer KomarOS.", { code: "network_error" });
  }

  if (!res.ok) {
    const body = await readBody(res);
    guard.cleanup();
    document.dispatchEvent(new CustomEvent("komaros:transport", { detail: { ok: false, status: res.status } }));
    const parsed = parseApiError(body, res.status);
    if (res.status === 401 && unauthorizedHandler) unauthorizedHandler(parsed);
    throw new ApiError(parsed.message, { status: res.status, code: parsed.code, detail: parsed.detail, payload: body });
  }
  document.dispatchEvent(new CustomEvent("komaros:transport", { detail: { ok: true, status: res.status } }));

  const type = (res.headers.get("content-type") || "").toLowerCase();
  if (type.includes("application/json")) {
    const body = await readBody(res);
    guard.cleanup();
    if (body && body.choices) normalizeChunk(body, ctx);
    else if (body && typeof body.content === "string") {
      ctx.content = body.content;
      if (onDelta) onDelta(body.content, ctx.content);
    } else if (body) normalizeChunk(body, ctx);
    return { content: ctx.content, toolCalls: ctx.toolCalls, finishReason: ctx.finishReason };
  }

  if (!res.body) {
    guard.cleanup();
    throw new ApiError("Serwer nie wysłał strumienia odpowiedzi", { code: "no_stream" });
  }

  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      const lines = buffer.split(/\r?\n/);
      buffer = lines.pop() || "";
      for (const rawLine of lines) {
        const line = rawLine.trim();
        if (!line) continue;
        let data = line;
        if (line.startsWith(":")) continue;
        if (line.startsWith("data:")) data = line.slice(5).trim();
        else if (line.startsWith("event:") || line.startsWith("id:") || line.startsWith("retry:")) continue;
        if (!data) continue;
        if (data === "[DONE]") continue;
        let obj;
        try { obj = JSON.parse(data); } catch { continue; }
        normalizeChunk(obj, ctx);
      }
    }
    if (buffer.trim()) {
      const line = buffer.trim();
      const data = line.startsWith("data:") ? line.slice(5).trim() : line;
      if (data && data !== "[DONE]") {
        try { normalizeChunk(JSON.parse(data), ctx); } catch { /* partial line */ }
      }
    }
  } catch (err) {
    if (err && err.name === "AbortError") throw new ApiError("Generowanie anulowane", { code: "aborted" });
    throw err;
  } finally {
    guard.cleanup();
    try { reader.releaseLock(); } catch { /* ignore */ }
  }
  return { content: ctx.content, toolCalls: ctx.toolCalls, finishReason: ctx.finishReason };
}

/** Convert a File/Blob to a data URL (used for images and uploads). */
export function fileToDataUrl(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result || ""));
    reader.onerror = () => reject(new Error(`Nie można odczytać pliku ${file.name || ""}`));
    reader.readAsDataURL(file);
  });
}

/** Base64 body without the data-URL prefix. */
export function dataUrlToBase64(dataUrl) {
  const i = String(dataUrl).indexOf(",");
  return i >= 0 ? String(dataUrl).slice(i + 1) : String(dataUrl);
}

export function downloadText(filename, text, mime = "text/plain;charset=utf-8") {
  const blob = new Blob([text], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 4000);
}

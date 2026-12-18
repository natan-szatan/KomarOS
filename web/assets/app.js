/* KomarOS web panel — vanilla ES module SPA. */
import {
  api, ApiError, errorMessage, streamChat, login as apiLogin, whoami, logoutRemote,
  authStatus, setupAccount as apiSetup,
  getToken, setToken, clearToken, getStoredUser, setStoredUser, onUnauthorized, wsUrl,
  fileToDataUrl, dataUrlToBase64, downloadText,
} from "./api.js";

/* ------------------------------------------------------------------ dom */
const $ = (sel, root = document) => root.querySelector(sel);

function appendAll(node, children) {
  for (const child of children.flat(Infinity)) {
    if (child === null || child === undefined || child === false) continue;
    node.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
}

function h(tag, attrs, ...children) {
  const node = document.createElement(tag);
  if (attrs && typeof attrs === "object" && !(attrs instanceof Node) && !Array.isArray(attrs)) {
    for (const [key, val] of Object.entries(attrs)) {
      if (val === null || val === undefined || val === false) continue;
      if (key === "class" || key === "className") node.className = val;
      else if (key === "text") node.textContent = String(val);
      else if (key === "html") node.innerHTML = val; // static, trusted markup only
      else if (key === "style" && typeof val === "object") Object.assign(node.style, val);
      else if (key === "dataset") Object.assign(node.dataset, val);
      else if (key.startsWith("on") && typeof val === "function") node.addEventListener(key.slice(2).toLowerCase(), val);
      else if (key === "value") node.value = val;
      else if (["checked", "disabled", "selected", "hidden", "readOnly", "required"].includes(key)) node[key] = !!val;
      else node.setAttribute(key, val === true ? "" : String(val));
    }
  } else if (attrs !== null && attrs !== undefined) {
    children.unshift(attrs);
  }
  appendAll(node, children);
  return node;
}

const ICONS = {
  dashboard: '<path d="M3 13h8V3H3v10Zm0 8h8v-5H3v5Zm10 0h8V11h-8v10Zm0-18v5h8V3h-8Z"/>',
  chat: '<path d="M21 12a8 8 0 0 1-8 8H5l-2 2V12a8 8 0 0 1 8-8h2a8 8 0 0 1 8 8Z"/><path d="M8 11h8M8 15h5"/>',
  models: '<path d="m12 3 8 4.5v9L12 21l-8-4.5v-9L12 3Z"/><path d="m4 7.5 8 4.5 8-4.5M12 12v9"/>',
  agents: '<circle cx="9" cy="8" r="3"/><path d="M3 20c0-3.3 2.7-6 6-6s6 2.7 6 6"/><circle cx="18" cy="9" r="2"/><path d="M15.5 20c0-2.5 1.4-4.5 4-4.5"/>',
  tasks: '<path d="M9 6h11M9 12h11M9 18h11"/><path d="m3 6 1 1 2-2M3 12l1 1 2-2M3 18l1 1 2-2"/>',
  code: '<path d="m8 8-4 4 4 4M16 8l4 4-4 4M14 5l-4 14"/>',
  skills: '<path d="M12 3l2.5 5 5.5.8-4 3.9.9 5.5-4.9-2.6L7.1 18l.9-5.5-4-3.9L9.5 8 12 3Z"/>',
  tools: '<path d="M14.7 6.3a4 4 0 0 0-5 5L3 18l3 3 6.7-6.7a4 4 0 0 0 5-5l-2.2 2.2-2.9-2.9 2.1-2.3Z"/>',
  kali: '<path d="M4 4h16v5H4zM4 12h10v8H4zM17 12h3v3h-3zM17 17h3v3h-3z"/>',
  files: '<path d="M4 4h6l2 3h8v13H4V4Z"/><path d="M4 10h16"/>',
  vision: '<path d="M2 12s3.5-6 10-6 10 6 10 6-3.5 6-10 6S2 12 2 12Z"/><circle cx="12" cy="12" r="2.6"/>',
  search: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="m16 16 5 5"/>',
  memory: '<path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M18 9h3M3 15h3M18 15h3"/><rect x="6" y="6" width="12" height="12" rx="2"/>',
  api: '<path d="M8 3H4v18h4M16 3h4v18h-4M10 8l-2 4 2 4M14 8l2 4-2 4"/>',
  hardware: '<rect x="5" y="5" width="14" height="14" rx="2"/><path d="M9 9h6v6H9zM9 2v3M15 2v3M9 19v3M15 19v3M2 9h3M19 9h3M2 15h3M19 15h3"/>',
  gpu: '<rect x="2" y="6" width="18" height="11" rx="2"/><circle cx="8" cy="11.5" r="2.5"/><path d="M14 9h3M14 13h3M6 17v3M12 17v3"/>',
  power: '<path d="M13 2 4 14h7l-1 8 9-12h-7l1-8Z"/>',
  network: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a15 15 0 0 1 0 18 15 15 0 0 1 0-18Z"/>',
  security: '<path d="M12 2 4 6v6c0 5 3.4 8.6 8 10 4.6-1.4 8-5 8-10V6l-8-4Z"/><path d="m9 12 2 2 4-5"/>',
  logs: '<path d="M5 3h11l3 3v15H5V3Z"/><path d="M8 9h7M8 13h7M8 17h4"/>',
  updates: '<path d="M21 12a9 9 0 0 1-15.5 6.2M3 12a9 9 0 0 1 15.5-6.2"/><path d="M21 3v6h-6M3 21v-6h6"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1-2.8 2.8-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.6V21h-4v-.1a1.7 1.7 0 0 0-1-1.6 1.7 1.7 0 0 0-1.9.3l-.1.1L4.2 17l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.6-1H3v-4h.1a1.7 1.7 0 0 0 1.6-1 1.7 1.7 0 0 0-.3-1.9L4.2 7 7 4.2l.1.1a1.7 1.7 0 0 0 1.9.3 1.7 1.7 0 0 0 1-1.6V3h4v.1a1.7 1.7 0 0 0 1 1.6 1.7 1.7 0 0 0 1.9-.3l.1-.1L19.8 7l-.1.1a1.7 1.7 0 0 0-.3 1.9 1.7 1.7 0 0 0 1.6 1h.1v4H21a1.7 1.7 0 0 0-1.6 1Z"/>',
};

function icon(name, cls = "nav-icon") {
  const moduleIcons = {
    models: "ai-models", agents: "agents", code: "code", tools: "terminal",
    files: "storage", hardware: "hardware", security: "security", network: "network",
    power: "power", settings: "settings", kali: "plugins", updates: "installer",
  };
  const span = h("span", { class: cls, "aria-hidden": "true" });
  if (moduleIcons[name]) {
    span.append(h("img", {
      class: "nav-icon-img",
      src: `/branding/icons/modules/${moduleIcons[name]}/icon.svg`,
      alt: "",
      width: "18",
      height: "18",
      loading: "lazy",
      decoding: "async",
    }));
    return span;
  }
  span.innerHTML = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">${ICONS[name] || ICONS.dashboard}</svg>`;
  return span;
}

/* --------------------------------------------------------------- format */
function toNum(value, fallback = 0) {
  const n = typeof value === "number" ? value : parseFloat(value);
  return Number.isFinite(n) ? n : fallback;
}
function clamp(n, min, max) { return Math.max(min, Math.min(max, n)); }
function fmtBytes(bytes) {
  const n = toNum(bytes);
  if (n <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(units.length - 1, Math.floor(Math.log(n) / Math.log(1024)));
  const v = n / 1024 ** i;
  return `${v >= 100 ? v.toFixed(0) : v.toFixed(v >= 10 ? 1 : 2)} ${units[i]}`;
}
function fmtMB(mb) { return fmtBytes(toNum(mb) * 1024 * 1024); }
function fmtSizeBytes(bytes) { return fmtBytes(bytes); }
function fmtNum(n, digits = 0) { return toNum(n).toLocaleString("pl-PL", { maximumFractionDigits: digits }); }
function fmtPct(n, digits = 0) { return `${toNum(n).toFixed(digits)}%`; }
function fmtDuration(secs) {
  const s = Math.max(0, Math.floor(toNum(secs)));
  const d = Math.floor(s / 86400);
  const hr = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d} d ${hr} h`;
  if (hr > 0) return `${hr} h ${m} min`;
  if (m > 0) return `${m} min`;
  return `${s} s`;
}
function fmtDate(value) {
  if (!value) return "—";
  const d = value instanceof Date ? value : new Date(value);
  if (Number.isNaN(d.getTime())) return String(value);
  return d.toLocaleString("pl-PL", { year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" });
}
function shortId(id) {
  const s = String(id || "");
  return s.length > 14 ? `${s.slice(0, 8)}…${s.slice(-4)}` : s || "—";
}
function getPath(obj, path, fallback) {
  if (!obj) return fallback;
  let cur = obj;
  for (const part of String(path).split(".")) {
    if (cur === null || cur === undefined) return fallback;
    cur = cur[part];
  }
  return cur === undefined || cur === null ? fallback : cur;
}
function pick(obj, paths, fallback) {
  for (const p of paths) {
    const v = getPath(obj, p);
    if (v !== undefined && v !== null) return v;
  }
  return fallback;
}
function asList(data, ...extraKeys) {
  if (Array.isArray(data)) return data;
  if (!data || typeof data !== "object") return [];
  for (const key of [...extraKeys, "items", "data", "results"]) {
    if (Array.isArray(data[key])) return data[key];
  }
  return [];
}
function firstValue(data, ...keys) {
  if (!data || typeof data !== "object") return data;
  for (const key of keys) if (data[key] !== undefined) return data[key];
  return data;
}
function oneLine(text, max = 120) {
  const s = String(text ?? "").replace(/\s+/g, " ").trim();
  return s.length > max ? `${s.slice(0, max)}…` : s;
}
function badge(text, kind = "") { return h("span", { class: `badge ${kind}`.trim(), text: String(text) }); }
function statusBadge(status) {
  const s = String(status || "unknown").toLowerCase();
  const kind = ["ok", "running", "ready", "online", "connected", "done", "completed", "success", "verified", "active", "enabled"].includes(s) ? "mint"
    : ["queued", "pending", "starting", "loading", "warning"].includes(s) ? "warn"
    : ["failed", "error", "offline", "cancelled", "revoked", "denied", "critical"].includes(s) ? "bad"
    : "blue";
  return badge(status || "?", kind);
}
function pretty(data) {
  if (data === null || data === undefined) return "";
  if (typeof data === "string") return data;
  try { return JSON.stringify(data, null, 2); } catch { return String(data); }
}

/* --------------------------------------------------------------- layout  */
function statLine(key, value) {
  return h("div", { class: "stat-line" }, h("span", { class: "k", text: key }), h("span", { class: "v" }, value));
}
function meter(pct, kind = "") {
  const p = clamp(toNum(pct), 0, 100);
  return h("div", { class: `meter ${kind}`.trim(), role: "progressbar", "aria-valuenow": String(Math.round(p)), "aria-valuemin": "0", "aria-valuemax": "100" }, h("span", { style: { width: `${p}%` } }));
}
function field(label, control, hint) {
  return h("label", { class: "field" }, h("span", { text: label }), control, hint ? h("small", { text: hint }) : null);
}
function actionLink(label, href) { return h("a", { href, text: label }); }
function emptyState(title, hint, action) {
  return h("div", { class: "empty" },
    h("strong", { text: title }),
    hint ? h("p", { class: "small", text: hint }) : null,
    action || null);
}
function errorPanel(err) {
  const msg = typeof err === "string" ? err : errorMessage(err);
  const code = err instanceof ApiError && (err.code || err.status) ? `${err.status ? `HTTP ${err.status} · ` : ""}${err.code || ""}` : "";
  return h("div", { class: "error-box", role: "alert" }, h("span", { text: msg }), code ? h("span", { class: "mono", text: code }) : null);
}
function card(title, body, opts = {}) {
  const head = h("div", { class: "card-head" },
    h("div", { class: "grow" }, h("h3", { text: title })),
    opts.actions || null,
    opts.link ? actionLink(opts.link.label, opts.link.href) : null);
  return h("section", { class: `card ${opts.class || ""}`.trim() }, head, h("div", { class: "card-body" }, body));
}
function table(headers, rows, opts = {}) {
  const thead = h("thead", {}, h("tr", {}, headers.map((head) => {
    const spec = typeof head === "object" ? head : { label: head };
    return h("th", { class: spec.num ? "num" : "", text: spec.label });
  })));
  const tbody = h("tbody", {});
  if (!rows.length) {
    tbody.append(h("tr", {}, h("td", { colspan: String(headers.length), class: "muted" }, opts.empty || "Brak danych")));
  } else {
    for (const row of rows) {
      const cells = Array.isArray(row) ? row : [row];
      tbody.append(h("tr", {}, cells.map((cell) => {
        if (cell && typeof cell === "object" && !(cell instanceof Node) && "text" in cell) {
          return h("td", { class: cell.class || "" }, cell.text);
        }
        return h("td", {}, cell);
      })));
    }
  }
  return h("div", { class: "table-wrap" }, h("table", {}, thead, tbody));
}
function pageHead(title, description, actions) {
  return h("div", { class: "page-head" },
    h("div", { class: "grow" }, h("h2", { text: title }), description ? h("p", { text: description }) : null),
    actions ? h("div", { class: "page-actions" }, actions) : null);
}
function sectionTitle(title) {
  return h("div", { class: "section-title" }, h("h2", { text: title }), h("span", { class: "line" }));
}

/* --------------------------------------------------------------- feedback */
function toast(message, kind = "info", title = "") {
  const root = $("#toasts");
  if (!root) return;
  while (root.children.length >= 4) root.firstElementChild.remove();
  const node = h("div", { class: `toast ${kind}`.trim(), role: "status" },
    title || kind === "error" ? h("span", { class: "toast-title", text: title || "Błąd" }) : null,
    h("span", { text: String(message) }));
  node.addEventListener("click", () => node.remove());
  root.append(node);
  setTimeout(() => node.remove(), kind === "error" ? 9000 : 5200);
}
function showError(box, err) {
  if (!box) { toast(errorMessage(err), "error"); return; }
  box.replaceChildren(errorPanel(err));
}
function showNotice(box, text, kind = "info") {
  if (!box) return;
  box.replaceChildren(h("div", { class: `notice ${kind}`.trim(), text }));
}

function openModal({ title, body, actions = [], wide = false, onClose = null }) {
  const root = $("#modal-root");
  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    root.hidden = true;
    root.replaceChildren();
    root.onclick = null;
    document.removeEventListener("keydown", onKey);
    if (onClose) onClose();
  };
  const onKey = (ev) => {
    if (ev.key === "Escape") { ev.preventDefault(); close(); }
  };
  const modal = h("div", { class: `modal ${wide ? "wide" : ""}`.trim(), role: "dialog", "aria-modal": "true", "aria-label": title },
    h("div", { class: "row between" },
      h("div", {}, h("h2", { text: title }), body && body.dataset && body.dataset.subtitle ? h("p", { class: "muted small", text: body.dataset.subtitle }) : null),
      h("button", { class: "icon-btn modal-close", type: "button", "aria-label": "Zamknij", onclick: close, text: "✕" })),
    body ? h("div", { class: "modal-body" }, body) : null,
    h("div", { class: "modal-actions" },
      actions.length ? actions.map((action) => h("button", {
        class: `btn ${action.kind || ""}`.trim(), type: "button", text: action.label, disabled: action.disabled,
        onclick: async (ev) => {
          const button = ev.currentTarget;
          if (!action.onClick) { close(); return; }
          const previous = button.textContent;
          button.disabled = true;
          try {
            const result = await action.onClick(close);
            if (result === false) button.disabled = false;
          } catch (err) {
            button.disabled = false;
            toast(errorMessage(err), "error");
          } finally {
            if (!closed) { button.disabled = false; button.textContent = previous; }
          }
        },
      })) : [h("button", { class: "btn", type: "button", text: "Zamknij", onclick: close })]));
  root.replaceChildren(modal);
  root.hidden = false;
  root.onclick = (ev) => { if (ev.target === root) close(); };
  document.addEventListener("keydown", onKey);
  const focusable = modal.querySelector("input:not([type=hidden]), textarea, select, button");
  if (focusable) setTimeout(() => focusable.focus(), 20);
  return close;
}

function confirmAction({ title = "Potwierdź operację", message = "", confirmLabel = "Wykonaj", danger = true, requireText = "", checkboxLabel = "", details = null }) {
  return new Promise((resolve) => {
    let settled = false;
    const textBox = requireText ? h("input", { type: "text", autocomplete: "off", spellcheck: "false", placeholder: requireText }) : null;
    const checkBox = checkboxLabel ? h("input", { type: "checkbox" }) : null;
    const body = h("div", { class: "col" },
      message ? h("p", { text: message }) : null,
      details || null,
      requireText ? h("div", { class: "field" }, h("span", { text: `Wpisz „${requireText}”, aby potwierdzić` }), textBox) : null,
      checkboxLabel ? h("label", { class: "check" }, checkBox, h("span", { text: checkboxLabel })) : null);
    const finish = (value) => {
      if (settled) return;
      settled = true;
      resolve(value);
      close();
    };
    const valid = () => (!requireText || textBox.value === requireText) && (!checkboxLabel || checkBox.checked);
    const close = openModal({
      title,
      body,
      actions: [
        { label: "Anuluj", kind: "btn-ghost", onClick: () => finish(false) },
        { label: confirmLabel, kind: danger ? "btn-danger" : "btn-primary", onClick: () => { if (!valid()) return false; finish(true); } },
      ],
      onClose: () => { if (!settled) { settled = true; resolve(false); } },
    });
    const actionButtons = $("#modal-root .modal-actions")?.querySelectorAll("button") || [];
    const confirmButton = actionButtons[actionButtons.length - 1];
    if (confirmButton) {
      confirmButton.disabled = !valid();
      const refresh = () => { confirmButton.disabled = !valid(); };
      if (textBox) textBox.addEventListener("input", refresh);
      if (checkBox) checkBox.addEventListener("change", refresh);
      const firstInput = textBox || checkBox;
      if (firstInput) setTimeout(() => firstInput.focus(), 20);
    }
  });
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    toast("Skopiowano do schowka", "ok");
  } catch {
    const area = h("textarea", { style: { position: "fixed", opacity: "0" } });
    area.value = text;
    document.body.append(area);
    area.select();
    try { document.execCommand("copy"); toast("Skopiowano do schowka", "ok"); }
    catch { toast("Nie udało się skopiować", "error"); }
    area.remove();
  }
}

/* --------------------------------------------------------------- history */
const history = { cpu: [], ram: [], battery: [] };
function pushHistory(key, value, max = 60) {
  const v = toNum(value, NaN);
  if (!Number.isFinite(v)) return;
  history[key].push(v);
  if (history[key].length > max) history[key].shift();
}
function drawChart(canvas, values, opts = {}) {
  if (!canvas) return;
  const dpr = window.devicePixelRatio || 1;
  const width = Math.max(60, canvas.clientWidth || 240);
  const height = Math.max(30, canvas.clientHeight || 74);
  canvas.width = Math.round(width * dpr);
  canvas.height = Math.round(height * dpr);
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, width, height);
  const color = opts.color || "#5ad1a5";
  const min = opts.min ?? 0;
  const max = Math.max(opts.max ?? 100, min + 1);
  ctx.strokeStyle = "rgba(139,154,166,.12)";
  ctx.lineWidth = 1;
  for (let i = 1; i <= 3; i += 1) {
    const y = (height / 4) * i;
    ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(width, y); ctx.stroke();
  }
  if (values.length < 2) {
    ctx.fillStyle = "rgba(139,154,166,.5)";
    ctx.font = "10px ui-monospace, monospace";
    ctx.fillText("zbieranie próbek…", 8, height / 2);
    return;
  }
  const step = width / (values.length - 1);
  const yFor = (v) => height - 4 - ((clamp(v, min, max) - min) / (max - min)) * (height - 8);
  const grad = ctx.createLinearGradient(0, 0, 0, height);
  grad.addColorStop(0, `${color}33`);
  grad.addColorStop(1, `${color}00`);
  ctx.beginPath();
  values.forEach((v, i) => {
    const x = i * step;
    const y = yFor(v);
    if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
  });
  ctx.lineTo(width, height); ctx.lineTo(0, height); ctx.closePath();
  ctx.fillStyle = grad; ctx.fill();
  ctx.beginPath();
  values.forEach((v, i) => {
    const x = i * step; const y = yFor(v);
    if (i === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = color; ctx.lineWidth = 1.6; ctx.lineJoin = "round"; ctx.stroke();
  ctx.beginPath();
  ctx.arc(width, yFor(values[values.length - 1]), 2.2, 0, Math.PI * 2);
  ctx.fillStyle = color; ctx.fill();
}

/* --------------------------------------------------------------- app state */
const ROUTES = [
  { id: "dashboard", title: "Dashboard", kicker: "Przegląd", icon: "dashboard", group: "Monitor", render: viewDashboard },
  { id: "chat", title: "Chat", kicker: "Modele i agenci", icon: "chat", group: "AI", render: viewChat },
  { id: "models", title: "Models", kicker: "Modele lokalne", icon: "models", group: "AI", render: viewModels },
  { id: "agents", title: "Agents", kicker: "Role i zespoły", icon: "agents", group: "AI", render: viewAgents },
  { id: "skills", title: "Skills", kicker: "Umiejętności", icon: "skills", group: "AI", render: viewSkills },
  { id: "tasks", title: "Tasks", kicker: "Kolejka jobów", icon: "tasks", group: "Monitor", render: viewTasks },
  { id: "code", title: "Code", kicker: "Analiza projektu", icon: "code", group: "Praca", render: viewCode },
  { id: "files", title: "Files", kicker: "Pliki lokalne", icon: "files", group: "Praca", render: viewFiles },
  { id: "vision", title: "Vision", kicker: "Obraz i OCR", icon: "vision", group: "Praca", render: viewVision },
  { id: "search", title: "Search", kicker: "Wyszukiwanie", icon: "search", group: "Praca", render: viewSearch },
  { id: "memory", title: "Memory", kicker: "Pamięć trwała", icon: "memory", group: "Praca", render: viewMemory },
  { id: "tools", title: "Tools", kicker: "Katalog narzędzi", icon: "tools", group: "Narzędzia", render: viewTools },
  { id: "kali", title: "Kali Toolkit", kicker: "Pakiety Kali", icon: "kali", group: "Narzędzia", render: viewKali },
  { id: "hardware", title: "Hardware", kicker: "Sprzęt", icon: "hardware", group: "System", render: viewHardware },
  { id: "gpu", title: "GPU", kicker: "Akceleracja", icon: "gpu", group: "System", render: viewGpu },
  { id: "power", title: "Power", kicker: "Energia", icon: "power", group: "System", render: viewPower },
  { id: "network", title: "Network", kicker: "Sieć i Tailscale", icon: "network", group: "System", render: viewNetwork },
  { id: "security", title: "Security", kicker: "Dostęp i audyt", icon: "security", group: "System", render: viewSecurity },
  { id: "logs", title: "Logs", kicker: "Logi systemowe", icon: "logs", group: "Monitor", render: viewLogs },
  { id: "updates", title: "Updates", kicker: "Wersje i backup", icon: "updates", group: "System", render: viewUpdates },
  { id: "api", title: "API", kicker: "Integracje i tokeny", icon: "api", group: "System", render: viewApi },
  { id: "settings", title: "Settings", kicker: "Konfiguracja", icon: "settings", group: "System", render: viewSettings },
];
const NAV_GROUPS = ["Monitor", "AI", "Praca", "Narzędzia", "System"];
const MOBILE_NAV = ["dashboard", "chat", "tasks", "tools", "settings"];

const state = {
  user: null,
  route: "",
  epoch: 0,
  cleanups: [],
  eventHandlers: [],
  ws: null,
  wsTimer: null,
  wsRetry: 0,
  wsManual: false,
  apiOnline: false,
  booted: false,
};

function alive(epoch) { return epoch === state.epoch; }
function onCleanup(fn) { state.cleanups.push(fn); }
function cleanupView() {
  const jobs = state.cleanups.splice(0);
  for (const fn of jobs) {
    try { fn(); } catch { /* ignore */ }
  }
  state.eventHandlers = [];
}
function onEvent(fn) { state.eventHandlers.push(fn); }
function every(ms, fn, runNow = true) {
  let stopped = false;
  const tick = async () => {
    if (stopped) return;
    try { await fn(); } catch (err) { if (!(err instanceof ApiError) || err.code !== "aborted") console.warn("[KomarOS poll]", err); }
  };
  if (runNow) tick();
  const id = setInterval(tick, ms);
  onCleanup(() => { stopped = true; clearInterval(id); });
  return () => { stopped = true; clearInterval(id); };
}
function setApiStatus(ok) {
  state.apiOnline = ok;
  const dot = $("#api-dot"); const label = $("#api-label");
  if (dot) dot.className = `dot ${ok ? "ok" : "bad"}`;
  if (label) label.textContent = ok ? "API online" : "API offline";
  const pill = $("#top-status");
  if (pill) {
    pill.className = `status-pill ${ok ? "online" : "offline"}`;
    pill.replaceChildren(h("span", { class: "dot" }), h("span", { text: ok ? "online" : "offline" }));
  }
}
function setWsStatus(ok) {
  const dot = $("#ws-dot"); const label = $("#ws-label");
  if (dot) dot.className = `dot ${ok ? "ok" : "bad"}`;
  if (label) label.textContent = ok ? "WebSocket online" : "WebSocket offline";
}

/* --------------------------------------------------------------- navigation */
function routeFromHash() {
  const raw = location.hash.replace(/^#\/?/, "");
  const id = raw.split("?")[0].split("/")[0] || "dashboard";
  return ROUTES.find((r) => r.id === id) || ROUTES[0];
}
function buildNav() {
  const nav = $("#nav-list");
  const bottom = $("#bottom-nav");
  nav.replaceChildren();
  for (const group of NAV_GROUPS) {
    const linkGroup = h("div", { class: "nav-group" }, h("span", { class: "nav-label", text: group }));
    for (const route of ROUTES.filter((r) => r.group === group)) {
      linkGroup.append(h("a", { class: "nav-link", href: `#/${route.id}`, dataset: { route: route.id } },
        icon(route.icon), h("span", { text: route.title })));
    }
    nav.append(linkGroup);
  }
  bottom.replaceChildren();
  for (const id of MOBILE_NAV) {
    const route = ROUTES.find((r) => r.id === id);
    if (!route) continue;
    bottom.append(h("a", { href: `#/${route.id}`, dataset: { route: route.id }, "aria-label": route.title },
      icon(route.icon, ""), h("span", { text: route.title })));
  }
}
function markActive(route) {
  document.querySelectorAll("[data-route]").forEach((el) => {
    const active = el.dataset.route === route.id;
    el.classList.toggle("active", active);
    if (active) el.setAttribute("aria-current", "page"); else el.removeAttribute("aria-current");
  });
}
async function renderRoute() {
  if (!state.user) return;
  const route = routeFromHash();
  const epoch = ++state.epoch;
  state.route = route.id;
  cleanupView();
  closeSidebar();
  markActive(route);
  $("#page-title").textContent = route.title;
  $("#page-kicker").textContent = route.kicker;
  document.title = `${route.title} · KomarOS`;
  const view = $("#view");
  view.replaceChildren(h("div", { class: "loading", text: "Wczytywanie" }));
  try {
    const out = await route.render(view, { epoch, alive: () => alive(epoch) });
    if (out instanceof Node && alive(epoch)) view.replaceChildren(out);
  } catch (err) {
    if (alive(epoch)) view.replaceChildren(errorPanel(err));
    if (err instanceof ApiError && err.status !== 401) toast(errorMessage(err), "error");
  }
  view.focus({ preventScroll: true });
}

function openSidebar() {
  $("#sidebar").classList.add("open");
  $("#scrim").hidden = false;
  $("#menu-btn").setAttribute("aria-expanded", "true");
}
function closeSidebar() {
  $("#sidebar").classList.remove("open");
  $("#scrim").hidden = true;
  $("#menu-btn").setAttribute("aria-expanded", "false");
}

/* ------------------------------------------------------------------- auth */
function showAuthMode(mode) {
  const setup = mode === "setup";
  $("#setup-form").hidden = !setup;
  $("#login-form").hidden = setup;
  $("#login-title").textContent = setup ? "Utwórz konto administratora" : "Zaloguj się";
  $("#login-sub").textContent = setup
    ? "To pierwsze uruchomienie tej instalacji. Konto administratora powstaje lokalnie i nigdy nie opuszcza tej maszyny."
    : "Panel działa lokalnie. Dane nie opuszczają tej maszyny.";
  $("#login-hint").hidden = setup;
  const focus = setup ? "#setup-user" : "#login-user";
  setTimeout(() => { try { $(focus).focus(); } catch { /* ignore */ } }, 40);
}
async function refreshAuthMode() {
  try {
    const status = await authStatus();
    showAuthMode(status && status.setup_required ? "setup" : "login");
  } catch {
    showAuthMode("login");
  }
}
function loginScreen(message = "") {
  $("#boot").hidden = true;
  $("#app").hidden = true;
  $("#login-screen").hidden = false;
  $("#login-host").textContent = location.host || "localhost";
  const error = $("#login-error");
  if (message) { error.hidden = false; error.textContent = message; } else { error.hidden = true; error.textContent = ""; }
  refreshAuthMode();
}
function normalizeUser(data, fallbackName = "") {
  const user = firstValue(data, "user", "account", "profile");
  if (!user || typeof user !== "object") return { username: fallbackName || "admin", role: "" };
  return {
    username: String(user.username || user.name || fallbackName || "admin"),
    role: String(user.role || user.level || ""),
    ...user,
  };
}
function enterApp(user) {
  state.user = user || { username: "admin", role: "" };
  setStoredUser(state.user);
  $("#login-screen").hidden = true;
  $("#app").hidden = false;
  $("#boot").hidden = true;
  const name = state.user.username || "admin";
  $("#user-name").textContent = name;
  $("#user-role").textContent = state.user.role || "operator";
  $("#user-avatar").textContent = name.slice(0, 1).toUpperCase();
  $("#login-host").textContent = location.host;
  $("#sidebar-version").textContent = `KomarOS · ${location.host}`;
  if (!state.booted) { state.booted = true; buildNav(); }
  connectWs();
  if (!location.hash) location.hash = "#/dashboard";
  renderRoute();
}
function doLogout(message = "") {
  state.wsManual = true;
  if (state.ws) { try { state.ws.close(); } catch { /* ignore */ } state.ws = null; }
  if (state.wsTimer) { clearTimeout(state.wsTimer); state.wsTimer = null; }
  setWsStatus(false);
  clearToken();
  state.user = null;
  setApiStatus(false);
  loginScreen(message);
}
async function handleLogin(ev) {
  ev.preventDefault();
  const button = $("#login-submit");
  const error = $("#login-error");
  error.hidden = true;
  const username = $("#login-user").value.trim();
  const password = $("#login-pass").value;
  if (!username || !password) { error.hidden = false; error.textContent = "Podaj użytkownika i hasło."; return; }
  button.disabled = true; button.textContent = "Logowanie…";
  try {
    const result = await apiLogin(username, password);
    const token = result && (result.token || result.access_token);
    if (!token) throw new ApiError("API nie zwróciło tokenu logowania.", { code: "bad_login_response" });
    setToken(token);
    let user;
    try { user = normalizeUser(await whoami(), username); }
    catch { user = { username, role: result.role || "" }; }
    $("#login-pass").value = "";
    enterApp(user);
  } catch (err) {
    error.hidden = false;
    error.textContent = errorMessage(err);
  } finally {
    button.disabled = false; button.textContent = "Zaloguj";
  }
}
async function handleSetup(ev) {
  ev.preventDefault();
  const button = $("#setup-submit");
  const error = $("#setup-error");
  error.hidden = true;
  const username = $("#setup-user").value.trim();
  const password = $("#setup-pass").value;
  const confirm = $("#setup-pass2").value;
  const fail = (message) => { error.hidden = false; error.textContent = message; };
  if (username.length < 3) return fail("Nazwa administratora musi mieć co najmniej 3 znaki.");
  if (password.length < 8) return fail("Hasło musi mieć co najmniej 8 znaków.");
  if (password !== confirm) return fail("Hasła nie są identyczne.");
  button.disabled = true; button.textContent = "Tworzenie konta…";
  try {
    const result = await apiSetup(username, password);
    const token = result && (result.token || result.access_token);
    if (!token) throw new ApiError("API nie zwróciło tokenu logowania.", { code: "bad_setup_response" });
    setToken(token);
    $("#setup-pass").value = ""; $("#setup-pass2").value = "";
    enterApp({ username, role: result.role || "admin" });
  } catch (err) {
    if (err && err.status === 409) {
      showAuthMode("login");
      loginScreen("Konto administratora już istnieje. Zaloguj się.");
      return;
    }
    fail(errorMessage(err));
  } finally {
    button.disabled = false; button.textContent = "Utwórz konto administratora";
  }
}

/* -------------------------------------------------------------- websocket */
function connectWs() {
  if (!getToken() || document.hidden) return;
  state.wsManual = false;
  if (state.ws) { try { state.ws.close(); } catch { /* ignore */ } }
  let socket;
  try { socket = new WebSocket(wsUrl()); }
  catch { setWsStatus(false); scheduleWs(); return; }
  state.ws = socket;
  socket.onopen = () => {
    state.wsRetry = 0;
    setWsStatus(true);
    try { socket.send(JSON.stringify({ type: "auth", token: getToken() })); } catch { /* ignore */ }
  };
  socket.onmessage = (ev) => {
    let data;
    try { data = JSON.parse(ev.data); } catch { return; }
    if (!data || typeof data !== "object") return;
    if (data.type === "pong" || data.type === "hello") return;
    for (const handler of state.eventHandlers.slice()) {
      try { handler(data); } catch (err) { console.warn("[KomarOS ws handler]", err); }
    }
    if (data.type === "system_notice") {
      const severity = String(data.severity || "info");
      toast(String(data.message || "Powiadomienie systemowe"), severity === "error" ? "error" : severity === "ok" ? "ok" : "info", "KomarOS");
    }
    if (data.type === "agent_finished") {
      toast(`${data.agent || "Agent"} zakończył job ${shortId(data.job)}: ${data.ok ? "sukces" : "błąd"}`, data.ok ? "ok" : "error", "Agent");
    }
  };
  socket.onerror = () => setWsStatus(false);
  socket.onclose = () => {
    setWsStatus(false);
    if (state.ws === socket) state.ws = null;
    if (!state.wsManual) scheduleWs();
  };
}
function scheduleWs() {
  if (state.wsTimer || state.wsManual || !getToken()) return;
  const delay = Math.min(15000, 1000 * 2 ** state.wsRetry);
  state.wsRetry = Math.min(state.wsRetry + 1, 5);
  state.wsTimer = setTimeout(() => { state.wsTimer = null; connectWs(); }, delay);
}

/* ------------------------------------------------------------------ boot */
async function boot() {
  document.documentElement.dataset.density = localStorage.getItem("komaros.density") || "comfortable";
  $("#login-form").addEventListener("submit", handleLogin);
  $("#setup-form").addEventListener("submit", handleSetup);
  $("#menu-btn").addEventListener("click", openSidebar);
  $("#sidebar-close").addEventListener("click", closeSidebar);
  $("#scrim").addEventListener("click", closeSidebar);
  window.addEventListener("hashchange", renderRoute);
  window.addEventListener("resize", () => {
    // Charts re-draw themselves on next poll; resize only scales canvas backing store.
    document.querySelectorAll("canvas.chart").forEach((canvas) => {
      const key = canvas.dataset.history;
      if (key && history[key]) drawChart(canvas, history[key], { color: canvas.dataset.color || "#5ad1a5" });
    });
  });
  $("#user-btn").addEventListener("click", () => {
    const menu = $("#user-menu");
    menu.hidden = !menu.hidden;
    $("#user-btn").setAttribute("aria-expanded", String(!menu.hidden));
  });
  document.addEventListener("click", (ev) => {
    const menu = $("#user-menu");
    if (!menu || menu.hidden) return;
    if (!ev.target.closest("#user-menu") && !ev.target.closest("#user-btn")) {
      menu.hidden = true;
      $("#user-btn").setAttribute("aria-expanded", "false");
    }
  });
  $("#user-menu").addEventListener("click", async (ev) => {
    const action = ev.target.closest("button")?.dataset.action;
    $("#user-menu").hidden = true;
    if (action === "settings") location.hash = "#/settings";
    if (action === "logout") {
      await logoutRemote();
      doLogout("Wylogowano.");
    }
  });
  onUnauthorized((info) => {
    if (state.user) doLogout("Sesja wygasła. Zaloguj się ponownie.");
    else if (!getToken()) loginScreen(info?.message || "");
  });
  document.addEventListener("komaros:transport", (ev) => {
    if (ev.detail && typeof ev.detail.ok === "boolean") {
      setApiStatus(ev.detail.ok);
      if (!ev.detail.ok && ev.detail.status === 0) setWsStatus(!!state.ws && state.ws.readyState === WebSocket.OPEN);
    }
  });
  document.addEventListener("visibilitychange", () => {
    if (!state.user) return;
    if (document.hidden) {
      if (state.ws) { try { state.ws.close(); } catch { /* ignore */ } }
    } else {
      connectWs();
      renderRoute();
    }
  });
  setApiStatus(false);
  setWsStatus(false);
  const stored = getStoredUser();
  if (!getToken()) { loginScreen(); return; }
  $("#boot").hidden = false;
  try {
    const user = normalizeUser(await whoami());
    enterApp(user);
  } catch (err) {
    if (err instanceof ApiError && err.status === 401) {
      clearToken();
      loginScreen("Sesja wygasła. Zaloguj się ponownie.");
    } else {
      loginScreen(errorMessage(err));
    }
  }
}

/* --------------------------------------------------------------- dashboard */
function dashCard(title, link) {
  const body = h("div", { class: "card-body" });
  return { card: card(title, body, { link }), body };
}
function normalizeAgentCounts(status) {
  const raw = status.agents ?? status.agent;
  if (Array.isArray(raw)) {
    return { active: raw.filter((a) => ["running", "active", "busy"].includes(String(a.status || "").toLowerCase())).length, total: raw.length, list: raw };
  }
  if (raw && typeof raw === "object") {
    const total = toNum(raw.total ?? raw.count ?? raw.registered, 0);
    const active = toNum(raw.active ?? raw.running ?? raw.busy, 0);
    return { active, total: total || toNum(raw.list?.length, 0), list: asList(raw, "list", "agents") };
  }
  return { active: toNum(status.active_agents, 0), total: toNum(status.agents_total, 0), list: [] };
}
function normalizeJobs(status) {
  const raw = status.jobs ?? status.queue ?? {};
  if (Array.isArray(raw)) {
    const count = (names) => raw.filter((j) => names.includes(String(j.status || "").toLowerCase())).length;
    const current = raw.find((j) => ["running", "active"].includes(String(j.status || "").toLowerCase())) || null;
    return {
      queued: count(["queued", "pending"]),
      running: count(["running", "active"]),
      done: count(["done", "completed", "success"]),
      failed: count(["failed", "error", "cancelled"]),
      current_task: current?.task || current?.input?.task || "",
      current_backend: current?.backend || "",
      current_stage: current?.stage || "",
      list: raw,
    };
  }
  const current = raw.current && typeof raw.current === "object" ? raw.current : null;
  return {
    queued: toNum(raw.queued ?? raw.pending, toNum(status.queued_jobs, 0)),
    running: toNum(raw.running ?? raw.active, toNum(status.running_jobs, 0)),
    done: toNum(raw.done ?? raw.completed, 0),
    failed: toNum(raw.failed ?? raw.errors, 0),
    current_task: raw.current_task || current?.task || "",
    current_backend: raw.current_backend || current?.backend || "",
    current_stage: raw.current_stage || current?.stage || "",
    current,
    list: asList(raw, "list", "jobs"),
  };
}
async function viewDashboard(view, ctx) {
  const refreshBtn = h("button", { class: "btn btn-sm", type: "button", text: "Odśwież" });
  const stamp = h("span", { class: "muted tiny mono", text: "—" });
  const alertBox = h("div", {});
  const cards = {
    system: dashCard("Status systemu"),
    model: dashCard("Aktywny model / backend", { label: "Modele", href: "#/models" }),
    cpu: dashCard("CPU"),
    ram: dashCard("RAM"),
    gpu: dashCard("GPU / VRAM", { label: "GPU", href: "#/gpu" }),
    temps: dashCard("Temperatury"),
    power: dashCard("Bateria / energia", { label: "Power", href: "#/power" }),
    agents: dashCard("Aktywni agenci", { label: "Agenci", href: "#/agents" }),
    jobs: dashCard("Kolejka zadań", { label: "Tasks", href: "#/tasks" }),
    api: dashCard("API", { label: "Dokumentacja", href: "#/api" }),
    tailscale: dashCard("Tailscale", { label: "Network", href: "#/network" }),
    tools: dashCard("Narzędzia", { label: "Tools", href: "#/tools" }),
  };
  const grid = h("div", { class: "grid wide" },
    cards.system.card, cards.model.card, cards.cpu.card, cards.ram.card,
    cards.gpu.card, cards.temps.card, cards.power.card, cards.agents.card,
    cards.jobs.card, cards.api.card, cards.tailscale.card, cards.tools.card);
  view.replaceChildren(
    pageHead("Pulpit", "Stan lokalnego węzła, modele, agenci i zasoby. Odświeżanie co 5 s.", h("div", { class: "row" }, stamp, refreshBtn)),
    alertBox, grid);

  let busy = false;
  let lastStatus = null;
  let lastHw = null;

  async function refresh(manual = false) {
    if (busy) return;
    busy = true;
    if (manual) refreshBtn.disabled = true;
    const [sRes, hRes] = await Promise.allSettled([api.get("/v1/system/status"), api.get("/v1/system/hardware")]);
    busy = false;
    refreshBtn.disabled = false;
    if (!ctx.alive()) return;
    const errors = [];
    if (sRes.status === "fulfilled") lastStatus = sRes.value; else errors.push(`Status: ${errorMessage(sRes.reason)}`);
    if (hRes.status === "fulfilled") lastHw = hRes.value; else errors.push(`Hardware: ${errorMessage(hRes.reason)}`);
    if (!lastStatus && !lastHw) {
      alertBox.replaceChildren(errorPanel(errors.join(" · ")));
      return;
    }
    alertBox.replaceChildren(errors.length ? h("div", { class: "notice", text: errors.join(" · ") }) : "");
    stamp.textContent = `aktualizacja ${new Date().toLocaleTimeString("pl-PL")}`;
    const status = lastStatus || {};
    const hw = lastHw || {};
    const cpu = hw.cpu || status.cpu || {};
    const mem = hw.memory || status.memory || {};
    const gpus = asList(hw.gpus ?? status.gpus);
    const battery = hw.battery || status.battery || {};
    const net = hw.network || status.network || {};
    const tailscale = net.tailscale || status.tailscale || {};
    const powerInfo = status.power || status.energy || {};
    const cpuUsage = pick(cpu, ["usage_percent", "usage"], pick(status, ["cpu_usage", "cpu_percent"], null));
    const memUsed = toNum(pick(mem, ["used_mb", "used"], 0));
    const memTotal = toNum(pick(mem, ["total_mb", "total"], 0));
    const memPct = memTotal > 0 ? (memUsed / memTotal) * 100 : pick(status, ["memory_percent", "mem_percent"], null);
    if (cpuUsage !== null && cpuUsage !== undefined) pushHistory("cpu", cpuUsage);
    if (memPct !== null && memPct !== undefined) pushHistory("ram", memPct);

    /* system */
    cards.system.body.replaceChildren(
      statLine("Host", pick(hw, ["hostname"], pick(status, ["hostname", "host"], "—"))),
      statLine("System", pick(hw, ["os"], pick(status, ["os", "platform"], "—"))),
      statLine("Kernel", pick(hw, ["kernel"], "—")),
      statLine("Uptime", pick(hw, ["uptime_secs"], status.uptime_secs) !== undefined ? fmtDuration(pick(hw, ["uptime_secs"], status.uptime_secs)) : "—"),
      statLine("Wersja", pick(status, ["version", "app_version", "build.version"], "—")),
      statLine("Tryb", statusBadge(pick(status, ["compute_mode", "ai.compute_mode"], pick(hw, ["compute_mode"], "—")))));

    /* active model */
    const modelRaw = pick(status, ["active_model", "model", "ai.active_model", "ai.model", "default_model"], null);
    const modelName = modelRaw && typeof modelRaw === "object" ? pick(modelRaw, ["name", "id", "model"], "—") : (modelRaw || "—");
    const backend = modelRaw && typeof modelRaw === "object" ? pick(modelRaw, ["backend"], "") : pick(status, ["active_backend", "backend", "ai.default_backend", "ai.backend"], "");
    const loaded = modelRaw && typeof modelRaw === "object" ? pick(modelRaw, ["loaded", "active"], true) : Boolean(modelRaw);
    cards.model.body.replaceChildren(
      h("div", { class: "row between" }, h("div", { class: "metric blue", style: { fontSize: "1.15rem" }, text: modelName }), statusBadge(loaded ? "active" : "brak")),
      statLine("Backend", backend || "—"),
      statLine("Tryb obliczeń", pick(status, ["compute_mode", "ai.compute_mode"], "—")),
      statLine("Kontekst", pick(status, ["context_tokens", "ai.context_tokens"], "—")),
      ...(modelName === "-" ? [h("p", { class: "muted small", text: "Brak aktywnego modelu. Zaimportuj model lub ustaw go w Models." })] : []));

    /* cpu */
    const cores = pick(cpu, ["logical_cores", "cores"], null);
    const phys = pick(cpu, ["physical_cores"], null);
    const cpuTemp = pick(cpu, ["temperature_c", "temp_c"], null);
    const cpuCanvas = h("canvas", { class: "chart", dataset: { history: "cpu", color: "#5ad1a5" } });
    cards.cpu.body.replaceChildren(
      h("div", { class: "row between" },
        h("div", { class: "metric mint" }, cpuUsage === null || cpuUsage === undefined ? "—" : `${fmtNum(cpuUsage, 1)}%`),
        h("span", { class: "muted tiny", text: pick(cpu, ["model"], "") })),
      meter(cpuUsage ?? 0),
      statLine("Rdzenie", phys && cores ? `${phys} / ${cores} wątków` : cores ? `${cores} wątków` : "—"),
      statLine("Taktowanie", pick(cpu, ["frequency_mhz"], null) ? `${fmtNum(pick(cpu, ["frequency_mhz"]))} MHz` : "—"),
      statLine("Temperatura", cpuTemp !== null && cpuTemp !== undefined ? `${fmtNum(cpuTemp, 1)} °C` : "—"),
      cpuCanvas);
    drawChart(cpuCanvas, history.cpu, { color: "#5ad1a5" });

    /* ram */
    const ramCanvas = h("canvas", { class: "chart", dataset: { history: "ram", color: "#7aa2ff" } });
    cards.ram.body.replaceChildren(
      h("div", { class: "row between" },
        h("div", { class: "metric blue" }, memPct === null || memPct === undefined ? "—" : `${fmtNum(memPct, 1)}%`),
        h("span", { class: "muted tiny mono", text: memTotal ? `${fmtMB(memUsed)} / ${fmtMB(memTotal)}` : "" })),
      meter(memPct ?? 0),
      statLine("Wolne", memTotal ? fmtMB(pick(mem, ["available_mb", "available"], Math.max(0, memTotal - memUsed))) : "—"),
      statLine("Swap", pick(mem, ["swap_total_mb"], 0) ? `${fmtMB(pick(mem, ["swap_used_mb"], 0))} / ${fmtMB(pick(mem, ["swap_total_mb"], 0))}` : "brak"),
      ramCanvas);
    drawChart(ramCanvas, history.ram, { color: "#7aa2ff" });

    /* gpu */
    if (!gpus.length) {
      cards.gpu.body.replaceChildren(
        h("div", { class: "metric muted", text: "—" }),
        h("p", { class: "muted small", text: "Nie wykryto GPU albo backend nie zwrócił danych. Sprawdź sterowniki w sekcji GPU." }));
    } else {
      cards.gpu.body.replaceChildren(...gpus.map((gpu) => {
        const total = toNum(gpu.vram_total_mb);
        const used = toNum(gpu.vram_used_mb);
        const pct = total > 0 ? (used / total) * 100 : 0;
        return h("div", { style: { marginBottom: "10px" } },
          h("div", { class: "row between" },
            h("strong", { style: { fontSize: ".85rem" }, text: gpu.name || `GPU ${gpu.index ?? 0}` }),
            statusBadge(gpu.vendor || "gpu")),
          statLine("VRAM", total ? `${fmtMB(used)} / ${fmtMB(total)}` : "—"),
          meter(pct, pct > 92 ? "bad" : pct > 80 ? "warn" : ""),
          statLine("Użycie", gpu.utilisation_percent !== undefined ? `${fmtNum(gpu.utilisation_percent, 1)}%` : "—"),
          statLine("Temperatura", gpu.temperature_c !== undefined && gpu.temperature_c !== null ? `${fmtNum(gpu.temperature_c, 1)} °C` : "—"),
          statLine("Backendy", asList(gpu.compute_backends).join(", ") || "brak"));
      }));
    }

    /* temps */
    const gpuTemps = gpus.map((g) => toNum(g.temperature_c, NaN)).filter(Number.isFinite);
    const maxTemp = Math.max(...[toNum(cpuTemp, 0), ...gpuTemps, toNum(battery.temperature_c, 0)]);
    cards.temps.body.replaceChildren(
      h("div", { class: `metric ${maxTemp >= 85 ? "bad" : maxTemp >= 70 ? "warn" : "mint"}` }, maxTemp ? `${fmtNum(maxTemp, 1)} °C` : "—", h("small", { text: "max" })),
      statLine("CPU", cpuTemp !== null && cpuTemp !== undefined ? `${fmtNum(cpuTemp, 1)} °C` : "—"),
      ...gpus.map((g) => statLine(`GPU ${g.index ?? ""}`, g.temperature_c !== null && g.temperature_c !== undefined ? `${fmtNum(g.temperature_c, 1)} °C` : "—")),
      statLine("Bateria", battery.temperature_c !== null && battery.temperature_c !== undefined ? `${fmtNum(battery.temperature_c, 1)} °C` : "—"),
      ...(maxTemp >= 85 ? [h("div", { class: "notice", text: "Wysoka temperatura. Sprawdź chłodzenie lub ogranicz obciążenie." })] : []));

    /* power */
    const profile = pick(powerInfo, ["profile", "power_profile", "mode"], pick(status, ["power_profile"], "—"));
    if (battery.present) {
      const pct = toNum(battery.percent, 0);
      pushHistory("battery", pct);
      cards.power.body.replaceChildren(
        h("div", { class: "row between" },
          h("div", { class: `metric ${pct < 15 ? "bad" : pct < 30 ? "warn" : "mint"}`, text: `${fmtNum(pct)}%` }),
          badge(battery.charging ? "ładowanie" : "bateria", battery.charging ? "mint" : "warn")),
        meter(pct, pct < 15 ? "bad" : pct < 30 ? "warn" : ""),
        statLine("Profil", profile),
        statLine("Do rozładowania", battery.time_to_empty_min ? `${fmtNum(battery.time_to_empty_min)} min` : "—"),
        statLine("Pobór", battery.power_draw_w !== undefined && battery.power_draw_w !== null ? `${fmtNum(battery.power_draw_w, 1)} W` : "—"));
    } else {
      cards.power.body.replaceChildren(
        h("div", { class: "metric blue", text: "AC" }),
        statLine("Bateria", "brak (desktop)"),
        statLine("Profil", profile),
        statLine("Progi", powerInfo.thresholds ? `N${powerInfo.thresholds.normal_percent ?? "—"} / S${powerInfo.thresholds.saver_percent ?? "—"} / C${powerInfo.thresholds.critical_percent ?? "—"}` : "—"));
    }

    /* agents */
    const agentInfo = normalizeAgentCounts(status);
    cards.agents.body.replaceChildren(
      h("div", { class: "row between" },
        h("div", { class: "metric mint" }, `${agentInfo.active}`, h("small", { text: `/ ${agentInfo.total || "—"} aktywnych` })),
        statusBadge(agentInfo.active > 0 ? "running" : "idle")),
      agentInfo.list.length
        ? h("div", { class: "col", style: { gap: "4px", marginTop: "6px" } }, agentInfo.list.slice(0, 4).map((a) => statLine(a.name || a.id || "agent", statusBadge(a.status || "idle"))))
        : h("p", { class: "muted small", text: "Brak aktywnych agentów. Skonfiguruj role w Agents." }));

    /* jobs */
    const jobs = normalizeJobs(status);
    const currentJobText = jobs.current_task
      ? oneLine(`${jobs.current_task}${jobs.current_backend ? ` [${String(jobs.current_backend).toUpperCase()}]` : ""}`, 46)
      : "brak";
    cards.jobs.body.replaceChildren(
      h("div", { class: "row" },
        h("div", { class: "metric blue" }, String(jobs.running), h("small", { text: "w running" })),
        h("div", { class: "metric warn" }, String(jobs.queued), h("small", { text: "w kolejce" }))),
      statLine("Aktualne zadanie", currentJobText),
      statLine("Zakończone", String(jobs.done)),
      statLine("Błędy / anulowane", String(jobs.failed)),
      jobs.list.length ? statLine("Ostatni", oneLine(jobs.list[0].kind || jobs.list[0].id || "—", 34)) : h("p", { class: "muted small", text: "Kolejka jest pusta." }));

    /* api */
    const apiInfo = status.api || status.server || {};
    const port = pick(apiInfo, ["port"], location.port || (location.protocol === "https:" ? "443" : "80"));
    const bind = pick(apiInfo, ["bind", "host"], location.hostname);
    cards.api.body.replaceChildren(
      h("div", { class: "row between" }, h("div", { class: "metric mint", text: "v1" }), statusBadge("online", "mint")),
      statLine("Bind", `${bind}:${port}`),
      statLine("Żądania", apiInfo.requests !== undefined ? fmtNum(apiInfo.requests) : "—"),
      statLine("Uptime", apiInfo.uptime_secs !== undefined ? fmtDuration(apiInfo.uptime_secs) : "—"),
      statLine("OpenAPI", h("a", { href: "/openapi.json", target: "_blank", rel: "noopener", text: "/openapi.json" })));

    /* tailscale */
    cards.tailscale.body.replaceChildren(
      h("div", { class: "row between" }, h("div", { class: "metric blue", text: tailscale.installed ? (tailscale.running ? "up" : "off") : "—" }), statusBadge(tailscale.running ? "running" : tailscale.installed ? "stopped" : "brak")),
      statLine("IP", tailscale.ipv4 || tailscale.ip || "—"),
      statLine("Host", tailscale.hostname || "—"),
      statLine("Tailnet", tailscale.tailnet || "—"),
      tailscale.detail ? h("p", { class: "muted small", text: tailscale.detail }) : null);

    /* tools */
    const toolsRaw = status.tools;
    const toolCount = Array.isArray(toolsRaw) ? toolsRaw.length : toNum(pick(toolsRaw, ["count", "total"], 0));
    const toolEnabled = Array.isArray(toolsRaw) ? toolsRaw.filter((t) => t.enabled !== false).length : pick(toolsRaw, ["enabled"], null);
    cards.tools.body.replaceChildren(
      h("div", { class: "metric blue" }, toolCount ? String(toolCount) : "—", h("small", { text: "narzędzi" })),
      statLine("Włączone", toolEnabled === true ? "tak" : toolEnabled === false ? "nie" : String(toolEnabled ?? "—")),
      statLine("Sandbox", pick(toolsRaw, ["sandbox_mode"], "—")),
      h("p", { class: "muted small", text: "Katalog narzędzi, profile instalacji i historia wywołań." }));
  }

  refreshBtn.addEventListener("click", () => refresh(true));
  onEvent((ev) => {
    if (["job_progress", "agent_finished", "power_profile_changed", "tool_finished", "model_loaded", "model_unloaded"].includes(ev.type)) refresh();
  });
  every(5000, () => refresh(false), true);
}

/* -------------------------------------------------------------------- chat */
function normalizeMessages(data) {
  return asList(data, "messages", "history").map((m) => ({
    role: String(m.role || "assistant"),
    content: typeof m.content === "string" ? m.content : (Array.isArray(m.content) ? m.content.map((c) => c.text || "").join("") : String(m.content ?? "")),
    images: asList(m, "images").map((i) => (typeof i === "string" ? i : i.url || i.data || "")).filter(Boolean),
    tool_calls: m.tool_calls || null,
    created_at: m.created_at,
  }));
}
async function viewChat(view, ctx) {
  const chat = {
    sessions: [], activeId: null, messages: [], models: [], agents: [],
    attachments: [], controller: null, streaming: false, tools: [], session: null,
  };
  let storageModel = localStorage.getItem("komaros.model") || "";
  let storageAgent = localStorage.getItem("komaros.agent") || "";

  const sessionList = h("div", { class: "chat-side-list" });
  const sessionSide = h("aside", { class: "chat-side" },
    h("div", { class: "chat-side-head" },
      h("strong", { class: "grow small", text: "Sesje" }),
      h("button", { class: "btn btn-sm btn-primary", type: "button", text: "Nowa", title: "Nowa sesja" })),
    sessionList);
  const newBtn = sessionSide.querySelector("button");

  const modelSelect = h("select", { "aria-label": "Model" });
  const agentSelect = h("select", { "aria-label": "Agent" });
  const sessionLabel = h("span", { class: "muted tiny mono grow", text: "—" });
  const exportBtn = h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Eksport .md" });

  const chatHead = h("div", { class: "chat-head" },
    sessionLabel, h("span", { class: "grow" }),
    modelSelect, agentSelect, exportBtn);

  const log = h("div", { class: "chat-log", "aria-live": "polite" });
  const toolsLog = h("div", { class: "tools-log" });
  const toolsPanel = h("aside", { class: "chat-tools" },
    h("div", { class: "chat-tools-head" },
      h("strong", { class: "grow small", text: "Narzędzia" }),
      h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Wyczyść" })),
    toolsLog);
  toolsPanel.querySelector("button").addEventListener("click", () => { chat.tools = []; renderTools(); });

  const attachStrip = h("div", { class: "attach-strip" });
  const textArea = h("textarea", { placeholder: "Napisz wiadomość… (Enter = wyślij, Shift+Enter = nowa linia)", rows: "2", "aria-label": "Wiadomość" });
  const fileInput = h("input", { type: "file", accept: "image/*", multiple: true });
  const attachBtn = h("label", { class: "btn btn-ghost file-btn", title: "Załącz obraz" }, "Obraz", fileInput);
  const sendBtn = h("button", { class: "btn btn-primary", type: "button", text: "Wyślij" });
  const stopBtn = h("button", { class: "btn btn-danger", type: "button", text: "Stop", hidden: true });
  const compose = h("div", { class: "chat-compose" },
    attachStrip,
    textArea,
    h("div", { class: "compose-row" }, attachBtn, h("span", { class: "muted tiny grow", text: "Wklej obraz Ctrl+V lub przeciągnij plik." }), stopBtn, sendBtn));
  const chatMain = h("section", { class: "chat-main" }, chatHead, log, compose);
  const layout = h("div", { class: "chat-layout" }, sessionSide, chatMain, toolsPanel);
  view.replaceChildren(pageHead("Chat", "Rozmowa z lokalnym modelem, streaming i wywołania narzędzi.", null), layout);

  onCleanup(() => {
    if (chat.controller) { try { chat.controller.abort(); } catch { /* ignore */ } }
  });

  function selectedModel() { return modelSelect.value || storageModel || ""; }
  function selectedAgent() { return agentSelect.value || storageAgent || ""; }
  function currentSession() { return chat.sessions.find((s) => s.id === chat.activeId) || null; }

  function renderSessions() {
    sessionList.replaceChildren();
    if (!chat.sessions.length) {
      sessionList.append(emptyState("Brak sesji", "Utwórz nową sesję lub sprawdź, czy backend udostępnia /api/sessions."));
      return;
    }
    for (const session of chat.sessions) {
      const item = h("button", { class: `session-item ${session.id === chat.activeId ? "active" : ""}`, type: "button" },
        h("strong", { text: session.title || "Bez tytułu" }),
        h("small", { text: `${session.model || "model?"} · ${fmtDate(session.updated_at || session.created_at)}` }));
      item.addEventListener("click", () => selectSession(session.id));
      sessionList.append(item);
    }
  }
  function renderTools() {
    toolsLog.replaceChildren();
    if (!chat.tools.length) {
      toolsLog.append(h("p", { class: "muted small", text: "Brak wywołań narzędzi w tej rozmowie. Model może wywoływać narzędzia, jeśli backend to wspiera." }));
      return;
    }
    chat.tools.forEach((tool) => {
      const box = h("div", { class: "tool-call" },
        h("div", { class: "name", text: tool.name || "tool" }),
        tool.arguments ? h("pre", { text: pretty(tool.arguments) }) : null,
        tool.result !== null && tool.result !== undefined ? h("pre", { text: `→ ${pretty(tool.result)}` }) : null);
      toolsLog.append(box);
    });
  }
  function scrollLog() { log.scrollTop = log.scrollHeight; }

  function imagesNode(images) {
    if (!images || !images.length) return null;
    const wrap = h("div", { class: "attachments" });
    for (const src of images) {
      const img = h("img", { alt: "Załącznik", src: String(src) });
      wrap.append(img);
    }
    return wrap;
  }
  function messageNode(msg, streaming = false) {
    const isUser = msg.role === "user";
    const bubble = h("div", { class: "bubble" });
    bubble.textContent = msg.content || (streaming ? "" : "—");
    return h("div", { class: `msg ${isUser ? "user" : "assistant"} ${streaming ? "streaming" : ""}` },
      h("span", { class: "who", text: isUser ? (state.user?.username || "ty") : (msg.name || selectedAgent() || "assistant") }),
      bubble, imagesNode(msg.images));
  }
  function renderMessages() {
    log.replaceChildren();
    if (!chat.messages.length) {
      log.append(h("div", { class: "chat-empty" },
        h("strong", { text: chat.activeId ? "Pusta rozmowa" : "Wybierz sesję lub utwórz nową" }),
        h("p", { class: "small", text: "Model odpowiada lokalnie. Obrazy możesz wkleić do pola wiadomości." }),
        !chat.sessions.length ? h("p", { class: "small muted", text: "Brak sesji — kliknij „Nowa”." }) : null));
      return;
    }
    for (const msg of chat.messages) log.append(messageNode(msg));
    scrollLog();
  }
  function renderAttachments() {
    attachStrip.replaceChildren();
    chat.attachments.forEach((att, index) => {
      const thumb = h("div", { class: "attach-thumb" },
        h("img", { src: att.dataUrl, alt: att.name || "obraz" }),
        h("button", { type: "button", "aria-label": "Usuń załącznik", text: "✕" }));
      thumb.querySelector("button").addEventListener("click", () => { chat.attachments.splice(index, 1); renderAttachments(); });
      attachStrip.append(thumb);
    });
  }

  function fillSelects() {
    modelSelect.replaceChildren();
    if (!chat.models.length) {
      modelSelect.append(h("option", { value: "", text: "Brak modeli" }));
    } else {
      for (const model of chat.models) {
        const name = model.name || model.id;
        modelSelect.append(h("option", { value: name, text: `${name}${model.backend ? ` · ${model.backend}` : ""}` }));
      }
      if (storageModel && chat.models.some((m) => (m.name || m.id) === storageModel)) modelSelect.value = storageModel;
      else modelSelect.value = chat.models[0].name || chat.models[0].id;
    }
    agentSelect.replaceChildren(h("option", { value: "", text: "bez agenta" }));
    for (const agent of chat.agents) {
      const name = agent.name || agent.id;
      agentSelect.append(h("option", { value: name, text: `${name}${agent.role ? ` · ${agent.role}` : ""}` }));
    }
    if (storageAgent && chat.agents.some((a) => (a.name || a.id) === storageAgent)) agentSelect.value = storageAgent;
    else if (chat.agents.length) agentSelect.value = chat.agents[0].name || chat.agents[0].id;
  }
  modelSelect.addEventListener("change", () => { storageModel = modelSelect.value; localStorage.setItem("komaros.model", storageModel); });
  agentSelect.addEventListener("change", () => { storageAgent = agentSelect.value; localStorage.setItem("komaros.agent", storageAgent); });

  async function loadSessions() {
    try {
      const data = await api.get("/api/sessions");
      chat.sessions = asList(data, "sessions");
      if (!chat.activeId && chat.sessions.length) chat.activeId = chat.sessions[0].id;
      renderSessions();
      if (chat.activeId) await selectSession(chat.activeId, true);
    } catch (err) {
      sessionList.replaceChildren(errorPanel(err), h("p", { class: "muted small", text: "Czat może działać bez zapisu sesji — wyślij wiadomość bezpośrednio." }));
    }
  }

  async function selectSession(id, force = false) {
    if (chat.streaming) { toast("Najpierw zatrzymaj generowanie.", "error"); return; }
    if (!force && id === chat.activeId) return;
    chat.activeId = id;
    const session = currentSession();
    chat.session = session;
    if (session) {
      sessionLabel.textContent = `${session.title || "Sesja"} · ${session.model || "model?"} · ${session.agent || "bez agenta"}`;
      if (session.model && chat.models.some((m) => (m.name || m.id) === session.model)) { modelSelect.value = session.model; storageModel = session.model; }
      if (session.agent && chat.agents.some((a) => (a.name || a.id) === session.agent)) { agentSelect.value = session.agent; storageAgent = session.agent; }
    }
    renderSessions();
    log.replaceChildren(h("div", { class: "loading", text: "Wczytywanie wiadomości" }));
    try {
      const data = await api.get(`/api/sessions/${encodeURIComponent(id)}/messages`);
      chat.messages = normalizeMessages(data);
      chat.tools = [];
      for (const msg of chat.messages) {
        if (Array.isArray(msg.tool_calls)) for (const tc of msg.tool_calls) chat.tools.push({ name: tc.function?.name || tc.name || "tool", arguments: tc.function?.arguments || tc.arguments || "", result: tc.result ?? null });
      }
      renderTools();
      renderMessages();
    } catch (err) {
      chat.messages = [];
      log.replaceChildren(errorPanel(err));
    }
  }

  async function createSession() {
    if (chat.streaming) { toast("Najpierw zatrzymaj generowanie.", "error"); return; }
    newBtn.disabled = true;
    try {
      const title = `Rozmowa ${new Date().toLocaleString("pl-PL", { hour: "2-digit", minute: "2-digit", day: "2-digit", month: "2-digit" })}`;
      const data = await api.post("/api/sessions", { title, model: selectedModel(), agent: selectedAgent() });
      const session = firstValue(data, "session", "data") || data;
      chat.sessions.unshift(session);
      chat.activeId = session.id;
      chat.messages = [];
      chat.tools = [];
      chat.session = session;
      sessionLabel.textContent = `${session.title || title} · ${session.model || selectedModel() || "model?"}`;
      renderSessions(); renderMessages(); renderTools(); renderAttachments();
      toast("Utworzono sesję", "ok");
      await loadSessions();
    } catch (err) {
      toast(`Nie udało się utworzyć sesji: ${errorMessage(err)}`, "error");
    } finally { newBtn.disabled = false; }
  }
  newBtn.addEventListener("click", createSession);

  async function addFiles(files) {
    const list = Array.from(files || []).filter((f) => String(f.type || "").startsWith("image/"));
    if (!list.length) { toast("Wybierz pliki obrazów.", "error"); return; }
    for (const file of list) {
      if (chat.attachments.length >= 4) { toast("Maksymalnie 4 obrazy w wiadomości.", "error"); break; }
      if (file.size > 8 * 1024 * 1024) { toast(`Plik ${file.name} jest większy niż 8 MB.`, "error"); continue; }
      try {
        const dataUrl = await fileToDataUrl(file);
        chat.attachments.push({ name: file.name || "obraz", dataUrl });
      } catch (err) { toast(errorMessage(err), "error"); }
    }
    renderAttachments();
  }
  fileInput.addEventListener("change", () => { addFiles(fileInput.files); fileInput.value = ""; });
  textArea.addEventListener("paste", (ev) => {
    const items = Array.from(ev.clipboardData?.items || []);
    const images = items.filter((it) => it.type.startsWith("image/")).map((it) => it.getAsFile()).filter(Boolean);
    if (images.length) { ev.preventDefault(); addFiles(images); }
  });
  chatMain.addEventListener("dragover", (ev) => { ev.preventDefault(); });
  chatMain.addEventListener("drop", (ev) => {
    ev.preventDefault();
    if (ev.dataTransfer?.files?.length) addFiles(ev.dataTransfer.files);
  });

  function appendLiveMessage(role, content, images = []) {
    const msg = { role, content, images };
    chat.messages.push(msg);
    log.append(messageNode(msg));
    scrollLog();
    return msg;
  }

  function buildPayload() {
    return {
      model: selectedModel(),
      agent: selectedAgent() || undefined,
      session_id: chat.activeId || undefined,
      messages: chat.messages.map((m) => ({ role: m.role, content: m.content, ...(m.images && m.images.length ? { images: m.images } : {}) })),
    };
  }

  async function sendMessage() {
    if (chat.streaming) return;
    const text = textArea.value.trim();
    if (!text && !chat.attachments.length) return;
    if (!chat.activeId) await createSession();
    if (!selectedModel()) { toast("Brak modelu. Zaimportuj i aktywuj model w Models.", "error"); return; }
    const images = chat.attachments.map((a) => a.dataUrl);
    textArea.value = "";
    chat.attachments = [];
    renderAttachments();
    appendLiveMessage("user", text, images);
    const payload = buildPayload();
    const assistant = appendLiveMessage("assistant", "", []);
    const liveNode = log.lastElementChild;
    const liveBubble = liveNode.querySelector(".bubble");
    const liveWho = liveNode.querySelector(".who");
    liveNode.classList.add("streaming");
    liveWho.textContent = selectedAgent() || "assistant";
    chat.controller = new AbortController();
    chat.streaming = true;
    chat.tools = [];
    renderTools();
    stopBtn.hidden = false;
    sendBtn.disabled = true;

    try {
      const result = await streamChat(payload, {
        signal: chat.controller.signal,
        onDelta: (_piece, full) => { liveBubble.textContent = full; scrollLog(); },
        onToolCall: (tool) => { chat.tools.push(tool); toolRendered += 1; renderTools(); },
        onToolResult: (tool) => {
          const existing = chat.tools.find((t) => t.name === tool.name && t.result === null);
          if (existing) existing.result = tool.result; else chat.tools.push(tool);
          renderTools();
        },
      });
      if (result.content) liveBubble.textContent = result.content;
      if (!result.content && !chat.tools.length) liveBubble.textContent = "(pusta odpowiedź modelu)";
      if (!result.content && chat.tools.length) liveBubble.textContent = "(model wywołał narzędzia — wynik w panelu Narzędzia)";
      assistant.content = result.content || liveBubble.textContent || "";
      assistant.tool_calls = result.toolCalls || null;
      liveNode.classList.remove("streaming");
      const session = currentSession();
      if (session) { session.message_count = toNum(session.message_count) + 2; session.updated_at = new Date().toISOString(); renderSessions(); }
      scrollLog();
    } catch (err) {
      liveNode.classList.remove("streaming");
      if (err instanceof ApiError && (err.code === "aborted" || err.name === "AbortError")) {
        assistant.content = liveBubble.textContent || "(anulowano)";
        if (!liveBubble.textContent) liveBubble.textContent = "(anulowano)";
        toast("Generowanie anulowane", "info");
      } else {
        const msg = errorMessage(err);
        assistant.content = liveBubble.textContent || "";
        liveBubble.textContent = liveBubble.textContent || "(błąd)";
        liveNode.querySelector(".bubble").after(errorPanel(err));
        toast(`Błąd czatu: ${msg}`, "error");
      }
    } finally {
      chat.streaming = false;
      chat.controller = null;
      stopBtn.hidden = true;
      sendBtn.disabled = false;
      textArea.focus();
    }
  }
  sendBtn.addEventListener("click", sendMessage);
  stopBtn.addEventListener("click", () => { if (chat.controller) chat.controller.abort(); });
  textArea.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter" && !ev.shiftKey && !ev.isComposing) { ev.preventDefault(); sendMessage(); }
  });
  exportBtn.addEventListener("click", () => {
    if (!chat.messages.length) { toast("Brak wiadomości do eksportu.", "error"); return; }
    const session = currentSession();
    const lines = [`# ${session?.title || "Rozmowa KomarOS"}`, "", `Model: ${selectedModel() || "—"} · Agent: ${selectedAgent() || "—"} · ${fmtDate(new Date())}`, ""];
    for (const msg of chat.messages) {
      lines.push(`## ${msg.role === "user" ? "Użytkownik" : "Asystent"}`, "", msg.content || "", "");
      if (msg.images?.length) lines.push(`_Załączniki: ${msg.images.length}_`, "");
      if (Array.isArray(msg.tool_calls)) {
        for (const tc of msg.tool_calls) lines.push("```tool", tc.function?.name || tc.name || "tool", pretty(tc.function?.arguments || tc.arguments || ""), "```", "");
      }
    }
    if (chat.tools.length) {
      lines.push("## Wywołania narzędzi", "");
      for (const tool of chat.tools) lines.push(`### ${tool.name}`, "```json", pretty(tool.arguments), "```", "Wynik:", "```", pretty(tool.result), "```", "");
    }
    const slug = (session?.title || "rozmowa").toLowerCase().replace(/[^a-z0-9ąćęłńóśźż]+/gi, "-").replace(/^-|-$/g, "");
    downloadText(`${slug || "rozmowa"}.md`, lines.join("\n"), "text/markdown;charset=utf-8");
  });

  renderTools();
  renderMessages();
  const [modelsRes, agentsRes] = await Promise.allSettled([api.get("/api/models"), api.get("/v1/agents")]);
  if (!ctx.alive()) return;
  if (modelsRes.status === "fulfilled") chat.models = asList(modelsRes.value, "models");
  if (agentsRes.status === "fulfilled") chat.agents = asList(agentsRes.value, "agents", "list");
  fillSelects();
  await loadSessions();
}

/* ------------------------------------------------------------------ models */
function normalizeModels(data) {
  return asList(data, "models").map((m) => ({
    ...m,
    name: String(m.name || m.id || "?"),
    capabilities: asList(m, "capabilities"),
  }));
}
async function viewModels(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const tableBox = h("div", {});
  const profilesBox = h("div", {});
  const importPath = h("input", { type: "text", placeholder: "np. /home/user/models/qwen.gguf", spellcheck: "false" });
  const pullName = h("input", { type: "text", placeholder: "np. llama3.1:8b" });
  const importBtn = h("button", { class: "btn btn-blue", type: "button", text: "Importuj" });
  const pullBtn = h("button", { class: "btn", type: "button", text: "Pull Ollama" });
  let models = [];

  view.replaceChildren(
    pageHead("Models", "Modele lokalne i backendowe: import, weryfikacja, ładowanie i aktywacja.", null),
    errorBox,
    h("div", { class: "grid wide" },
      card("Import modelu", h("div", { class: "col" },
        h("p", { class: "muted small", text: "Zaimportuj plik GGUF/safetensors z lokalnej ścieżki." }),
        field("Ścieżka modelu", importPath),
        h("div", { class: "form-actions" }, importBtn)), { class: "hover" }),
      card("Pobierz z Ollama", h("div", { class: "col" },
        h("p", { class: "muted small", text: "Zdalny pull trafi do kolejki jako job. Wymaga działającego backendu Ollama." }),
        field("Nazwa modelu", pullName),
        h("div", { class: "form-actions" }, pullBtn)), { class: "hover" })),
    resultBox,
    sectionTitle("Zarejestrowane modele"),
    tableBox,
    sectionTitle("Profile modeli"),
    profilesBox);

  const reload = async () => {
    tableBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie modeli" }));
    try {
      const data = await api.get("/api/models");
      models = normalizeModels(data);
      errorBox.replaceChildren();
      renderTable();
    } catch (err) {
      tableBox.replaceChildren(errorPanel(err));
    }
    try {
      const profiles = await api.get("/api/models/profiles");
      renderProfiles(asList(profiles, "profiles"));
    } catch (err) {
      profilesBox.replaceChildren(errorPanel(err));
    }
  };
  const renderProfiles = (profiles) => {
    if (!profiles.length) { profilesBox.replaceChildren(emptyState("Brak profili", "GET /api/models/profiles nie zwróciło profili.")); return; }
    profilesBox.replaceChildren(h("div", { class: "grid" }, profiles.map((p) => card(p.label || p.name || p.id, h("div", { class: "col" },
      h("p", { class: "muted small", text: p.description || p.behaviour || "" }),
      statLine("Model", p.model || "—"),
      statLine("Backend", p.backend || "—"),
      statLine("Temperatura", p.temperature ?? "—"),
      statLine("Max tokenów", p.max_tokens ?? "—"))))));
  };
  const action = async (btn, path, body, okMsg) => {
    btn.disabled = true;
    resultBox.replaceChildren();
    try {
      const res = await api.post(path, body);
      resultBox.replaceChildren(h("div", { class: "notice ok", text: res?.message || okMsg }));
      await reload();
    } catch (err) {
      resultBox.replaceChildren(errorPanel(err));
    } finally { btn.disabled = false; }
  };
  const renderTable = () => {
    if (!models.length) {
      tableBox.replaceChildren(emptyState("Brak modeli", "Zaimportuj plik GGUF lub pobierz model z Ollama. Na CLI: komaros models list."));
      return;
    }
    const rows = models.map((m) => {
      const name = m.name;
      const verify = h("button", { class: "btn btn-sm", type: "button", text: "Verify" });
      const load = h("button", { class: "btn btn-sm btn-ghost", type: "button", text: m.loaded ? "Unload" : "Load" });
      const activate = h("button", { class: "btn btn-sm btn-blue", type: "button", text: m.active ? "Aktywny" : "Aktywuj", disabled: !!m.active });
      verify.addEventListener("click", () => action(verify, `/api/models/${encodeURIComponent(name)}/verify`, {}, "Model zweryfikowany."));
      load.addEventListener("click", () => action(load, `/api/models/${encodeURIComponent(name)}/${m.loaded ? "unload" : "load"}`, {}, m.loaded ? "Model wyładowany." : "Model załadowany."));
      activate.addEventListener("click", () => action(activate, "/api/models/activate", { name, model: name }, "Model ustawiony jako aktywny."));
      return [
        h("div", { class: "col", style: { gap: "2px" } },
          h("strong", { text: name }),
          h("span", { class: "muted tiny", text: oneLine(m.path || m.source || m.id || "", 54) })),
        m.backend || "—",
        m.format || "—",
        { text: m.size_bytes ? fmtSizeBytes(m.size_bytes) : "—", class: "num" },
        m.quant || "—",
        { text: m.context ? fmtNum(m.context) : "—", class: "num" },
        m.license || "—",
        { text: m.ram_mb ? fmtMB(m.ram_mb) : "—", class: "num" },
        { text: m.vram_mb ? fmtMB(m.vram_mb) : "—", class: "num" },
        h("div", { class: "chips" }, (m.capabilities || []).map((c) => badge(c)), m.verified ? badge("verified", "mint") : badge("unverified", "warn")),
        h("div", { class: "actions" }, verify, load, activate),
      ];
    });
    tableBox.replaceChildren(table([
      "Model", "Backend", "Format", { label: "Rozmiar", num: true }, "Kwantyzacja", { label: "Kontekst", num: true },
      "Licencja", { label: "RAM", num: true }, { label: "VRAM", num: true }, "Capabilities", "Akcje",
    ], rows));
  };

  importBtn.addEventListener("click", async () => {
    const path = importPath.value.trim();
    if (!path) { showNotice(resultBox, "Podaj ścieżkę do pliku modelu.", "info"); return; }
    importBtn.disabled = true; resultBox.replaceChildren();
    try {
      const res = await api.post("/api/models/import", { path });
      resultBox.replaceChildren(h("div", { class: "notice ok", text: res?.message || `Zaimportowano: ${res?.model?.name || res?.name || path}` }));
      importPath.value = "";
      await reload();
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { importBtn.disabled = false; }
  });
  pullBtn.addEventListener("click", async () => {
    const name = pullName.value.trim();
    if (!name) { showNotice(resultBox, "Podaj nazwę modelu Ollama.", "info"); return; }
    pullBtn.disabled = true; resultBox.replaceChildren();
    try {
      const res = await api.post("/api/models/pull", { name });
      const job = res?.job && typeof res.job === "object" ? (res.job.id || res.job.job_id) : (res?.job || res?.id || res?.job_id);
      resultBox.replaceChildren(h("div", { class: "notice ok" },
        h("span", { text: `Pull uruchomiony${job ? ` jako job ${job}` : ""}.` }),
        job ? h("a", { href: "#/tasks", text: " Zobacz w Tasks" }) : null));
      pullName.value = "";
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { pullBtn.disabled = false; }
  });

  await reload();
}

/* ------------------------------------------------------------------ agents */
function roleList(data) {
  return asList(data, "roles").map((r) => (typeof r === "string" ? { id: r, name: r } : { ...r, id: r.id || r.name, name: r.name || r.id }));
}
function agentForm(agent, roles, onSubmit, submitLabel) {
  const name = h("input", { type: "text", value: agent?.name || "", required: true, spellcheck: "false" });
  const role = h("input", { type: "text", value: agent?.role || "", list: "agent-role-list", spellcheck: "false" });
  const model = h("input", { type: "text", value: agent?.model || "", placeholder: "nazwa modelu (opcjonalnie)" });
  const tools = h("input", { type: "text", value: Array.isArray(agent?.tools) ? agent.tools.join(", ") : (agent?.tools || ""), placeholder: "tool_a, tool_b" });
  const level = h("select", {}, ["user", "admin", "root"].map((l) => h("option", { value: l, text: l, selected: (agent?.level || "user") === l })));
  const prompt = h("textarea", { rows: "4", spellcheck: "false" }, agent?.system_prompt || "");
  const enabled = h("input", { type: "checkbox", checked: agent?.enabled !== false });
  const error = h("div", {});
  const body = h("div", { class: "col" },
    h("datalist", { id: "agent-role-list" }, roles.map((r) => h("option", { value: r.id }))),
    h("div", { class: "form-grid" },
      field("Nazwa", name), field("Rola", role), field("Model", model), field("Poziom", level),
      field("Narzędzia (CSV)", tools), field("Włączony", h("label", { class: "check" }, enabled, h("span", { text: "Agent aktywny" }))),
      h("div", { class: "full" }, field("System prompt", prompt))),
    error);
  const submit = h("button", { class: "btn btn-primary", type: "button", text: submitLabel || "Zapisz" });
  submit.addEventListener("click", async () => {
    error.replaceChildren();
    if (!name.value.trim()) { error.replaceChildren(errorPanel("Nazwa agenta jest wymagana.")); return; }
    submit.disabled = true;
    try {
      await onSubmit({
        name: name.value.trim(), role: role.value.trim() || "assistant", model: model.value.trim(),
        tools: tools.value.split(",").map((s) => s.trim()).filter(Boolean), level: level.value,
        system_prompt: prompt.value, enabled: enabled.checked,
      });
      close();
    } catch (err) { error.replaceChildren(errorPanel(err)); }
    finally { submit.disabled = false; }
  });
  const close = openModal({ title: agent ? "Edytuj agenta" : "Nowy agent", body, actions: [{ label: "Anuluj", kind: "btn-ghost" }, { label: submitLabel || "Zapisz", kind: "btn-primary", onClick: () => { submit.click(); return false; } }] });
  // Remove the static action that cannot access the form; keep a working footer.
  const actions = $("#modal-root .modal-actions");
  if (actions) {
    actions.replaceChildren(h("button", { class: "btn btn-ghost", type: "button", text: "Anuluj", onclick: close }), submit);
  }
}
async function viewAgents(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const listBox = h("div", {});
  const rolesBox = h("div", {});
  const runTask = h("textarea", { rows: "3", placeholder: "Opisz zadanie dla agenta lub zespołu…" });
  const runAgent = h("select", {});
  const runModel = h("input", { type: "text", placeholder: "model (opcjonalnie)" });
  const teamBox = h("div", { class: "chips" });
  const runBtn = h("button", { class: "btn btn-primary", type: "button", text: "Uruchom zadanie" });
  let agents = [];
  let roles = [];

  view.replaceChildren(
    pageHead("Agents", "Role, konfiguracja agentów i uruchamianie zadań zespołowych.", h("button", { class: "btn btn-primary", type: "button", text: "Nowy agent", id: "agent-add" })),
    errorBox,
    resultBox,
    h("div", { class: "grid wide" },
      card("Uruchom zadanie", h("div", { class: "col" },
        field("Agent", runAgent),
        field("Model", runModel),
        field("Zadanie", runTask),
        h("div", { class: "field" }, h("span", { text: "Zespół (opcjonalnie)" }), teamBox),
        h("div", { class: "form-actions" }, runBtn))),
      card("Role", h("div", { class: "col" }, h("p", { class: "muted small", text: "Role dostępne w API. Używane przy tworzeniu agentów." }), rolesBox))),
    sectionTitle("Agenci"),
    listBox);

  const reload = async () => {
    listBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie agentów" }));
    try {
      const data = await api.get("/api/agents");
      agents = asList(data, "agents", "list");
      errorBox.replaceChildren();
      renderAgents();
    } catch (err) { listBox.replaceChildren(errorPanel(err)); }
    try {
      roles = roleList(await api.get("/api/agents/roles"));
      renderRoles();
    } catch (err) { rolesBox.replaceChildren(errorPanel(err)); }
  };
  const renderRoles = () => {
    rolesBox.replaceChildren();
    if (!roles.length) { rolesBox.append(h("p", { class: "muted small", text: "GET /api/agents/roles nie zwróciło ról." })); return; }
    for (const role of roles) {
      rolesBox.append(h("div", { class: "stat-line" }, h("span", { class: "k", text: role.name || role.id }), h("span", { class: "v", text: oneLine(role.description || role.system_prompt || role.id, 44) })));
    }
  };
  const renderAgents = () => {
    runAgent.replaceChildren(h("option", { value: "", text: "— wybierz agenta —" }));
    teamBox.replaceChildren();
    for (const agent of agents) {
      const name = agent.name || agent.id;
      runAgent.append(h("option", { value: name, text: `${name} · ${agent.role || "?"}` }));
      const label = h("label", { class: "check" }, h("input", { type: "checkbox", value: name }), h("span", { text: name }));
      teamBox.append(label);
    }
    if (!agents.length) {
      listBox.replaceChildren(emptyState("Brak agentów", "Dodaj agenta przyciskiem „Nowy agent”. Domyślne role pobiera /api/agents/roles."));
      return;
    }
    listBox.replaceChildren(h("div", { class: "grid" }, agents.map((agent) => {
      const toggle = h("button", { class: `btn btn-sm ${agent.enabled ? "btn-ghost" : "btn-blue"}`, type: "button", text: agent.enabled ? "Wyłącz" : "Włącz" });
      const edit = h("button", { class: "btn btn-sm", type: "button", text: "Edytuj" });
      toggle.addEventListener("click", async () => {
        toggle.disabled = true;
        try {
          await api.patch(`/api/agents/${encodeURIComponent(agent.id || agent.name)}`, { enabled: !agent.enabled });
          toast(`Agent ${agent.enabled ? "wyłączony" : "włączony"}`, "ok");
          await reload();
        } catch (err) { toast(errorMessage(err), "error"); }
        finally { toggle.disabled = false; }
      });
      edit.addEventListener("click", () => agentForm(agent, roles, async (payload) => {
        await api.patch(`/api/agents/${encodeURIComponent(agent.id || agent.name)}`, payload);
        toast("Agent zapisany", "ok");
        await reload();
      }, "Zapisz zmiany"));
      return card(agent.name || agent.id, h("div", { class: "col" },
        h("div", { class: "row between" }, badge(agent.role || "—", "blue"), statusBadge(agent.enabled ? "enabled" : "disabled")),
        statLine("Model", agent.model || "—"),
        statLine("Poziom", agent.level || "—"),
        statLine("Narzędzia", asList(agent, "tools").join(", ") || "—"),
        h("p", { class: "muted small", text: oneLine(agent.system_prompt || "Brak system promptu.", 140) }),
        h("div", { class: "row end" }, edit, toggle)), { class: "hover" });
    })));
  };
  runBtn.addEventListener("click", async () => {
    const task = runTask.value.trim();
    if (!task) { showNotice(resultBox, "Opisz zadanie przed uruchomieniem.", "info"); return; }
    const team = Array.from(teamBox.querySelectorAll("input:checked")).map((i) => i.value);
    const body = { task };
    const chosenAgents = team.length ? team : (runAgent.value ? [runAgent.value] : []);
    if (chosenAgents.length) body.agents = chosenAgents;
    if (runModel.value.trim()) body.model = runModel.value.trim();
    runBtn.disabled = true; resultBox.replaceChildren();
    try {
      const res = await api.post("/v1/agents/run", body);
      const job = res?.job && typeof res.job === "object" ? (res.job.id || res.job.job_id) : (res?.job || res?.id || res?.job_id);
      resultBox.replaceChildren(h("div", { class: "notice ok" },
        h("span", { text: job ? `Zadanie uruchomione: job ${job}.` : (res?.message || "Zadanie uruchomione.") }),
        h("a", { href: "#/tasks", text: " Zobacz Tasks" })));
      runTask.value = "";
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { runBtn.disabled = false; }
  });
  $("#agent-add").addEventListener("click", () => agentForm(null, roles, async (payload) => {
    await api.post("/api/agents", payload);
    toast("Agent utworzony", "ok");
    await reload();
  }, "Utwórz"));
  await reload();
}

/* ---------------------------------------------------------------- utilities */
function outputNode(data, cls = "out") {
  if (data === null || data === undefined) return h("pre", { class: cls, text: "—" });
  if (typeof data === "string") return h("pre", { class: cls, text: data });
  const text = data.output ?? data.text ?? data.stdout ?? data.stderr ?? data.message ?? data.content;
  if (typeof text === "string") {
    const extra = [];
    if (data.exit_code !== undefined) extra.push(`exit_code=${data.exit_code}`);
    if (data.duration_ms !== undefined) extra.push(`czas=${data.duration_ms} ms`);
    return h("div", { class: "col" },
      extra.length ? h("div", { class: "chips" }, extra.map((x) => badge(x, data.exit_code ? "bad" : "mint"))) : null,
      h("pre", { class: cls, text }));
  }
  return h("pre", { class: cls, text: pretty(data) });
}
async function postFirst(paths, body, opts = {}) {
  let lastErr = null;
  for (const path of paths) {
    try { return await api.post(path, body, opts); }
    catch (err) {
      lastErr = err;
      if (!(err instanceof ApiError) || ![404, 405, 501].includes(err.status)) throw err;
    }
  }
  throw lastErr;
}
function fileBase(path) { return String(path || "").split(/[\\/]/).pop() || ""; }
function lineDiff(original, updated) {
  const a = String(original || "").split(/\r?\n/);
  const b = String(updated || "").split(/\r?\n/);
  if (a.length > 400 || b.length > 400) {
    return [...a.slice(0, 200).map((text) => ({ type: "ctx", text })), { type: "ctx", text: "… diff skrócony (plik > 400 linii)" }, ...b.slice(0, 200).map((text) => ({ type: "add", text }))];
  }
  const dp = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1));
  for (let i = a.length - 1; i >= 0; i -= 1) {
    for (let j = b.length - 1; j >= 0; j -= 1) {
      dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }
  const out = [];
  let i = 0; let j = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) { out.push({ type: "ctx", text: a[i] }); i += 1; j += 1; }
    else if (dp[i + 1][j] >= dp[i][j + 1]) { out.push({ type: "del", text: a[i] }); i += 1; }
    else { out.push({ type: "add", text: b[j] }); j += 1; }
  }
  while (i < a.length) { out.push({ type: "del", text: a[i] }); i += 1; }
  while (j < b.length) { out.push({ type: "add", text: b[j] }); j += 1; }
  return out;
}
function diffNode(lines) {
  return h("div", { class: "diff" }, lines.map((line) => h("div", { class: line.type }, `${line.type === "add" ? "+" : line.type === "del" ? "−" : " "} ${line.text}`)));
}

/* ------------------------------------------------------------------- tasks */
function normalizeJobsList(data) { return asList(data, "jobs"); }
function jobProgress(job) {
  const raw = toNum(job.progress, 0);
  return raw <= 1 ? raw * 100 : raw;
}
async function viewTasks(view, ctx) {
  let jobs = [];
  let selectedId = null;
  const summary = h("div", { class: "grid" });
  const errorBox = h("div", {});
  const listBox = h("div", {});
  const detailBox = h("div", {});
  const filter = h("select", {}, ["wszystkie", "aktywne", "zakończone", "błędy"].map((v) => h("option", { value: v, text: v })));
  const search = h("input", { type: "search", placeholder: "Filtruj po kind / agent / id…" });
  const refreshBtn = h("button", { class: "btn btn-sm", type: "button", text: "Odśwież" });

  view.replaceChildren(
    pageHead("Tasks", "Kolejka i historia jobów z postępem, zdarzeniami i anulowaniem.", h("div", { class: "row" }, refreshBtn)),
    summary, errorBox,
    h("div", { class: "row" }, filter, h("div", { class: "grow" }, search)),
    h("div", { class: "grid wide", style: { marginTop: "12px" } }, h("div", {}, listBox), h("div", {}, detailBox)));

  const statusOf = (job) => String(job.status || "").toLowerCase();
  const filtered = () => jobs.filter((job) => {
    const status = statusOf(job);
    const f = filter.value;
    if (f === "aktywne" && !["queued", "pending", "running", "active", "starting"].includes(status)) return false;
    if (f === "zakończone" && !["done", "completed", "success", "finished"].includes(status)) return false;
    if (f === "błędy" && !["failed", "error", "cancelled", "canceled"].includes(status)) return false;
    const q = search.value.trim().toLowerCase();
    if (q && ![job.kind, job.agent, job.id, job.stage, job.input?.task, job.input?.model].some((v) => String(v || "").toLowerCase().includes(q))) return false;
    return true;
  });
  const render = () => {
    const counts = {
      running: jobs.filter((j) => ["running", "active"].includes(statusOf(j))).length,
      queued: jobs.filter((j) => ["queued", "pending"].includes(statusOf(j))).length,
      failed: jobs.filter((j) => ["failed", "error"].includes(statusOf(j))).length,
      done: jobs.filter((j) => ["done", "completed", "success", "finished"].includes(statusOf(j))).length,
    };
    summary.replaceChildren();
    for (const [label, value, kind] of [["W kolejce", counts.queued, "warn"], ["W toku", counts.running, "blue"], ["Zakończone", counts.done, "mint"], ["Błędy", counts.failed, "bad"]]) {
      summary.append(card(label, h("div", { class: `metric ${kind}`, text: String(value) }), { class: "hover" }));
    }
    const rows = filtered();
    if (!rows.length) {
      listBox.replaceChildren(emptyState(jobs.length ? "Brak wyników filtra" : "Kolejka jest pusta", jobs.length ? "Zmień filtr lub wyszukiwanie." : "Uruchom zadanie agenta w Agents lub rozmowę w Chat. Joby pojawią się tutaj automatycznie."));
      return;
    }
    listBox.replaceChildren(table(["Status", "Zadanie", "Agent", "Postęp", "Stage", { label: "Utworzono", num: true }, "Akcje"], rows.map((job) => {
      const pct = jobProgress(job);
      const details = h("button", { class: "btn btn-sm", type: "button", text: "Szczegóły" });
      const cancel = h("button", { class: "btn btn-sm btn-danger", type: "button", text: "Anuluj", disabled: ["done", "completed", "failed", "cancelled", "canceled"].includes(statusOf(job)) });
      details.addEventListener("click", () => loadDetail(job.id));
      cancel.addEventListener("click", async () => {
        const ok = await confirmAction({
          title: "Anulować job?",
          message: `Job ${job.id} (${job.kind || "?"}) zostanie zatrzymany.`,
          confirmLabel: "Anuluj job", checkboxLabel: "Potwierdzam anulowanie zadania",
        });
        if (!ok) return;
        try {
          await api.post(`/api/jobs/${encodeURIComponent(job.id)}/cancel`, {});
          toast("Anulowano job", "ok");
          await reload();
        } catch (err) { toast(errorMessage(err), "error"); }
      });
      const taskText = job.input?.task || (job.input?.model ? `${job.kind || "job"}: ${job.input.model}` : (job.kind || "—"));
      return [
        statusBadge(job.status || "?"),
        oneLine(taskText, 44),
        job.agent || "—",
        h("div", { class: "progress-row" }, meter(pct, pct > 100 ? "bad" : ""), h("span", { class: "pct", text: `${fmtNum(pct)}%` })),
        oneLine(job.stage || "—", 28),
        { text: fmtDate(job.created_at), class: "num small" },
        h("div", { class: "actions" }, details, cancel),
      ];
    })));
  };
  const loadDetail = async (id, quiet = false) => {
    selectedId = id;
    if (!quiet) detailBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie szczegółów" }));
    try {
      const data = await api.get(`/v1/jobs/${encodeURIComponent(id)}`);
      const job = firstValue(data, "job", "data") || {};
      const events = asList(data, "events").length ? asList(data, "events") : asList(job, "events");
      const output = job.output ?? data.output;
      const error = job.error ?? data.error;
      detailBox.replaceChildren(card(`Job ${shortId(id)}`, h("div", { class: "col" },
        h("div", { class: "row between" }, statusBadge(job.status || "?"), h("span", { class: "mono tiny", text: job.kind || "" })),
        h("div", { class: "progress-row" }, meter(jobProgress(job)), h("span", { class: "pct", text: `${fmtNum(jobProgress(job))}%` })),
        statLine("Agent", job.agent || "—"),
        statLine("Stage", job.stage || "—"),
        statLine("Utworzono", fmtDate(job.created_at)),
        statLine("Start", job.started_at ? fmtDate(job.started_at) : "—"),
        statLine("Koniec", job.finished_at ? fmtDate(job.finished_at) : "—"),
        statLine("Priorytet", String(job.priority ?? "—")),
        job.input ? h("div", {}, h("p", { class: "muted small", text: "Wejście" }), h("pre", { class: "out", text: pretty(job.input) })) : null,
        error ? errorPanel(error) : null,
        output ? h("div", {}, h("p", { class: "muted small", text: "Wynik" }), outputNode(output)) : null,
        h("p", { class: "muted small", text: "Zdarzenia" }),
        events.length ? h("div", { class: "col", style: { gap: "5px" } }, events.map((ev) => h("div", { class: "stat-line" },
          h("span", { class: "k mono tiny", text: fmtDate(ev.at || ev.created_at || "") }),
          h("span", { class: "v", text: `${ev.type || ev.kind || "event"}: ${ev.message || ev.stage || pretty(ev.detail || "")}` })))) : h("div", { class: "muted small", text: "Brak zdarzeń w odpowiedzi." }),
      )));
    } catch (err) {
      detailBox.replaceChildren(errorPanel(err));
    }
  };
  const reload = async () => {
    try {
      const data = await api.get("/v1/jobs");
      jobs = normalizeJobsList(data);
      errorBox.replaceChildren();
      render();
      if (selectedId) await loadDetail(selectedId, true);
    } catch (err) {
      listBox.replaceChildren(errorPanel(err));
      errorBox.replaceChildren();
    }
  };
  filter.addEventListener("change", render);
  search.addEventListener("input", render);
  refreshBtn.addEventListener("click", reload);
  onEvent((ev) => { if (["job_progress", "agent_finished", "tool_finished", "system_notice"].includes(ev.type)) reload(); });
  every(6000, reload, true);
}

/* -------------------------------------------------------------------- code */
function mapPositions(count) {
  const W = 1000; const H = 380;
  if (count === 1) return [{ x: W / 2, y: H / 2 }];
  const cx = W / 2; const cy = H / 2;
  const rx = W * 0.38; const ry = H * 0.38;
  return Array.from({ length: count }, (_, i) => {
    const angle = (i / count) * Math.PI * 2 - Math.PI / 2;
    const jitter = count > 24 ? 0.85 + (i % 3) * 0.07 : 1;
    return { x: cx + Math.cos(angle) * rx * jitter, y: cy + Math.sin(angle) * ry * jitter };
  });
}
function provenanceOf(edge) {
  const p = String(edge.provenance || edge.confidence || edge.kind || "extracted").toLowerCase();
  if (p.includes("ambig")) return "ambiguous";
  if (p.includes("infer")) return "inferred";
  return "extracted";
}
function renderCodeMap(container, nodes, edges, onOpen) {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 1000 380");
  svg.setAttribute("class", "code-map");
  svg.setAttribute("role", "img");
  svg.setAttribute("aria-label", "Mapa architektury projektu");
  const index = new Map();
  nodes.forEach((node, i) => index.set(String(node.id ?? node.path ?? i), i));
  const positions = mapPositions(nodes.length);
  const edgeLayer = document.createElementNS(NS, "g");
  const nodeLayer = document.createElementNS(NS, "g");
  for (const edge of edges) {
    const fromKey = String(edge.from ?? edge.source ?? edge.src ?? "");
    const toKey = String(edge.to ?? edge.target ?? edge.dst ?? "");
    const a = positions[index.get(fromKey)];
    const b = positions[index.get(toKey)];
    if (!a || !b) continue;
    const line = document.createElementNS(NS, "line");
    line.setAttribute("x1", a.x); line.setAttribute("y1", a.y);
    line.setAttribute("x2", b.x); line.setAttribute("y2", b.y);
    line.setAttribute("class", `edge ${provenanceOf(edge)}`);
    const title = document.createElementNS(NS, "title");
    title.textContent = `${fromKey} → ${toKey} (${provenanceOf(edge)})${edge.label ? `: ${edge.label}` : ""}`;
    line.append(title);
    edgeLayer.append(line);
  }
  nodes.forEach((node, i) => {
    const label = String(node.label || node.name || node.path || node.id || `node ${i}`).split(/[\\/]/).pop();
    const width = clamp(label.length * 5.6 + 18, 74, 170);
    const g = document.createElementNS(NS, "g");
    g.setAttribute("class", "node");
    g.setAttribute("transform", `translate(${positions[i].x - width / 2},${positions[i].y - 13})`);
    const rect = document.createElementNS(NS, "rect");
    rect.setAttribute("width", width); rect.setAttribute("height", 26); rect.setAttribute("rx", "5");
    const text = document.createElementNS(NS, "text");
    text.setAttribute("x", 8); text.setAttribute("y", 17); text.textContent = label.length > 26 ? `${label.slice(0, 25)}…` : label;
    const title = document.createElementNS(NS, "title");
    title.textContent = `${node.path || node.id || label}\n${node.kind || "node"} · ${node.provenance || "extracted"}`;
    g.append(rect, text, title);
    if (node.path && onOpen) g.addEventListener("click", () => onOpen(node.path));
    nodeLayer.append(g);
  });
  svg.append(edgeLayer, nodeLayer);
  container.replaceChildren(svg);
}
async function viewCode(view, ctx) {
  let project = localStorage.getItem("komaros.project") || "";
  let loadedFile = { path: "", content: "" };
  let mapData = { nodes: [], edges: [] };
  let tab = "map";
  const projectInput = h("input", { type: "text", placeholder: "np. E:\\projekty\\app lub /home/user/app", value: project, spellcheck: "false" });
  const mapBtn = h("button", { class: "btn btn-primary", type: "button", text: "Mapuj architekturę" });
  const errorBox = h("div", {});
  const tabsBar = h("div", { class: "tabs" });
  const panels = {};
  const panelsWrap = h("div", {});
  view.replaceChildren(pageHead("Code", "Mapa architektury, symbole, podgląd, wpływ zmian, testy i edycja z diffem.", null),
    h("div", { class: "path-row" }, field("Katalog projektu", projectInput), mapBtn), errorBox, tabsBar, panelsWrap);

  const tabDefs = [
    ["map", "Mapa"], ["symbols", "Symbole"], ["file", "Plik"], ["impact", "Wpływ"], ["tests", "Testy"], ["edit", "Edycja"],
  ];
  const switchTab = (name) => {
    tab = name;
    for (const button of tabsBar.children) button.classList.toggle("active", button.dataset.tab === name);
    for (const [key, panel] of Object.entries(panels)) panel.hidden = key !== name;
  };
  for (const [id, label] of tabDefs) {
    const button = h("button", { class: "tab", type: "button", text: label, dataset: { tab: id } });
    button.addEventListener("click", () => switchTab(id));
    tabsBar.append(button);
    const panel = h("div", { class: "panel" });
    panel.hidden = id !== tab;
    panels[id] = panel;
    panelsWrap.append(panel);
  }

  /* map */
  const mapMeta = h("div", { class: "muted small" });
  const mapOut = h("div", { class: "code-map-wrap" });
  const mapList = h("div", {});
  const mapLegend = h("div", { class: "legend" },
    h("span", { class: "extracted", text: "extracted (statycznie)" }),
    h("span", { class: "inferred", text: "inferred (wnioskowane)" }),
    h("span", { class: "ambiguous", text: "ambiguous (niejednoznaczne)" }));
  panels.map.append(
    h("div", { class: "row between" }, mapMeta),
    mapOut, mapLegend, h("div", { style: { height: "10px" } }), mapList);
  const renderMap = () => {
    const nodes = mapData.nodes;
    const edges = mapData.edges;
    mapMeta.textContent = `${nodes.length} węzłów · ${edges.length} krawędzi`;
    if (!nodes.length) {
      mapOut.replaceChildren(emptyState("Brak mapy", "Wskaż katalog projektu i kliknij „Mapuj architekturę”. API zwróci węzły i krawędzie z provenance."));
      mapList.replaceChildren();
      return;
    }
    renderCodeMap(mapOut, nodes, edges, (path) => {
      filePathInput.value = path;
      editPathInput.value = path;
      switchTab("file");
      readFile(path);
    });
    mapList.replaceChildren(table(["Węzeł", "Kind", "Path", "Provenance"], nodes.slice(0, 150).map((node) => [
      node.label || node.name || node.id,
      node.kind || "—",
      h("span", { class: "mono tiny", text: node.path || "—" }),
      badge(node.provenance || "extracted", node.provenance === "ambiguous" ? "bad" : node.provenance === "inferred" ? "blue" : "mint"),
    ]), { empty: "Brak węzłów." }));
  };
  mapBtn.addEventListener("click", async () => {
    const path = projectInput.value.trim();
    if (!path) { showError(errorBox, "Podaj katalog projektu."); return; }
    project = path; localStorage.setItem("komaros.project", project);
    mapBtn.disabled = true; errorBox.replaceChildren();
    mapOut.replaceChildren(h("div", { class: "loading", text: "Analizuję projekt" }));
    try {
      const data = await api.post("/api/code/map", { path: project, root: project }, { timeout: 120000 });
      const graph = data.graph || data;
      mapData.nodes = asList(graph, "nodes").map((n, i) => (typeof n === "string" ? { id: n, label: n, path: n } : { ...n, id: n.id ?? n.path ?? i }));
      mapData.edges = asList(graph, "edges");
      mapMeta.textContent = `${mapData.nodes.length} węzłów · ${mapData.edges.length} krawędzi`;
      renderMap();
    } catch (err) {
      mapOut.replaceChildren(errorPanel(err));
      mapMeta.textContent = "błąd mapowania";
    } finally { mapBtn.disabled = false; }
  });

  /* symbols */
  const symbolQuery = h("input", { type: "search", placeholder: "np. handle_login, AppState, process_job" });
  const symbolBtn = h("button", { class: "btn btn-blue", type: "button", text: "Szukaj" });
  const symbolOut = h("div", {});
  panels.symbols.append(h("div", { class: "path-row" }, field("Symbol / fragment", symbolQuery), symbolBtn), symbolOut);
  const runSearch = async () => {
    const query = symbolQuery.value.trim();
    if (!query) { showError(symbolOut, "Podaj symbol do wyszukania."); return; }
    symbolBtn.disabled = true;
    symbolOut.replaceChildren(h("div", { class: "loading", text: "Szukam" }));
    try {
      const data = await api.post("/api/code/search", { path: project, query, limit: 100 });
      const results = asList(data, "results", "matches");
      symbolOut.replaceChildren(results.length
        ? table(["Symbol", "Kind", "Plik", "Linia"], results.map((r) => [
          r.name || r.symbol || "—", r.kind || "—",
          h("a", { href: "#", text: r.path || "—", onclick: (ev) => { ev.preventDefault(); filePathInput.value = r.path || ""; switchTab("file"); readFile(); } }),
          { text: String(r.line ?? r.line_start ?? "—"), class: "num" },
        ]))
        : emptyState("Brak trafień", "Spróbuj innej nazwy lub sprawdź, czy mapa projektu została zbudowana."));
    } catch (err) { symbolOut.replaceChildren(errorPanel(err)); }
    finally { symbolBtn.disabled = false; }
  };
  symbolBtn.addEventListener("click", runSearch);
  symbolQuery.addEventListener("keydown", (ev) => { if (ev.key === "Enter") runSearch(); });

  /* file */
  const filePathInput = h("input", { type: "text", placeholder: "ścieżka pliku w projekcie", spellcheck: "false" });
  const fileBtn = h("button", { class: "btn", type: "button", text: "Wczytaj" });
  const fileOut = h("div", {});
  panels.file.append(h("div", { class: "path-row" }, field("Plik", filePathInput), fileBtn), fileOut);
  const readFile = async (forcedPath) => {
    const path = forcedPath || filePathInput.value.trim();
    if (!path) { showError(fileOut, "Podaj ścieżkę pliku."); return; }
    fileBtn.disabled = true; fileOut.replaceChildren(h("div", { class: "loading", text: "Wczytuję plik" }));
    try {
      const data = await api.post("/api/code/read", { path });
      const content = typeof data === "string" ? data : (data.content ?? data.text ?? "");
      const realPath = data.path || path;
      loadedFile = { path: realPath, content: String(content) };
      filePathInput.value = realPath;
      editPathInput.value = realPath;
      fileOut.replaceChildren(
        h("div", { class: "row between" }, h("span", { class: "mono small", text: realPath }), h("span", { class: "muted tiny", text: `${String(content).split(/\n/).length} linii` })),
        h("pre", { class: "code", text: String(content) }));
      editArea.value = String(content);
      impactPath.value = realPath;
    } catch (err) { fileOut.replaceChildren(errorPanel(err)); }
    finally { fileBtn.disabled = false; }
  };
  fileBtn.addEventListener("click", () => readFile());
  filePathInput.addEventListener("keydown", (ev) => { if (ev.key === "Enter") readFile(); });

  /* impact */
  const impactPath = h("input", { type: "text", placeholder: "ścieżka pliku", spellcheck: "false" });
  const impactSymbol = h("input", { type: "text", placeholder: "symbol / funkcja (opcjonalnie)" });
  const impactBtn = h("button", { class: "btn btn-blue", type: "button", text: "Analizuj wpływ" });
  const impactOut = h("div", {});
  panels.impact.append(
    h("div", { class: "form-grid" }, field("Plik", impactPath), field("Symbol", impactSymbol)),
    h("div", { class: "form-actions" }, impactBtn), impactOut);
  impactBtn.addEventListener("click", async () => {
    if (!impactPath.value.trim()) { showError(impactOut, "Podaj ścieżkę pliku."); return; }
    impactBtn.disabled = true; impactOut.replaceChildren(h("div", { class: "loading", text: "Liczę wpływ" }));
    try {
      const data = await api.post("/api/code/impact", { path: impactPath.value.trim(), symbol: impactSymbol.value.trim() || undefined });
      const affected = asList(data, "affected", "nodes", "references", "results");
      if (affected.length) {
        impactOut.replaceChildren(table(["Element", "Plik", "Powód"], affected.map((item) => [
          item.name || item.symbol || item.id || "—",
          h("span", { class: "mono tiny", text: item.path || "—" }),
          item.reason || item.kind || "—",
        ])));
      } else {
        impactOut.replaceChildren(card("Wynik analizy", outputNode(data, "out")));
      }
    } catch (err) { impactOut.replaceChildren(errorPanel(err)); }
    finally { impactBtn.disabled = false; }
  });

  /* tests */
  const testCommand = h("input", { type: "text", placeholder: "opcjonalnie: cargo test / pytest -q" });
  const testBtn = h("button", { class: "btn btn-primary", type: "button", text: "Uruchom testy" });
  const testOut = h("div", {});
  panels.tests.append(h("div", { class: "path-row" }, field("Komenda (opcjonalnie)", testCommand), testBtn), testOut);
  testBtn.addEventListener("click", async () => {
    testBtn.disabled = true; testOut.replaceChildren(h("div", { class: "loading", text: "Uruchamiam testy" }));
    try {
      const data = await api.post("/api/code/test", { path: project, command: testCommand.value.trim() || undefined }, { timeout: 600000 });
      testOut.replaceChildren(card("Wynik testów", outputNode(data, "out")));
    } catch (err) { testOut.replaceChildren(errorPanel(err)); }
    finally { testBtn.disabled = false; }
  });

  /* edit */
  const editPathInput = h("input", { type: "text", placeholder: "ścieżka pliku do edycji", spellcheck: "false" });
  const editArea = h("textarea", { rows: "16", spellcheck: "false", class: "mono", placeholder: "Wczytaj plik w zakładce Plik albo wpisz ścieżkę i wczytaj tutaj." });
  const editLoadBtn = h("button", { class: "btn", type: "button", text: "Wczytaj tutaj" });
  const diffBtn = h("button", { class: "btn btn-blue", type: "button", text: "Pokaż diff" });
  const saveBtn = h("button", { class: "btn btn-danger", type: "button", text: "Zapisz zmiany" });
  const editInfo = h("div", { class: "muted small" });
  const diffOut = h("div", {});
  panels.edit.append(
    h("div", { class: "path-row" }, field("Plik do edycji", editPathInput), editLoadBtn),
    h("div", { class: "row between" }, editInfo, h("div", { class: "row" }, diffBtn, saveBtn)),
    editArea, diffOut);
  editLoadBtn.addEventListener("click", async () => {
    const path = editPathInput.value.trim() || filePathInput.value.trim();
    if (!path) { showError(diffOut, "Podaj ścieżkę pliku."); return; }
    editLoadBtn.disabled = true;
    try {
      const data = await api.post("/api/code/read", { path });
      const content = typeof data === "string" ? data : (data.content ?? data.text ?? "");
      loadedFile = { path: data.path || path, content: String(content) };
      editPathInput.value = loadedFile.path;
      filePathInput.value = loadedFile.path;
      editArea.value = loadedFile.content;
      editInfo.textContent = `${loadedFile.path} · ${loadedFile.content.split(/\n/).length} linii`;
      diffOut.replaceChildren();
    } catch (err) { diffOut.replaceChildren(errorPanel(err)); }
    finally { editLoadBtn.disabled = false; }
  });
  diffBtn.addEventListener("click", () => {
    if (!loadedFile.path) { showError(diffOut, "Najpierw wczytaj plik."); return; }
    const lines = lineDiff(loadedFile.content, editArea.value);
    const changed = lines.filter((l) => l.type !== "ctx").length;
    diffOut.replaceChildren(h("p", { class: "muted small", text: `${changed} zmienionych linii` }), diffNode(lines));
  });
  saveBtn.addEventListener("click", async () => {
    if (!loadedFile.path) { showError(diffOut, "Najpierw wczytaj plik."); return; }
    if (editArea.value === loadedFile.content) { toast("Brak zmian do zapisania.", "info"); return; }
    const lines = lineDiff(loadedFile.content, editArea.value);
    const ok = await confirmAction({
      title: "Zapisać zmiany w pliku?",
      message: `Plik ${loadedFile.path} zostanie nadpisany. Operacja jest nieodwracalna poza backupem.`,
      confirmLabel: "Zapisz plik", requireText: "ZAPISZ",
      details: diffNode(lines.slice(0, 160)),
    });
    if (!ok) return;
    saveBtn.disabled = true;
    try {
      const data = await api.post("/api/code/edit", { path: loadedFile.path, content: editArea.value, confirm: true });
      loadedFile.content = editArea.value;
      diffOut.replaceChildren(h("div", { class: "notice ok", text: data?.message || "Plik zapisany." }));
      toast("Plik zapisany", "ok");
    } catch (err) { diffOut.replaceChildren(errorPanel(err)); }
    finally { saveBtn.disabled = false; }
  });

  switchTab("map");
  if (project) mapMeta.textContent = "Katalog zapisany — kliknij „Mapuj architekturę”.";
  renderMap();
}

/* ------------------------------------------------------------------- skills */
async function viewSkills(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const listBox = h("div", {});
  const importPath = h("input", { type: "text", placeholder: "np. /home/user/skills/moja-skilla", spellcheck: "false" });
  const source = h("select", {}, ["local", "ecc"].map((s) => h("option", { value: s, text: s })));
  const importBtn = h("button", { class: "btn btn-primary", type: "button", text: "Importuj" });
  let skills = [];

  view.replaceChildren(
    pageHead("Skills", "Umiejętności agentów: import z katalogu lub ECC, włączanie i usuwanie.", null),
    errorBox,
    card("Import skilla", h("div", { class: "col" },
      h("p", { class: "muted small", text: "Wskaż katalog skilla z manifestem. ECC = zewnętrzny katalog umiejętności." }),
      h("div", { class: "form-grid" }, field("Katalog", importPath), field("Źródło", source)),
      h("div", { class: "form-actions" }, importBtn))),
    resultBox,
    sectionTitle("Zainstalowane skille"),
    listBox);

  const reload = async () => {
    listBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie skilli" }));
    try {
      const data = await api.get("/api/skills");
      skills = asList(data, "skills");
      errorBox.replaceChildren();
      render();
    } catch (err) { listBox.replaceChildren(errorPanel(err)); }
  };
  const render = () => {
    if (!skills.length) {
      listBox.replaceChildren(emptyState("Brak skilli", "Zaimportuj katalog skilla powyżej lub użyj CLI: komaros skills import <katalog>."));
      return;
    }
    listBox.replaceChildren(table(["Nazwa", "Opis", "Źródło", "Tagi", "Status", "Zainstalowano", "Akcje"], skills.map((skill) => {
      const toggle = h("button", { class: "btn btn-sm btn-ghost", type: "button", text: skill.enabled ? "Wyłącz" : "Włącz" });
      const del = h("button", { class: "btn btn-sm btn-danger", type: "button", text: "Usuń" });
      toggle.addEventListener("click", async () => {
        toggle.disabled = true;
        try {
          await api.patch(`/api/skills/${encodeURIComponent(skill.id || skill.name)}`, { enabled: !skill.enabled });
          toast(`Skill ${skill.enabled ? "wyłączony" : "włączony"}`, "ok");
          await reload();
        } catch (err) { toast(errorMessage(err), "error"); }
        finally { toggle.disabled = false; }
      });
      del.addEventListener("click", async () => {
        const ok = await confirmAction({
          title: "Usunąć skill?", message: `Usunięty zostanie skill „${skill.name || skill.id}”.`,
          confirmLabel: "Usuń", requireText: "USUŃ",
        });
        if (!ok) return;
        try {
          await api.delete(`/api/skills/${encodeURIComponent(skill.id || skill.name)}`);
          toast("Skill usunięty", "ok");
          await reload();
        } catch (err) { toast(errorMessage(err), "error"); }
      });
      return [
        h("strong", { text: skill.name || skill.id || "—" }),
        h("span", { class: "muted small", text: oneLine(skill.description || "—", 110) }),
        badge(skill.source || "local", "blue"),
        h("span", { class: "tiny mono", text: skill.tags || "—" }),
        statusBadge(skill.enabled ? "enabled" : "disabled"),
        { text: fmtDate(skill.installed_at), class: "num small" },
        h("div", { class: "actions" }, toggle, del),
      ];
    })));
  };
  importBtn.addEventListener("click", async () => {
    const path = importPath.value.trim();
    if (!path) { showError(resultBox, "Podaj katalog skilla."); return; }
    importBtn.disabled = true; resultBox.replaceChildren();
    try {
      const data = await api.post("/api/skills/import", { path, source: source.value });
      resultBox.replaceChildren(h("div", { class: "notice ok", text: data?.message || `Zaimportowano skill z ${path}.` }));
      importPath.value = "";
      await reload();
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { importBtn.disabled = false; }
  });
  await reload();
}

/* -------------------------------------------------------------------- tools */
function toolParams(tool) {
  const raw = tool.params ?? tool.parameters ?? tool.args_schema ?? tool.input_schema ?? [];
  if (Array.isArray(raw)) return raw.map((p) => ({ ...p, name: p.name || p.id, required: p.required !== false }));
  const props = raw?.properties && typeof raw.properties === "object" ? raw.properties : null;
  if (!props) return [];
  const required = new Set(Array.isArray(raw.required) ? raw.required : []);
  return Object.entries(props).map(([name, spec]) => ({
    name, type: spec.type || "string", description: spec.description || spec.title || "",
    required: required.has(name), default: spec.default, enum: spec.enum,
  }));
}
function paramsForm(tool) {
  const params = toolParams(tool);
  const fields = new Map();
  const grid = h("div", { class: "form-grid" });
  for (const param of params) {
    let control;
    const common = { "aria-label": param.name };
    if (param.type === "boolean") control = h("input", { ...common, type: "checkbox", checked: param.default === true });
    else if (Array.isArray(param.enum)) control = h("select", common, param.enum.map((v) => h("option", { value: v, text: String(v), selected: v === param.default })));
    else if (["number", "integer"].includes(param.type)) control = h("input", { ...common, type: "number", step: "any", value: param.default ?? "" });
    else if (["object", "array"].includes(param.type)) control = h("textarea", { ...common, rows: "3", placeholder: "JSON", spellcheck: "false" });
    else control = h("input", { ...common, type: "text", value: param.default ?? "", spellcheck: "false" });
    fields.set(param.name, { param, control });
    grid.append(field(`${param.name}${param.required ? " *" : ""}`, control, param.description || (param.type || "")));
  }
  if (!params.length) grid.append(h("p", { class: "muted small", text: "To narzędzie nie deklaruje parametrów." }));
  return { grid, fields, params };
}
function collectParams(fields) {
  const args = {};
  for (const [name, { param, control }] of fields) {
    if (param.type === "boolean") { args[name] = control.checked; continue; }
    const raw = String(control.value ?? "").trim();
    if (!raw) {
      if (param.required) throw new Error(`Parametr „${name}” jest wymagany.`);
      continue;
    }
    if (["number", "integer"].includes(param.type)) {
      const num = Number(raw);
      if (!Number.isFinite(num)) throw new Error(`Parametr „${name}” musi być liczbą.`);
      args[name] = num;
    } else if (["object", "array"].includes(param.type)) {
      try { args[name] = JSON.parse(raw); } catch { throw new Error(`Parametr „${name}” musi być poprawnym JSON.`); }
    } else args[name] = raw;
  }
  return args;
}
async function viewTools(view, ctx) {
  let tools = [];
  let profiles = [];
  let historyItems = [];
  let selected = null;
  const errorBox = h("div", {});
  const tabs = h("div", { class: "tabs" });
  const panels = { catalog: h("div", {}), profiles: h("div", {}), history: h("div", {}) };
  const search = h("input", { type: "search", placeholder: "Szukaj narzędzia…" });
  const category = h("select", {});
  const grid = h("div", { class: "tool-grid" });
  const execBox = h("div", {});
  const profileBox = h("div", {});
  const historyBox = h("div", {});
  panels.catalog.append(h("div", { class: "row" }, h("div", { class: "grow" }, search), h("div", { style: { minWidth: "180px" } }, category)),
    h("div", { style: { height: "12px" } }), grid, h("div", { style: { height: "14px" } }), execBox);
  panels.profiles.append(profileBox);
  panels.history.append(historyBox);
  view.replaceChildren(pageHead("Tools", "Katalog narzędzi, parametry, poziomy dostępu i historia wywołań.", h("button", { class: "btn btn-sm", type: "button", text: "Odśwież", id: "tools-refresh" })), errorBox, tabs,
    panels.catalog, panels.profiles, panels.history);
  const switchTab = (name) => {
    for (const button of tabs.children) button.classList.toggle("active", button.dataset.tab === name);
    for (const [key, panel] of Object.entries(panels)) panel.hidden = key !== name;
  };
  for (const [id, label] of [["catalog", "Katalog"], ["profiles", "Profile instalacji"], ["history", "Historia"]]) {
    const btn = h("button", { class: "tab", type: "button", text: label, dataset: { tab: id } });
    btn.addEventListener("click", () => switchTab(id));
    tabs.append(btn);
  }
  switchTab("catalog");

  const selectedName = () => selected ? (selected.name || selected.id) : "";
  const renderGrid = () => {
    const q = search.value.trim().toLowerCase();
    const cat = category.value;
    const filtered = tools.filter((tool) => {
      if (cat !== "all" && String(tool.category || tool.kind || "inne") !== cat) return false;
      if (!q) return true;
      return [tool.name, tool.id, tool.description, tool.category].some((v) => String(v || "").toLowerCase().includes(q));
    });
    grid.replaceChildren();
    if (!filtered.length) {
      grid.append(emptyState(tools.length ? "Brak wyników" : "Katalog jest pusty", tools.length ? "Zmień filtr kategorii lub frazę." : "Uruchom `komaros tools sync` lub dodaj manifest narzędzia."));
      return;
    }
    for (const tool of filtered) {
      const name = tool.name || tool.id;
      const item = h("div", { class: `tool-card ${selected && selectedName() === name ? "active" : ""}`, tabindex: "0" },
        h("strong", { text: name }),
        h("p", { text: tool.description || "Brak opisu." }),
        h("div", { class: "chips", style: { marginTop: "6px" } }, badge(tool.category || tool.kind || "inne", "blue"), tool.level ? badge(tool.level, ["root", "admin"].includes(tool.level) ? "bad" : "") : null));
      const open = () => { selected = tool; renderGrid(); renderExec(); };
      item.addEventListener("click", open);
      item.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); open(); } });
      grid.append(item);
    }
  };
  const installProfile = async (profile) => {
    const id = profile.id || profile.name;
    try {
      const dry = await postFirst(["/api/tools/install"], { profile: id, name: id, dry_run: true }, { timeout: 600000 });
      const ok = await confirmAction({
        title: `Instalacja profilu ${id}`,
        message: "Powyżej pokazano wynik dry-run. Instalacja realna wymaga potwierdzenia.",
        confirmLabel: "Wykonaj instalację", requireText: "INSTALL",
        details: h("div", {}, outputNode(dry)),
        checkboxLabel: "Potwierdzam instalację pakietów w systemie",
      });
      if (!ok) return;
      const result = await postFirst(["/api/tools/install"], { profile: id, name: id, dry_run: false, confirm: true }, { timeout: 600000 });
      toast(`Profil ${id}: ${result?.message || "instalacja zakończona"}`, "ok");
      await loadProfiles();
    } catch (err) { toast(errorMessage(err), "error"); }
  };
  const renderExec = () => {
    execBox.replaceChildren();
    if (!selected) {
      execBox.append(emptyState("Wybierz narzędzie", "Kliknij kartę narzędzia, aby zobaczyć parametry i je wykonać."));
      return;
    }
    const name = selectedName();
    const { grid: formGrid, fields } = paramsForm(selected);
    const sensitive = ["admin", "root"].includes(String(selected.level || "").toLowerCase()) || selected.requires_root;
    const confirm = h("input", { type: "checkbox" });
    const output = h("div", {});
    const run = h("button", { class: "btn btn-primary", type: "button", text: sensitive ? "Uruchom (uprawnienia)" : "Uruchom" });
    const body = h("div", { class: "col" },
      h("div", { class: "row between" }, h("div", {}, h("strong", { class: "mono", text: name }), h("p", { class: "muted small", text: selected.description || "" }), h("div", { class: "chips" }, badge(selected.category || "inne", "blue"), badge(selected.level || "user", sensitive ? "bad" : ""))), run),
      formGrid,
      sensitive ? h("div", { class: "notice", text: `To narzędzie wymaga poziomu ${selected.level || "admin"}. Uruchomienie zostanie zapisane w audycie.` }) : null,
      sensitive ? h("label", { class: "check" }, confirm, h("span", { text: "Potwierdzam uruchomienie z podwyższonymi uprawnieniami" })) : null,
      output);
    run.addEventListener("click", async () => {
      if (sensitive && !confirm.checked) { showError(output, "Zaznacz potwierdzenie uruchomienia z podwyższonymi uprawnieniami."); return; }
      let args;
      try { args = collectParams(fields); }
      catch (err) { showError(output, err.message); return; }
      run.disabled = true; output.replaceChildren(h("div", { class: "loading", text: "Wykonywanie" }));
      try {
        const data = await postFirst(["/v1/tools/run", `/v1/tools/${encodeURIComponent(name)}/run`], {
          name, tool: name, args, level: selected.level || "user", confirm: sensitive ? true : undefined,
        }, { timeout: 600000 });
        output.replaceChildren(card("Wynik", outputNode(data)));
        toast("Narzędzie wykonane", "ok");
        loadHistory();
      } catch (err) { output.replaceChildren(errorPanel(err)); }
      finally { run.disabled = false; }
    });
    execBox.append(card("Wykonaj narzędzie", body));
  };
  const loadProfiles = async () => {
    profileBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie profili" }));
    try {
      const data = await api.get("/api/tools/profiles");
      profiles = asList(data, "profiles");
      if (!profiles.length) { profileBox.replaceChildren(emptyState("Brak profili", "GET /api/tools/profiles nie zwróciło profili instalacji.")); return; }
      profileBox.replaceChildren(h("div", { class: "grid" }, profiles.map((profile) => {
        const install = h("button", { class: "btn btn-blue", type: "button", text: "Dry-run + instalacja" });
        install.addEventListener("click", () => installProfile(profile));
        return card(profile.name || profile.id || "profil", h("div", { class: "col" },
          h("p", { class: "muted small", text: profile.description || "" }),
          statLine("Pakiety", asList(profile, "packages").map((p) => (typeof p === "string" ? p : p.name)).join(", ") || String(profile.packages || "—")),
          statLine("Poziom", profile.level || "—"),
          h("div", { class: "form-actions" }, install)), { class: "hover" });
      })));
    } catch (err) { profileBox.replaceChildren(panelError(err)); }
  };
  const loadHistory = async () => {
    historyBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie historii" }));
    try {
      const data = await api.get("/api/tools/history");
      historyItems = asList(data, "history", "calls");
      if (!historyItems.length) { historyBox.replaceChildren(emptyState("Brak historii", "Historia pojawi się po pierwszym uruchomieniu narzędzia.")); return; }
      historyBox.replaceChildren(table(["Czas", "Narzędzie", "Status", { label: "Exit", num: true }, { label: "Czas [ms]", num: true }, "Aktor", "Wynik"], historyItems.map((item) => [
        { text: fmtDate(item.at || item.created_at || item.time), class: "small num" },
        h("span", { class: "mono tiny", text: item.tool || item.name || "—" }),
        statusBadge(item.ok === false ? "failed" : (item.status || "ok")),
        { text: String(item.exit_code ?? "—"), class: "num" },
        { text: String(item.duration_ms ?? "—"), class: "num" },
        item.actor || "—",
        h("span", { class: "muted small", text: oneLine(item.summary || item.output || item.error || "—", 80) }),
      ])));
    } catch (err) { historyBox.replaceChildren(errorPanel(err)); }
  };
  const loadAll = async () => {
    errorBox.replaceChildren();
    try {
      const data = await api.get("/v1/tools");
      tools = asList(data, "tools", "catalog");
      category.replaceChildren(h("option", { value: "all", text: "wszystkie kategorie" }), ...[...new Set(tools.map((t) => String(t.category || t.kind || "inne")))].map((c) => h("option", { value: c, text: c })));
      renderGrid();
      if (selected) renderExec();
      else renderExec();
    } catch (err) { grid.replaceChildren(errorPanel(err)); }
    await Promise.allSettled([loadProfiles(), loadHistory()]);
  };
  search.addEventListener("input", renderGrid);
  category.addEventListener("change", renderGrid);
  $("#tools-refresh").addEventListener("click", loadAll);
  await loadAll();
}

/* -------------------------------------------------------------------- kali */
function panelError(err) { return errorPanel(err); }
async function viewKali(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const catsBox = h("div", {});
  const catSelect = h("select", {});
  const pkgBox = h("div", {});
  const installBtn = h("button", { class: "btn btn-danger", type: "button", text: "Instaluj wybrane", disabled: true });
  let categories = [];
  let selectedCat = null;
  installBtn.addEventListener("click", installSelected);

  view.replaceChildren(
    pageHead("Kali Toolkit", "Kategorie pakietów Kali, status instalacji i instalacja grup z potwierdzeniem.", null),
    errorBox,
    h("div", { class: "row" }, h("div", { class: "field grow" }, h("span", { text: "Kategoria" }), catSelect), installBtn),
    resultBox,
    h("div", { class: "grid wide", style: { marginTop: "14px" } }, h("div", {}, catsBox), h("div", {}, pkgBox)));

  const reload = async () => {
    catsBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie kategorii Kali" }));
    try {
      const data = await api.get("/api/tools/kali/categories");
      categories = asList(data, "categories").map((c) => ({ ...c, id: c.id || c.name || c.category, packages: asList(c, "packages").map((p) => (typeof p === "string" ? { name: p } : p)) }));
      errorBox.replaceChildren();
      catSelect.replaceChildren(...categories.map((c) => h("option", { value: c.id, text: `${c.name || c.id} (${c.packages.length})` })));
      if (!categories.length) {
        catsBox.replaceChildren(emptyState("Kali nie wykryte", "Zainstaluj profil Kali w Tools → Profile instalacji albo użyj komaros tools kali install."));
        pkgBox.replaceChildren();
        return;
      }
      selectedCat = categories[0];
      renderCats();
      renderPackages();
    } catch (err) { catsBox.replaceChildren(errorPanel(err)); }
  };
  const renderCats = () => {
    catsBox.replaceChildren(h("div", { class: "grid" }, categories.map((cat) => {
      const installed = cat.packages.filter((p) => p.installed).length;
      const cardEl = card(cat.name || cat.id, h("div", { class: "col" },
        h("p", { class: "muted small", text: cat.description || "" }),
        statLine("Pakiety", `${installed} / ${cat.packages.length}`),
        meter(cat.packages.length ? (installed / cat.packages.length) * 100 : 0, "mint")), { class: "hover" });
      cardEl.style.cursor = "pointer";
      cardEl.addEventListener("click", () => { selectedCat = cat; catSelect.value = cat.id; renderPackages(); });
      return cardEl;
    })));
  };
  const renderPackages = () => {
    if (!selectedCat) { pkgBox.replaceChildren(); return; }
    pkgBox.replaceChildren(card(`${selectedCat.name || selectedCat.id} — pakiety`, h("div", { class: "col" },
      h("p", { class: "muted small", text: selectedCat.description || "" }),
      h("div", { class: "col", style: { gap: "4px", maxHeight: "420px", overflow: "auto" } }, selectedCat.packages.map((pkg) => h("label", { class: "check" },
        h("input", { type: "checkbox", value: pkg.name, checked: !pkg.installed }),
        h("span", { class: "grow" }, h("strong", { text: pkg.name }), pkg.description ? h("span", { class: "muted small", text: ` — ${pkg.description}` }) : null),
        pkg.installed ? badge("zainstalowany", "mint") : badge("brak", "warn")))),
      h("div", { class: "form-actions" }, installBtn))));
    installBtn.disabled = false;
  }

  async function installSelected() {
    if (!selectedCat) return;
    const boxes = Array.from(pkgBox.querySelectorAll("input[type=checkbox]:checked"));
    const packages = boxes.map((b) => b.value);
    if (!packages.length) { showNotice(resultBox, "Zaznacz co najmniej jeden pakiet.", "info"); installBtn.disabled = false; return; }
    installBtn.disabled = true;
    resultBox.replaceChildren(h("div", { class: "loading", text: "Dry-run instalacji" }));
    const body = { category: selectedCat.id, group: selectedCat.id, packages, dry_run: true };
    try {
      const dry = await postFirst(["/api/tools/install", "/api/tools/kali/install"], body, { timeout: 600000 });
      resultBox.replaceChildren();
      const ok = await confirmAction({
        title: `Instalacja pakietów Kali — ${selectedCat.name || selectedCat.id}`,
        message: `Wybrano ${packages.length} pakietów. To jest operacja systemowa wymagająca uprawnień root.`,
        confirmLabel: "Instaluj pakiety", requireText: "INSTALL",
        details: h("div", { class: "col" },
          h("p", { class: "muted small", text: `Dry-run: ${packages.join(", ")}` }),
          outputNode(dry)),
        checkboxLabel: "Potwierdzam instalację pakietów w systemie",
      });
      if (!ok) { installBtn.disabled = false; return; }
      resultBox.replaceChildren(h("div", { class: "loading", text: "Instalacja trwa" }));
      const real = await postFirst(["/api/tools/install", "/api/tools/kali/install"], { ...body, dry_run: false, confirm: true }, { timeout: 600000 });
      resultBox.replaceChildren(h("div", { class: "notice ok", text: real?.message || "Instalacja zakończona." }));
      await reload();
    } catch (err) {
      resultBox.replaceChildren(errorPanel(err));
    } finally { installBtn.disabled = false; }
  }
  catSelect.addEventListener("change", () => {
    selectedCat = categories.find((c) => c.id === catSelect.value) || null;
    renderPackages();
  });
  await reload();
}

/* ------------------------------------------------------------------- files */
async function viewFiles(view, ctx) {
  let files = [];
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const listBox = h("div", {});
  const previewBox = h("div", {});
  const fileInput = h("input", { type: "file", multiple: true, style: { display: "none" } });
  const drop = h("div", { class: "drop", tabindex: "0" },
    h("strong", { text: "Przeciągnij pliki albo kliknij, aby wybrać" }),
    h("span", { class: "small", text: "Pliki trafiają do lokalnego magazynu KomarOS (base64 → /api/files/upload)." }),
    fileInput);
  view.replaceChildren(pageHead("Files", "Lokalny magazyn plików: upload, podgląd tekstu i usuwanie.", null), errorBox, drop, resultBox, sectionTitle("Pliki"), listBox, previewBox);

  const reload = async () => {
    listBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie plików" }));
    try {
      const data = await api.get("/api/files");
      files = asList(data, "files");
      errorBox.replaceChildren();
      render();
    } catch (err) { listBox.replaceChildren(errorPanel(err)); }
  };
  const preview = async (file) => {
    previewBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie podglądu" }));
    try {
      const data = await api.get(`/api/files/${encodeURIComponent(file.id)}/text`);
      const text = typeof data === "string" ? data : (data.text ?? data.content ?? pretty(data));
      previewBox.replaceChildren(card(`Podgląd: ${file.name}`, h("div", { class: "col" },
        h("div", { class: "row between" }, h("span", { class: "mono tiny", text: `${file.mime || "?"} · ${fmtSizeBytes(file.size)}` }), h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Zamknij", onclick: () => previewBox.replaceChildren() })),
        h("pre", { class: "out", text }))));
    } catch (err) { previewBox.replaceChildren(errorPanel(err)); }
  };
  const render = () => {
    if (!files.length) {
      listBox.replaceChildren(emptyState("Brak plików", "Wgraj plik powyżej. Podgląd tekstu działa dla plików tekstowych; binaria pokażą błąd API."));
      return;
    }
    listBox.replaceChildren(table(["Nazwa", "Typ", { label: "Rozmiar", num: true }, "SHA-256", "Dodano", "Akcje"], files.map((file) => {
      const previewBtn = h("button", { class: "btn btn-sm", type: "button", text: "Podgląd" });
      const del = h("button", { class: "btn btn-sm btn-danger", type: "button", text: "Usuń" });
      previewBtn.addEventListener("click", () => preview(file));
      del.addEventListener("click", async () => {
        const ok = await confirmAction({ title: "Usunąć plik?", message: `Plik „${file.name}” zostanie trwale usunięty z magazynu.`, confirmLabel: "Usuń plik", checkboxLabel: "Potwierdzam usunięcie" });
        if (!ok) return;
        try {
          await api.delete(`/api/files/${encodeURIComponent(file.id)}`);
          toast("Plik usunięty", "ok");
          await reload();
        } catch (err) { toast(errorMessage(err), "error"); }
      });
      return [
        h("strong", { text: file.name || "—" }),
        h("span", { class: "mono tiny", text: file.mime || "—" }),
        { text: fmtSizeBytes(file.size), class: "num" },
        h("span", { class: "mono tiny", text: file.sha256 ? `${file.sha256.slice(0, 12)}…` : "—" }),
        { text: fmtDate(file.created_at), class: "num small" },
        h("div", { class: "actions" }, previewBtn, del),
      ];
    })));
  };
  const upload = async (list) => {
    const items = Array.from(list || []);
    if (!items.length) return;
    resultBox.replaceChildren(h("div", { class: "loading", text: `Wgrywanie ${items.length} plik(ów)` }));
    let okCount = 0;
    const errors = [];
    for (const file of items) {
      try {
        const dataUrl = await fileToDataUrl(file);
        await api.post("/api/files/upload", {
          name: file.name, mime: file.type || "application/octet-stream",
          data_base64: dataUrlToBase64(dataUrl), size: file.size,
        }, { timeout: 120000 });
        okCount += 1;
      } catch (err) { errors.push(`${file.name}: ${errorMessage(err)}`); }
    }
    resultBox.replaceChildren(
      okCount ? h("div", { class: "notice ok", text: `Wgrano ${okCount} plik(ów).` }) : null,
      errors.length ? h("div", { class: "notice", text: errors.join(" · ") }) : null);
    await reload();
  };
  drop.addEventListener("click", (ev) => { if (ev.target !== fileInput) fileInput.click(); });
  drop.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); fileInput.click(); } });
  fileInput.addEventListener("change", () => { upload(fileInput.files); fileInput.value = ""; });
  drop.addEventListener("dragover", (ev) => { ev.preventDefault(); drop.classList.add("over"); });
  drop.addEventListener("dragleave", () => drop.classList.remove("over"));
  drop.addEventListener("drop", (ev) => { ev.preventDefault(); drop.classList.remove("over"); upload(ev.dataTransfer?.files); });
  await reload();
}

/* ------------------------------------------------------------------ vision */
async function viewVision(view, ctx) {
  let imageData = "";
  let imageName = "";
  let models = [];
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const previewBox = h("div", {});
  const drop = h("div", { class: "drop", tabindex: "0" },
    h("strong", { text: "Wklej (Ctrl+V), przeciągnij lub wybierz obraz" }),
    h("span", { class: "small", text: "Obraz zostanie wysłany lokalnie do OCR lub modelu vision. Maks. 10 MB." }));
  const fileInput = h("input", { type: "file", accept: "image/*", style: { display: "none" } });
  drop.append(fileInput);
  const modelSelect = h("select", {});
  const prompt = h("textarea", { rows: "3", placeholder: "Co ma zrobić model? np. Opisz błąd na zrzucie ekranu." });
  const ocrBtn = h("button", { class: "btn btn-blue", type: "button", text: "OCR" });
  const analyzeBtn = h("button", { class: "btn btn-primary", type: "button", text: "Analizuj modelem" });
  const modelHint = h("span", { class: "muted tiny" });
  view.replaceChildren(
    pageHead("Vision", "OCR i analiza obrazu lokalnym modelem multimodalnym.", null),
    errorBox,
    h("div", { class: "grid wide" },
      card("Obraz", h("div", { class: "col" }, drop, previewBox)),
      card("Akcje", h("div", { class: "col" },
        field("Model", modelSelect, ""), modelHint,
        field("Prompt", prompt),
        h("div", { class: "form-actions" }, ocrBtn, analyzeBtn)))),
    resultBox);

  const setImage = async (file) => {
    if (!file) return;
    if (!String(file.type || "").startsWith("image/")) { showError(errorBox, "Wybrany plik nie jest obrazem."); return; }
    if (file.size > 10 * 1024 * 1024) { showError(errorBox, "Obraz jest większy niż 10 MB."); return; }
    try {
      imageData = await fileToDataUrl(file);
      imageName = file.name || "obraz";
      previewBox.replaceChildren(h("img", { class: "preview-img", src: imageData, alt: imageName }));
      errorBox.replaceChildren();
    } catch (err) { errorBox.replaceChildren(errorPanel(err)); }
  };
  drop.addEventListener("click", (ev) => { if (ev.target !== fileInput) fileInput.click(); });
  drop.addEventListener("keydown", (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); fileInput.click(); } });
  fileInput.addEventListener("change", () => { setImage(fileInput.files?.[0]); fileInput.value = ""; });
  drop.addEventListener("dragover", (ev) => { ev.preventDefault(); drop.classList.add("over"); });
  drop.addEventListener("dragleave", () => drop.classList.remove("over"));
  drop.addEventListener("drop", (ev) => { ev.preventDefault(); drop.classList.remove("over"); setImage(ev.dataTransfer?.files?.[0]); });
  const onPaste = (ev) => {
    const item = Array.from(ev.clipboardData?.items || []).find((it) => it.type.startsWith("image/"));
    if (item) { ev.preventDefault(); setImage(item.getAsFile()); }
  };
  document.addEventListener("paste", onPaste);
  onCleanup(() => document.removeEventListener("paste", onPaste));

  const reloadModels = async () => {
    try {
      const data = await api.get("/api/models");
      models = normalizeModels(data);
      modelSelect.replaceChildren();
      if (!models.length) {
        modelSelect.append(h("option", { value: "", text: "Brak modeli" }));
        modelHint.textContent = "Zaimportuj model vision w Models.";
        return;
      }
      for (const model of models) {
        const caps = model.capabilities || [];
        const vision = caps.includes("vision") || caps.includes("image");
        modelSelect.append(h("option", { value: model.name, text: `${model.name}${vision ? " · vision" : ""}` }));
      }
      const best = models.find((m) => (m.capabilities || []).some((c) => ["vision", "image"].includes(c)));
      if (best) modelSelect.value = best.name;
      modelHint.textContent = best ? "Wybrano model deklarujący vision." : "Żaden model nie deklaruje capability vision — analiza może się nie powieść.";
    } catch (err) { errorBox.replaceChildren(errorPanel(err)); }
  };
  ocrBtn.addEventListener("click", async () => {
    if (!imageData) { showError(errorBox, "Najpierw wklej lub wybierz obraz."); return; }
    ocrBtn.disabled = true; resultBox.replaceChildren(h("div", { class: "loading", text: "OCR" }));
    try {
      const data = await api.post("/api/vision/ocr", { image: imageData, name: imageName });
      const text = data?.text ?? data?.result ?? data?.output ?? pretty(data);
      resultBox.replaceChildren(card("OCR", h("div", { class: "col" },
        h("div", { class: "row end" }, h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Kopiuj", onclick: () => copyText(String(text)) })),
        h("pre", { class: "out", text: String(text) }))));
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { ocrBtn.disabled = false; }
  });
  analyzeBtn.addEventListener("click", async () => {
    if (!imageData) { showError(errorBox, "Najpierw wklej lub wybierz obraz."); return; }
    if (!modelSelect.value) { showError(errorBox, "Wybierz model vision."); return; }
    analyzeBtn.disabled = true; resultBox.replaceChildren(h("div", { class: "loading", text: "Analiza modelem" }));
    try {
      const data = await api.post("/v1/images/analyze", { model: modelSelect.value, image: imageData, prompt: prompt.value.trim() || "Opisz obraz." }, { timeout: 300000 });
      const text = data?.text ?? data?.content ?? data?.choices?.[0]?.message?.content ?? data?.output ?? pretty(data);
      resultBox.replaceChildren(card("Analiza", h("div", { class: "col" },
        h("div", { class: "row end" }, h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Kopiuj", onclick: () => copyText(String(text)) })),
        h("div", { class: "result-text", text: String(text) }))));
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { analyzeBtn.disabled = false; }
  });
  await reloadModels();
}

/* ------------------------------------------------------------------ search */
function normalizeSearchResults(data) {
  return asList(data, "results", "hits", "items").map((r) => ({
    title: r.title || r.name || r.url || "bez tytułu",
    url: r.url || r.link || r.href || "",
    snippet: r.snippet || r.description || r.text || "",
  }));
}
async function viewSearch(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const query = h("input", { type: "search", placeholder: "Czego szukasz? np. Rust sqlite WAL mode" });
  const limit = h("input", { type: "number", min: "1", max: "20", value: "8" });
  const btn = h("button", { class: "btn btn-primary", type: "button", text: "Szukaj" });
  const out = h("div", {});
  view.replaceChildren(
    pageHead("Search", "Wyszukiwanie web i pobieranie stron; wyniki można zapisać w pamięci.", null),
    errorBox,
    card("Zapytanie", h("div", { class: "col" },
      h("div", { class: "path-row" }, field("Fraza", query), h("div", { style: { width: "110px" } }, field("Limit", limit)), btn))),
    resultBox,
    sectionTitle("Wyniki"),
    out);
  const runSearch = async () => {
    const q = query.value.trim();
    if (!q) { showError(errorBox, "Podaj frazę do wyszukania."); return; }
    btn.disabled = true; errorBox.replaceChildren(); out.replaceChildren(h("div", { class: "loading", text: "Szukam" }));
    try {
      const data = await api.post("/api/search/web", { query: q, limit: Number(limit.value) || 8, max_results: Number(limit.value) || 8 }, { timeout: 120000 });
      const results = normalizeSearchResults(data);
      if (!results.length) { out.replaceChildren(emptyState("Brak wyników", "Zmień frazę lub sprawdź konfigurację wyszukiwania w Settings.")); return; }
      out.replaceChildren(h("div", { class: "card" }, results.map((hit) => {
        const fetchBtn = h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Pobierz stronę" });
        const saveBtn = h("button", { class: "btn btn-sm btn-blue", type: "button", text: "Zapisz w pamięci" });
        fetchBtn.addEventListener("click", async () => {
          fetchBtn.disabled = true;
          try {
            const page = await api.post("/api/search/fetch", { url: hit.url }, { timeout: 120000 });
            const text = typeof page === "string" ? page : (page.text ?? page.content ?? page.markdown ?? pretty(page));
            openModal({
              title: page.title || hit.title, wide: true,
              body: h("div", { class: "col" },
                h("p", { class: "mono tiny", text: hit.url }),
                h("pre", { class: "out", text: String(text) }),
                h("div", { class: "row end" }, h("button", { class: "btn btn-sm", type: "button", text: "Kopiuj treść", onclick: () => copyText(String(text)) }))),
              actions: [{ label: "Zamknij" }],
            });
          } catch (err) { toast(errorMessage(err), "error"); }
          finally { fetchBtn.disabled = false; }
        });
        saveBtn.addEventListener("click", async () => {
          saveBtn.disabled = true;
          try {
            await api.post("/api/memory", { scope: "research", key: hit.title, content: `${hit.url}\n\n${hit.snippet}`, tags: "web,search", importance: 0.5 });
            toast("Zapisano wynik do pamięci (scope: research)", "ok");
          } catch (err) { toast(errorMessage(err), "error"); }
          finally { saveBtn.disabled = false; }
        });
        return h("div", { class: "search-hit" },
          h("h4", { text: hit.title }),
          h("a", { class: "url", href: hit.url, target: "_blank", rel: "noopener noreferrer", text: hit.url }),
          h("p", { text: hit.snippet }),
          h("div", { class: "row", style: { marginTop: "7px" } }, fetchBtn, saveBtn));
      })));
    } catch (err) { out.replaceChildren(errorPanel(err)); }
    finally { btn.disabled = false; }
  };
  btn.addEventListener("click", runSearch);
  query.addEventListener("keydown", (ev) => { if (ev.key === "Enter") runSearch(); });
  out.replaceChildren(emptyState("Gotowe do wyszukiwania", "Wyniki pochodzą z providera ustawionego w Settings. Pobrane strony są tylko wyświetlane — nie są automatycznie zapisywane."));
}

/* ------------------------------------------------------------------ memory */
async function viewMemory(view, ctx) {
  let scopes = [];
  let items = [];
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const scopeSelect = h("select", {});
  const query = h("input", { type: "search", placeholder: "Szukaj w pamięci…" });
  const listBox = h("div", {});
  const addScope = h("input", { type: "text", list: "memory-scopes", placeholder: "research" });
  const addKey = h("input", { type: "text", placeholder: "klucz / tytuł" });
  const addContent = h("textarea", { rows: "3", placeholder: "Treść notatki…" });
  const addTags = h("input", { type: "text", placeholder: "tag1, tag2" });
  const addImportance = h("input", { type: "number", min: "0", max: "1", step: "0.1", value: "0.5" });
  const addBtn = h("button", { class: "btn btn-primary", type: "button", text: "Dodaj do pamięci" });
  const datalist = h("datalist", { id: "memory-scopes" });
  const scopesBox = h("div", { class: "chips" });

  view.replaceChildren(
    pageHead("Memory", "Trwała pamięć w scope'ach: przeglądanie, wyszukiwanie, dodawanie i usuwanie.", null),
    errorBox,
    h("div", { class: "grid wide" },
      card("Dodaj wpis", h("div", { class: "col" },
        h("div", { class: "form-grid" }, field("Scope", addScope), field("Klucz", addKey), field("Tagi", addTags), field("Ważność (0–1)", addImportance)),
        field("Treść", addContent),
        h("div", { class: "form-actions" }, addBtn))),
      card("Scope'y", h("div", { class: "col" }, h("p", { class: "muted small", text: "Kliknij scope, aby filtrować." }), scopesBox))),
    resultBox,
    h("div", { class: "row" }, h("div", { class: "field", style: { minWidth: "180px" } }, h("span", { text: "Scope" }), scopeSelect), h("div", { class: "grow" }, field("Szukaj", query))),
    h("div", { style: { height: "12px" } }), listBox, datalist);

  const loadScopes = async () => {
    try {
      const data = await api.get("/api/memory/scopes");
      scopes = asList(data, "scopes").map((s) => (typeof s === "string" ? { name: s, count: null } : { ...s, name: s.name || s.scope || s.id }));
      scopeSelect.replaceChildren(h("option", { value: "", text: "wszystkie" }), ...scopes.map((s) => h("option", { value: s.name, text: `${s.name}${s.count !== null && s.count !== undefined ? ` (${s.count})` : ""}` })));
      datalist.replaceChildren(...scopes.map((s) => h("option", { value: s.name })));
      scopesBox.replaceChildren(...scopes.map((s) => {
        const chip = h("button", { class: "btn btn-sm", type: "button", text: `${s.name}${s.count !== null && s.count !== undefined ? ` · ${s.count}` : ""}` });
        chip.addEventListener("click", () => { scopeSelect.value = s.name; loadItems(); });
        return chip;
      }));
      if (!scopes.length) scopesBox.replaceChildren(h("span", { class: "muted small", text: "Brak scope'ów. Pierwszy wpis utworzy scope." }));
    } catch (err) { scopesBox.replaceChildren(errorPanel(err)); }
  };
  const loadItems = async () => {
    listBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie pamięci" }));
    const params = new URLSearchParams();
    if (scopeSelect.value) params.set("scope", scopeSelect.value);
    if (query.value.trim()) params.set("q", query.value.trim());
    try {
      const data = await api.get(`/api/memory?${params.toString()}`);
      items = asList(data, "items", "memory", "entries");
      errorBox.replaceChildren();
      render();
    } catch (err) { listBox.replaceChildren(errorPanel(err)); }
  };
  const render = () => {
    if (!items.length) {
      listBox.replaceChildren(emptyState("Pamięć jest pusta", "Dodaj notatkę powyżej lub zapisz wynik wyszukiwania z sekcji Search. CLI: komaros memory add."));
      return;
    }
    listBox.replaceChildren(table(["Scope", "Klucz", "Treść", "Tagi", { label: "Ważność", num: true }, "Aktualizacja", "Akcje"], items.map((item) => {
      const show = h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Pokaż" });
      const del = h("button", { class: "btn btn-sm btn-danger", type: "button", text: "Usuń" });
      show.addEventListener("click", () => openModal({ title: item.key || "Wpis pamięci", wide: true, body: h("div", { class: "col" }, h("div", { class: "chips" }, badge(item.scope || "—", "blue"), ...(String(item.tags || "").split(",").filter(Boolean).map((t) => badge(t.trim())))), h("pre", { class: "out", text: item.content || "" })), actions: [{ label: "Zamknij" }] }));
      del.addEventListener("click", async () => {
        const ok = await confirmAction({ title: "Usunąć wpis pamięci?", message: `„${item.key || item.id}” zostanie usunięty.`, confirmLabel: "Usuń", checkboxLabel: "Potwierdzam usunięcie wpisu" });
        if (!ok) return;
        try { await api.delete(`/api/memory/${encodeURIComponent(item.id)}`); toast("Wpis usunięty", "ok"); await loadItems(); }
        catch (err) { toast(errorMessage(err), "error"); }
      });
      return [
        badge(item.scope || "—", "blue"),
        h("strong", { text: item.key || "—" }),
        h("span", { class: "muted small", text: oneLine(item.content || "", 100) }),
        h("span", { class: "tiny mono", text: item.tags || "—" }),
        { text: fmtNum(item.importance ?? 0, 2), class: "num" },
        { text: fmtDate(item.updated_at || item.created_at), class: "num small" },
        h("div", { class: "actions" }, show, del),
      ];
    })));
  };
  addBtn.addEventListener("click", async () => {
    if (!addScope.value.trim() || !addKey.value.trim() || !addContent.value.trim()) { showError(resultBox, "Scope, klucz i treść są wymagane."); return; }
    addBtn.disabled = true; resultBox.replaceChildren();
    try {
      await api.post("/api/memory", {
        scope: addScope.value.trim(), key: addKey.value.trim(), content: addContent.value,
        tags: addTags.value.trim(), importance: Number(addImportance.value) || 0.5,
      });
      resultBox.replaceChildren(h("div", { class: "notice ok", text: "Wpis dodany do pamięci." }));
      addKey.value = ""; addContent.value = ""; addTags.value = "";
      await loadScopes(); await loadItems();
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { addBtn.disabled = false; }
  });
  scopeSelect.addEventListener("change", loadItems);
  let searchTimer = null;
  query.addEventListener("input", () => { clearTimeout(searchTimer); searchTimer = setTimeout(loadItems, 300); });
  onCleanup(() => clearTimeout(searchTimer));
  await loadScopes();
  await loadItems();
}

/* --------------------------------------------------------------------- api */
const API_DOCS = {
  "Auth": [["POST", "/api/auth/login", "login → token, role"], ["GET", "/api/auth/me", "bieżący użytkownik"], ["POST", "/api/auth/logout", "unieważnienie sesji"]],
  "System": [["GET", "/v1/system/status", "status i liczniki"], ["GET", "/v1/system/hardware", "snapshot sprzętu"], ["GET", "/v1/system/logs?limit=300", "logi"], ["GET", "/v1/system/audit", "audyt"], ["GET", "/openapi.json", "specyfikacja OpenAPI"]],
  "Chat / AI": [["POST", "/v1/chat/completions", "OpenAI-compatible, stream:true"], ["GET", "/api/models", "modele"], ["POST", "/api/models/import", "import ścieżki"], ["POST", "/api/models/pull", "pull Ollama → job"], ["POST", "/api/models/activate", "aktywny model"], ["POST", "/api/models/{name}/verify", "weryfikacja"], ["POST", "/api/models/{name}/load", "załadowanie"], ["POST", "/api/models/{name}/unload", "wyładowanie"], ["GET", "/api/models/profiles", "profile modeli"]],
  "Sesje": [["GET", "/api/sessions", "lista sesji"], ["POST", "/api/sessions", "nowa sesja"], ["GET", "/api/sessions/{id}/messages", "wiadomości"]],
  "Agenci": [["GET", "/v1/agents", "aktywni agenci"], ["GET", "/api/agents", "konfiguracja"], ["POST", "/api/agents", "utwórz"], ["PATCH", "/api/agents/{id}", "edytuj"], ["GET", "/api/agents/roles", "role"], ["POST", "/v1/agents/run", "uruchom zadanie"]],
  "Joby": [["GET", "/v1/jobs", "kolejka i historia"], ["GET", "/v1/jobs/{id}", "szczegóły + events"], ["POST", "/api/jobs/{id}/cancel", "anulowanie"]],
  "Code": [["POST", "/api/code/map", "mapa architektury"], ["POST", "/api/code/search", "symbole"], ["POST", "/api/code/read", "podgląd pliku"], ["POST", "/api/code/impact", "analiza wpływu"], ["POST", "/api/code/test", "testy"], ["POST", "/api/code/edit", "edycja z confirm"]],
  "Narzędzia": [["GET", "/v1/tools", "katalog"], ["POST", "/v1/tools/run", "wykonanie"], ["GET", "/api/tools/profiles", "profile"], ["POST", "/api/tools/install", "instalacja (dry_run)"], ["GET", "/api/tools/history", "historia"], ["GET", "/api/tools/kali/categories", "kategorie Kali"]],
  "Pliki / Media": [["POST", "/api/files/upload", "{name,data_base64}"], ["GET", "/api/files", "lista"], ["GET", "/api/files/{id}/text", "podgląd"], ["DELETE", "/api/files/{id}", "usuń"], ["POST", "/api/vision/ocr", "OCR"], ["POST", "/v1/images/analyze", "analiza obrazu"]],
  "Pamięć / Search": [["GET", "/api/memory/scopes", "scope'y"], ["GET", "/api/memory?scope=&q=", "lista"], ["POST", "/api/memory", "dodaj"], ["DELETE", "/api/memory/{id}", "usuń"], ["POST", "/api/search/web", "wyszukiwanie"], ["POST", "/api/search/fetch", "pobierz stronę"]],
  "Sprzęt / energia": [["GET", "/api/system/compute-mode", "tryb obliczeń"], ["PUT", "/api/system/compute-mode", "zmień tryb"], ["POST", "/v1/system/gpu/plan", "plan instalacji GPU"], ["GET", "/v1/system/power", "profil i progi"], ["PUT", "/v1/system/power", "zmień profil"], ["GET", "/v1/system/tailscale", "Tailscale"], ["POST", "/v1/system/tailscale/install", "instalacja"], ["POST", "/v1/system/update/check", "aktualizacje"], ["POST", "/v1/system/backup", "backup"], ["POST", "/v1/system/restore", "restore"]],
  "Admin": [["GET", "/api/settings", "konfiguracja"], ["PUT", "/api/settings", "zapis"], ["GET", "/api/tokens", "tokeny"], ["POST", "/api/tokens", "nowy token (raz)"], ["POST", "/api/tokens/{id}/revoke", "revoke"], ["GET", "/api/skills", "skille"], ["POST", "/api/skills/import", "import"], ["PATCH", "/api/skills/{id}", "włącz/wyłącz"], ["DELETE", "/api/skills/{id}", "usuń"]],
};
async function viewApi(view, ctx) {
  let tokens = [];
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const tokenBox = h("div", {});
  const label = h("input", { type: "text", placeholder: "np. integracja-homeassistant" });
  const role = h("select", {}, ["user", "admin"].map((r) => h("option", { value: r, text: r })));
  const createBtn = h("button", { class: "btn btn-primary", type: "button", text: "Utwórz token" });
  view.replaceChildren(
    pageHead("API", "HTTP API, tokeny i integracje. OpenAI-compatible na /v1.", h("a", { class: "btn btn-sm", href: "/openapi.json", target: "_blank", rel: "noopener", text: "OpenAPI JSON" })),
    errorBox,
    h("div", { class: "grid wide" },
      card("Nowy token API", h("div", { class: "col" },
        h("p", { class: "muted small", text: "Token jest pokazywany tylko raz. Przechowuj go jak hasło." }),
        h("div", { class: "form-grid" }, field("Etykieta", label), field("Rola", role)),
        h("div", { class: "form-actions" }, createBtn))),
      card("Przykład curl", h("div", { class: "col" },
        h("p", { class: "muted small", text: "Endpoint zgodny z OpenAI Chat Completions:" }),
        h("pre", { class: "out", text: `curl ${location.origin}/v1/chat/completions \\\n  -H "Authorization: Bearer $KOMAROS_TOKEN" \\\n  -H "Content-Type: application/json" \\\n  -d '{"model":"twoj-model","messages":[{"role":"user","content":"Cześć"}]}'` }),
        h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Kopiuj curl", onclick: () => copyText(`curl ${location.origin}/v1/chat/completions -H "Authorization: Bearer $KOMAROS_TOKEN" -H "Content-Type: application/json" -d '{"model":"twoj-model","messages":[{"role":"user","content":"Cześć"}]}'`) })))),
    resultBox,
    sectionTitle("Tokeny"),
    tokenBox,
    sectionTitle("Dokumentacja endpointów"),
    h("div", { class: "api-docs" }, Object.entries(API_DOCS).map(([group, endpoints]) => card(group, h("div", {}, endpoints.map(([method, path, desc]) =>
      h("div", { class: "endpoint" }, h("span", { class: `method ${method.toLowerCase()}`, text: method }), h("span", { class: "p", text: path }), h("span", { class: "muted tiny grow", text: desc }))))))));

  const loadTokens = async () => {
    tokenBox.replaceChildren(h("div", { class: "loading", text: "Wczytywanie tokenów" }));
    try {
      const data = await api.get("/api/tokens");
      tokens = asList(data, "tokens");
      renderTokens();
    } catch (err) { tokenBox.replaceChildren(errorPanel(err)); }
  };
  const renderTokens = () => {
    if (!tokens.length) { tokenBox.replaceChildren(emptyState("Brak tokenów", "Utwórz token powyżej. Tokeny są przechowywane jako hash — wartość jawna istnieje tylko w chwili utworzenia.")); return; }
    tokenBox.replaceChildren(table(["Etykieta", "Rola", "Utworzono", "Ostatnie użycie", "Status", "Akcje"], tokens.map((token) => {
      const revoke = h("button", { class: "btn btn-sm btn-danger", type: "button", text: "Revoke", disabled: !!token.revoked });
      revoke.addEventListener("click", async () => {
        const ok = await confirmAction({ title: "Unieważnić token?", message: `Token „${token.label}” przestanie działać natychmiast.`, confirmLabel: "Revoke", checkboxLabel: "Potwierdzam unieważnienie tokenu" });
        if (!ok) return;
        try { await api.post(`/api/tokens/${encodeURIComponent(token.id)}/revoke`, {}); toast("Token unieważniony", "ok"); await loadTokens(); }
        catch (err) { toast(errorMessage(err), "error"); }
      });
      return [
        h("strong", { text: token.label || "—" }),
        badge(token.role || "user", "blue"),
        { text: fmtDate(token.created_at), class: "num small" },
        { text: token.last_used ? fmtDate(token.last_used) : "nigdy", class: "num small" },
        statusBadge(token.revoked ? "revoked" : "active"),
        h("div", { class: "actions" }, revoke),
      ];
    })));
  };
  createBtn.addEventListener("click", async () => {
    createBtn.disabled = true; resultBox.replaceChildren();
    try {
      const data = await api.post("/api/tokens", { label: label.value.trim() || "token", role: role.value });
      const token = data?.token || data?.plaintext || data?.value;
      if (!token) throw new ApiError("API nie zwróciło wartości tokenu.", { code: "bad_response" });
      resultBox.replaceChildren();
      const close = openModal({
        title: "Token utworzony — skopiuj teraz",
        body: h("div", { class: "col" },
          h("div", { class: "notice", text: "Ta wartość nie będzie ponownie pokazana. Zapisz ją w bezpiecznym miejscu." }),
          h("div", { class: "token-reveal", text: token }),
          h("div", { class: "row" }, h("button", { class: "btn btn-sm", type: "button", text: "Kopiuj token", onclick: () => copyText(token) }),
            h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Zamknij", onclick: () => close() }))),
        actions: [{ label: "Zamknij" }],
      });
      label.value = "";
      await loadTokens();
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { createBtn.disabled = false; }
  });
  await loadTokens();
}

/* ---------------------------------------------------------------- hardware */
function computeModeSelect(value, onSave) {
  const select = h("select", {}, ["AUTO", "CPU", "GPU", "HYBRID"].map((mode) => h("option", { value: mode, text: mode, selected: String(value || "").toUpperCase() === mode })));
  const btn = h("button", { class: "btn btn-primary", type: "button", text: "Zapisz tryb" });
  const out = h("div", {});
  btn.addEventListener("click", async () => {
    btn.disabled = true; out.replaceChildren();
    try {
      await api.put("/api/system/compute-mode", { mode: select.value });
      out.replaceChildren(h("div", { class: "notice ok", text: `Tryb obliczeń: ${select.value}.` }));
      if (onSave) await onSave(select.value);
    } catch (err) { out.replaceChildren(errorPanel(err)); }
    finally { btn.disabled = false; }
  });
  return { node: h("div", { class: "col" }, field("Tryb obliczeń", select), h("div", { class: "form-actions" }, btn), out), select };
}
function offloadEstimate(hw) {
  const mem = hw.memory || {};
  const gpus = asList(hw.gpus);
  const freeRam = toNum(mem.available_mb ?? (toNum(mem.total_mb) - toNum(mem.used_mb)));
  const totalVram = gpus.reduce((sum, g) => sum + toNum(g.vram_total_mb) - toNum(g.vram_used_mb), 0);
  const usableVram = Math.max(0, Math.floor(totalVram * 0.85));
  const reserve = 1024;
  const layers = Math.floor(usableVram / 150);
  let recommendation = "CPU";
  if (usableVram > 1024) recommendation = freeRam > 4096 ? "HYBRID" : "GPU";
  return {
    recommendation,
    usableVram,
    freeRam,
    layers,
    text: `Szacowany offload: ${layers} warstw (~150 MB/warstwa) na GPU, ${fmtMB(usableVram)} wolnego VRAM, rezerwa RAM ${reserve} MB.`,
    caveat: "To lokalna heurystyka na podstawie snapshotu. Wiążący plan offloadu zwraca backend modelu.",
  };
}
async function viewHardware(view, ctx) {
  const errorBox = h("div", {});
  const content = h("div", {});
  const refreshBtn = h("button", { class: "btn btn-sm", type: "button", text: "Odśwież" });
  const modeBox = h("div", {});
  view.replaceChildren(pageHead("Hardware", "Pełny snapshot sprzętu, tryb obliczeń i plan offloadu.", refreshBtn), errorBox, modeBox, content);
  let mode = "AUTO";
  try {
    const modeData = await api.get("/api/system/compute-mode");
    mode = (typeof modeData === "string" ? modeData : modeData?.mode) || "AUTO";
  } catch (err) { modeBox.append(errorPanel(err)); }
  const modeControl = computeModeSelect(mode);
  modeBox.append(card("Tryb obliczeń", modeControl.node));
  const load = async () => {
    content.replaceChildren(h("div", { class: "loading", text: "Wczytuję snapshot sprzętu" }));
    try {
      const hw = await api.get("/v1/system/hardware");
      errorBox.replaceChildren();
      render(hw);
    } catch (err) { content.replaceChildren(errorPanel(err)); }
  };
  const render = (hw) => {
    const cpu = hw.cpu || {};
    const mem = hw.memory || {};
    const gpus = asList(hw.gpus);
    const disks = asList(hw.disks);
    const net = hw.network || {};
    const battery = hw.battery || {};
    const estimate = offloadEstimate(hw);
    content.replaceChildren(
      h("div", { class: "grid wide" },
        card("System", h("div", {},
          statLine("Host", hw.hostname || "—"), statLine("OS", hw.os || "—"), statLine("Kernel", hw.kernel || "—"),
          statLine("Uptime", fmtDuration(hw.uptime_secs)), statLine("Snapshot", fmtDate(hw.taken_at)),
          statLine("Load avg", (hw.load_average || []).map((v) => fmtNum(v, 2)).join(" / ") || "—"))),
        card("CPU", h("div", {},
          statLine("Model", cpu.model || "—"),
          statLine("Rdzenie", `${cpu.physical_cores ?? "—"} fiz. / ${cpu.logical_cores ?? "—"} log.`),
          statLine("Taktowanie", cpu.frequency_mhz ? `${fmtNum(cpu.frequency_mhz)} MHz` : "—"),
          statLine("Użycie", cpu.usage_percent !== undefined ? fmtPct(cpu.usage_percent, 1) : "—"),
          statLine("Temperatura", cpu.temperature_c !== undefined ? `${fmtNum(cpu.temperature_c, 1)} °C` : "—"),
          statLine("SIMD", asList(cpu, "simd").join(", ") || "—"))),
        card("Pamięć", h("div", {},
          statLine("RAM", `${fmtMB(mem.used_mb)} / ${fmtMB(mem.total_mb)}`),
          meter(toNum(mem.total_mb) ? (toNum(mem.used_mb) / toNum(mem.total_mb)) * 100 : 0),
          statLine("Wolne", fmtMB(mem.available_mb)),
          statLine("Swap", `${fmtMB(mem.swap_used_mb)} / ${fmtMB(mem.swap_total_mb)}`))),
        card("Bateria", battery.present ? h("div", {},
          statLine("Poziom", fmtPct(battery.percent, 0)), meter(battery.percent, battery.percent < 20 ? "bad" : ""),
          statLine("Ładowanie", battery.charging ? "tak" : "nie"),
          statLine("Zdrowie", battery.health_percent !== undefined ? fmtPct(battery.health_percent, 0) : "—"),
          statLine("Pobór", battery.power_draw_w !== undefined ? `${fmtNum(battery.power_draw_w, 1)} W` : "—")) : h("p", { class: "muted small", text: "Brak baterii — urządzenie stacjonarne lub brak sensora." }))),
      sectionTitle("GPU"),
      gpus.length ? table(["#", "Karta", "Vendor", "VRAM", "Użycie", "Temp.", "Sterownik", "Compute"], gpus.map((g) => [
        { text: String(g.index ?? 0), class: "num" }, g.name || "—", g.vendor || "—",
        { text: `${fmtMB(g.vram_used_mb)} / ${fmtMB(g.vram_total_mb)}`, class: "num" },
        { text: fmtPct(g.utilisation_percent, 1), class: "num" },
        { text: g.temperature_c !== undefined ? `${fmtNum(g.temperature_c, 1)}°C` : "—", class: "num" },
        g.driver_version || "—", asList(g, "compute_backends").join(", ") || "—",
      ])) : emptyState("Brak GPU", "Nie wykryto kart graficznych. Sprawdź sterowniki w sekcji GPU."),
      sectionTitle("Plan offloadu"),
      card("Rekomendacja (lokalna)", h("div", { class: "col" },
        h("div", { class: "row between" }, h("div", { class: "metric blue", text: estimate.recommendation }), badge(`~${estimate.layers} warstw`, "mint")),
        statLine("Wolny VRAM (85%)", fmtMB(estimate.usableVram)),
        statLine("Wolny RAM", fmtMB(estimate.freeRam)),
        h("p", { class: "muted small", text: estimate.text }),
        h("div", { class: "notice info", text: estimate.caveat }),
        h("div", { class: "form-actions" }, h("a", { class: "btn btn-sm", href: "#/gpu", text: "Plan instalacji GPU" })))),
      sectionTitle("Dyski"),
      disks.length ? table(["Nazwa", "Mount", "Typ", "Rozmiar", "Wolne"], disks.map((d) => [d.name || "—", d.mount || "—", d.kind || (d.removable ? "removable" : "—"), { text: fmtMB(d.total_mb), class: "num" }, { text: fmtMB(d.available_mb), class: "num" }])) : h("p", { class: "muted small", text: "Brak danych o dyskach." }),
      sectionTitle("Sieć"),
      asList(net, "interfaces").length ? table(["Interfejs", "Adresy", "Up", "Prędkość"], asList(net, "interfaces").map((i) => [
        i.name || "—", asList(i, "addresses").join(", ") || "—", i.up ? badge("up", "mint") : badge("down", "bad"),
        { text: i.speed_mbps ? `${fmtNum(i.speed_mbps)} Mb/s` : "—", class: "num" },
      ])) : h("p", { class: "muted small", text: "Brak interfejsów sieciowych w snapshocie." }));
  };
  refreshBtn.addEventListener("click", load);
  await load();
}

/* --------------------------------------------------------------------- gpu */
function planReady(plan) {
  return Boolean(plan && (plan.ready === true || plan.executable === true || plan.ready_to_execute === true || plan.can_execute === true));
}
async function viewGpu(view, ctx) {
  const errorBox = h("div", {});
  const content = h("div", {});
  const plans = new Map();
  const refreshBtn = h("button", { class: "btn btn-sm", type: "button", text: "Odśwież" });
  view.replaceChildren(pageHead("GPU", "Karty, sterowniki i plan instalacji. Wykonanie wyłącznie dla gotowego planu z API.", refreshBtn), errorBox, content);

  const planBody = (gpu, plan, planBox) => {
    planBox.replaceChildren();
    if (!plan) {
      planBox.append(h("p", { class: "muted small", text: "Kliknij „Plan instalacji”, aby zapytać backend o sterowniki i komendy." }));
      return;
    }
    const warnings = asList(plan, "warnings");
    const steps = plan.steps || plan.commands || plan.actions;
    const ready = planReady(plan);
    const execute = h("button", { class: "btn btn-danger", type: "button", text: "Wykonaj plan", hidden: !ready });
    execute.addEventListener("click", async () => {
      const ok = await confirmAction({
        title: "Wykonać plan instalacji GPU?",
        message: "Operacja może instalować pakiety systemowe i wymagać restartu. Backend zgłosił gotowy plan.",
        confirmLabel: "Wykonaj", requireText: "GPU",
        details: h("pre", { class: "out", text: pretty(plan) }),
        checkboxLabel: "Potwierdzam wykonanie planu na tym systemie",
      });
      if (!ok) return;
      execute.disabled = true;
      try {
        const result = await api.post("/v1/system/gpu/execute", { plan_id: plan.id || plan.plan_id, plan, gpu: gpu.index, confirm: true }, { timeout: 600000 });
        planBox.prepend(h("div", { class: "notice ok", text: result?.message || "Plan wykonany." }), outputNode(result));
        toast("Plan GPU wykonany", "ok");
      } catch (err) { planBox.prepend(errorPanel(err)); }
      finally { execute.disabled = false; }
    });
    planBox.append(
      h("div", { class: "row between" }, h("div", {}, h("strong", { text: `Plan dla ${gpu.name || `GPU ${gpu.index}`}` }), h("p", { class: "muted small", text: plan.summary || plan.description || "" })), ready ? badge("gotowy", "mint") : badge("zablokowany", "warn")),
      warnings.length ? h("div", { class: "notice", text: warnings.map((w) => (typeof w === "string" ? w : w.message || pretty(w))).join(" · ") }) : null,
      steps ? h("pre", { class: "out", text: pretty(steps) }) : null,
      !ready ? h("div", { class: "notice info", text: "API nie zwróciło gotowego planu (ready/executable). Wykonanie jest zablokowane." }) : null,
      h("div", { class: "form-actions" }, execute, h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Pokaż JSON", onclick: () => openModal({ title: "Plan GPU (JSON)", wide: true, body: h("pre", { class: "out", text: pretty(plan) }), actions: [{ label: "Zamknij" }] }) })));
  };
  const render = (hw) => {
    const gpus = asList(hw.gpus);
    if (!gpus.length) {
      content.replaceChildren(emptyState("Brak wykrytego GPU", "KomarOS nie widzi karty graficznej. Sprawdź sterowniki i uprawnienia; możesz uruchomić plan instalacji po wykryciu sprzętu."));
      return;
    }
    content.replaceChildren(h("div", { class: "grid wide" }, gpus.map((gpu) => {
      const planBox = h("div", { class: "col", style: { marginTop: "10px" } });
      const planBtn = h("button", { class: "btn btn-blue", type: "button", text: "Plan instalacji" });
      const total = toNum(gpu.vram_total_mb);
      const used = toNum(gpu.vram_used_mb);
      planBtn.addEventListener("click", async () => {
        planBtn.disabled = true; planBox.replaceChildren(h("div", { class: "loading", text: "Pobieram plan" }));
        try {
          const data = await api.post("/v1/system/gpu/plan", { gpu: gpu.index ?? 0, index: gpu.index ?? 0, vendor: gpu.vendor });
          const plan = data.plan || data;
          plans.set(gpu.index ?? 0, plan);
          planBody(gpu, plan, planBox);
        } catch (err) { planBox.replaceChildren(errorPanel(err)); }
        finally { planBtn.disabled = false; }
      });
      return card(gpu.name || `GPU ${gpu.index ?? 0}`, h("div", { class: "col" },
        h("div", { class: "row between" }, badge(gpu.vendor || "unknown", "blue"), gpu.problem ? badge("problem", "bad") : statusBadge("ready")),
        statLine("VRAM", `${fmtMB(used)} / ${fmtMB(total)}`), meter(total ? (used / total) * 100 : 0),
        statLine("Użycie", `${fmtNum(gpu.utilisation_percent, 1)}%`),
        statLine("Temperatura", gpu.temperature_c !== undefined ? `${fmtNum(gpu.temperature_c, 1)} °C` : "—"),
        statLine("Sterownik", gpu.driver_version || "—"),
        statLine("Compute capability", gpu.compute_capability || "—"),
        statLine("Backendy", asList(gpu, "compute_backends").join(", ") || "—"),
        gpu.problem ? h("div", { class: "notice", text: gpu.problem }) : null,
        h("div", { class: "form-actions" }, planBtn), planBox), { class: "hover" });
    })));
  };
  const load = async () => {
    content.replaceChildren(h("div", { class: "loading", text: "Wczytuję GPU" }));
    try { const hw = await api.get("/v1/system/hardware"); errorBox.replaceChildren(); render(hw); }
    catch (err) { content.replaceChildren(errorPanel(err)); }
  };
  refreshBtn.addEventListener("click", load);
  await load();
}

/* ------------------------------------------------------------------- power */
function normalizePowerProfile(value) {
  if (value && typeof value === "object") return String(value.name || value.profile || value.mode || "—");
  return String(value || "—");
}
async function viewPower(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const content = h("div", {});
  const refreshBtn = h("button", { class: "btn btn-sm", type: "button", text: "Odśwież" });
  view.replaceChildren(pageHead("Power", "Profil energii, progi i zachowanie przy niskiej baterii.", refreshBtn), errorBox, resultBox, content);
  let current = null;

  const render = (power) => {
    current = power;
    const battery = power.battery || {};
    const thresholds = power.thresholds || {
      normal_percent: power.normal_percent, saver_percent: power.saver_percent,
      conserve_percent: power.conserve_percent, critical_percent: power.critical_percent,
      shutdown_percent: power.shutdown_percent,
    };
    const profile = normalizePowerProfile(power.profile || power.mode);
    const profileValues = ["NORMAL", "SAVER", "CONSERVE", "CRITICAL"];
    if (profile !== "—" && !profileValues.includes(profile.toUpperCase())) profileValues.unshift(profile);
    const profileSelect = h("select", {}, profileValues.map((p) => h("option", { value: p, text: p, selected: profile.toUpperCase() === p.toUpperCase() })));
    const saveProfile = h("button", { class: "btn btn-primary", type: "button", text: "Zmień profil" });
    const stopped = asList(power, "stopped_services", "services_stopped");
    if (battery.present) pushHistory("battery", battery.percent);
    const batteryCanvas = h("canvas", { class: "chart tall", dataset: { history: "battery", color: "#7aa2ff" } });

    const thresholdInputs = {};
    for (const [key, label] of [["normal_percent", "Normalny"], ["saver_percent", "Oszczędny"], ["conserve_percent", "Conserve"], ["critical_percent", "Krytyczny"], ["shutdown_percent", "Shutdown"]]) {
      thresholdInputs[key] = h("input", { type: "number", min: "0", max: "100", value: thresholds[key] ?? "", "data-threshold": key });
    }
    const saveThresholds = h("button", { class: "btn btn-blue", type: "button", text: "Zapisz progi" });
    const thresholdOut = h("div", {});
    saveThresholds.addEventListener("click", async () => {
      const values = Object.fromEntries(Object.entries(thresholdInputs).map(([key, input]) => [key, Number(input.value)]));
      if (!(values.critical_percent < values.conserve_percent && values.conserve_percent < values.saver_percent && values.saver_percent < values.normal_percent)) {
        thresholdOut.replaceChildren(errorPanel("Progi muszą spełniać: critical < conserve < saver < normal."));
        return;
      }
      saveThresholds.disabled = true;
      try {
        await api.put("/v1/system/power", { thresholds: values, ...values });
        thresholdOut.replaceChildren(h("div", { class: "notice ok", text: "Progi energii zapisane." }));
        toast("Progi energii zapisane", "ok");
      } catch (err) { thresholdOut.replaceChildren(errorPanel(err)); }
      finally { saveThresholds.disabled = false; }
    });
    saveProfile.addEventListener("click", async () => {
      saveProfile.disabled = true;
      try {
        await api.put("/v1/system/power", { profile: profileSelect.value });
        resultBox.replaceChildren(h("div", { class: "notice ok", text: `Profil energii: ${profileSelect.value}.` }));
        await load(true);
      } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
      finally { saveProfile.disabled = false; }
    });

    content.replaceChildren(
      h("div", { class: "grid wide" },
        card("Profil energii", h("div", { class: "col" },
          h("div", { class: "row between" }, h("div", { class: "metric mint", text: profile }), statusBadge(power.enabled === false ? "disabled" : "active")),
          field("Profil", profileSelect),
          h("div", { class: "form-actions" }, saveProfile),
          statLine("Unload modeli", power.unload_models_on_critical ? "przy krytycznym" : "wyłączone"),
          statLine("Wznowienie na AC", power.resume_on_ac ? "tak" : "nie"))),
        card("Bateria", battery.present ? h("div", { class: "col" },
          h("div", { class: "row between" }, h("div", { class: `metric ${toNum(battery.percent) < 20 ? "bad" : "blue"}`, text: fmtPct(battery.percent, 0) }), badge(battery.charging ? "ładowanie" : "rozładowanie", battery.charging ? "mint" : "warn")),
          meter(battery.percent, toNum(battery.percent) < 20 ? "bad" : ""),
          statLine("Czas do rozładowania", battery.time_to_empty_min ? `${fmtNum(battery.time_to_empty_min)} min` : "—"),
          statLine("Pobór", battery.power_draw_w !== undefined ? `${fmtNum(battery.power_draw_w, 1)} W` : "—"),
          batteryCanvas) : h("div", { class: "col" }, h("div", { class: "metric blue", text: "AC" }), h("p", { class: "muted small", text: "Brak baterii w tym urządzeniu. Profil energii nadal obowiązuje." })))),
      sectionTitle("Progi energii"),
      card("Progi procentowe", h("div", { class: "col" },
        h("div", { class: "form-grid" }, Object.keys(thresholdInputs).map((key) => field(key.replace("_percent", ""), thresholdInputs[key]))),
        h("p", { class: "muted small", text: "Kolejność: critical < conserve < saver < normal. Zmiana progów wymaga zapisu." }),
        h("div", { class: "form-actions" }, saveThresholds), thresholdOut)),
      sectionTitle("Usługi zatrzymane przez profil"),
      stopped.length ? table(["Usługa", "Stan", "Powód"], stopped.map((svc) => {
        const name = typeof svc === "string" ? svc : (svc.service || svc.name || svc.id || "—");
        return [name, statusBadge(typeof svc === "object" ? (svc.running ? "running" : "stopped") : "stopped"), typeof svc === "object" ? (svc.reason || svc.detail || "—") : "profil energii"];
      })) : emptyState("Brak zatrzymanych usług", "Wszystkie usługi działają lub API nie zwróciło listy stopped_services."));
    if (battery.present) drawChart(batteryCanvas, history.battery, { color: "#7aa2ff" });
  };
  const load = async (quiet = false) => {
    if (quiet && content.contains(document.activeElement) && ["INPUT", "SELECT", "TEXTAREA"].includes(document.activeElement.tagName)) return;
    if (!quiet) content.replaceChildren(h("div", { class: "loading", text: "Wczytuję profil energii" }));
    try {
      const raw = await api.get("/v1/system/power");
      const power = firstValue(raw, "power", "data");
      errorBox.replaceChildren();
      render(power && typeof power === "object" ? power : raw);
    } catch (err) { content.replaceChildren(errorPanel(err)); }
  };
  refreshBtn.addEventListener("click", () => load());
  onEvent((ev) => { if (ev.type === "power_profile_changed") load(true); });
  every(10000, () => load(true), true);
}

/* ----------------------------------------------------------------- network */
async function viewNetwork(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const content = h("div", {});
  const refreshBtn = h("button", { class: "btn btn-sm", type: "button", text: "Odśwież" });
  view.replaceChildren(pageHead("Network", "Interfejsy, adresy i zdalny dostęp Tailscale.", refreshBtn), errorBox, resultBox, content);
  let tailscale = {};
  const load = async () => {
    content.replaceChildren(h("div", { class: "loading", text: "Wczytuję sieć" }));
    const [tsRes, hwRes] = await Promise.allSettled([api.get("/v1/system/tailscale"), api.get("/v1/system/hardware")]);
    if (tsRes.status === "fulfilled") {
      const raw = firstValue(tsRes.value, "tailscale", "data");
      tailscale = raw && typeof raw === "object" ? raw : {};
    }
    if (tsRes.status === "rejected" && hwRes.status === "rejected") {
      content.replaceChildren(errorPanel(tsRes.reason));
      return;
    }
    const hw = hwRes.status === "fulfilled" ? hwRes.value : {};
    const net = hw.network || {};
    if (hwRes.status === "fulfilled") tailscale = tailscale.installed !== undefined ? tailscale : (net.tailscale || tailscale);
    const installBtn = h("button", { class: "btn btn-danger", type: "button", text: "Zainstaluj Tailscale", hidden: !!tailscale.installed });
    installBtn.addEventListener("click", async () => {
      const ok = await confirmAction({
        title: "Zainstalować Tailscale?",
        message: "Instalacja zmieni konfigurację sieci i może wymagać uprawnień root. Po instalacji urządzenie trzeba będzie dodać do tailnetu.",
        confirmLabel: "Instaluj Tailscale", requireText: "TAILSCALE",
        checkboxLabel: "Potwierdzam instalację pakietu systemowego",
      });
      if (!ok) return;
      installBtn.disabled = true;
      try {
        const data = await api.post("/v1/system/tailscale/install", { confirm: true });
        resultBox.replaceChildren(h("div", { class: "notice ok", text: data?.message || "Instalacja Tailscale zakończona." }), outputNode(data));
        await load();
      } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
      finally { installBtn.disabled = false; }
    });
    content.replaceChildren(
      h("div", { class: "grid wide" },
        card("Tailscale", h("div", { class: "col" },
          h("div", { class: "row between" }, h("div", { class: "metric blue", text: tailscale.running ? "up" : tailscale.installed ? "off" : "—" }), statusBadge(tailscale.running ? "running" : tailscale.installed ? "stopped" : "niezainstalowany")),
          statLine("Zainstalowany", tailscale.installed ? "tak" : "nie"),
          statLine("IPv4", tailscale.ipv4 || tailscale.ip || "—"),
          statLine("Hostname", tailscale.hostname || "—"),
          statLine("Tailnet", tailscale.tailnet || "—"),
          tailscale.detail ? h("p", { class: "muted small", text: tailscale.detail }) : null,
          h("div", { class: "form-actions" }, installBtn),
          h("p", { class: "muted small", text: "Po instalacji: `tailscale up` i włącz serve w Settings → Tailscale." }))),
        card("Adresy API", h("div", {},
          statLine("Panel", location.origin),
          statLine("Bind", hw.hostname ? hw.hostname : location.hostname),
          statLine("Tailscale serve", tailscale.ipv4 ? `http://${tailscale.ipv4}:8080` : "—")))),
      sectionTitle("Interfejsy"),
      asList(net, "interfaces").length ? table(["Interfejs", "Adresy", "Stan", { label: "Prędkość", num: true }], asList(net, "interfaces").map((iface) => [
        h("strong", { text: iface.name || "—" }),
        asList(iface, "addresses").join(", ") || "—",
        iface.up ? badge("up", "mint") : badge("down", "bad"),
        { text: iface.speed_mbps ? `${fmtNum(iface.speed_mbps)} Mb/s` : "—", class: "num" },
      ])) : emptyState("Brak interfejsów", "GET /v1/system/hardware nie zwróciło network.interfaces."));
    if (tsRes.status === "rejected") errorBox.replaceChildren(errorPanel(tsRes.reason));
    else errorBox.replaceChildren();
  };
  refreshBtn.addEventListener("click", load);
  await load();
}

/* ---------------------------------------------------------------- security */
function settingsWrapper(data) {
  if (data && data.config && typeof data.config === "object") return { raw: data, cfg: data.config, wrapped: "config" };
  if (data && data.settings && typeof data.settings === "object") return { raw: data, cfg: data.settings, wrapped: "settings" };
  return { raw: data || {}, cfg: data || {}, wrapped: null };
}
function settingGet(cfg, path, fallback) { return getPath(cfg, path, fallback); }
function settingSet(cfg, path, value) {
  const parts = String(path).split(".");
  let cur = cfg;
  for (let i = 0; i < parts.length - 1; i += 1) {
    const key = parts[i];
    if (!cur[key] || typeof cur[key] !== "object") cur[key] = {};
    cur = cur[key];
  }
  cur[parts[parts.length - 1]] = value;
}
function settingsInput(path, cfg, opts = {}) {
  const type = opts.type || "text";
  if (type === "checkbox") return h("input", { type: "checkbox", checked: !!settingGet(cfg, path, opts.default || false), "data-path": path });
  if (type === "select") {
    const current = String(settingGet(cfg, path, opts.default ?? ""));
    const options = [...(opts.options || [])];
    if (current && current !== "undefined" && !options.includes(current)) options.unshift(current);
    return h("select", { "data-path": path }, options.map((value) => h("option", { value, text: value, selected: current === String(value) })));
  }
  return h("input", {
    type, "data-path": path, value: settingGet(cfg, path, opts.default ?? ""),
    min: opts.min, max: opts.max, step: opts.step, placeholder: opts.placeholder, spellcheck: "false",
  });
}
function collectSettings(form, cfg) {
  for (const control of form.querySelectorAll("[data-path]")) {
    const path = control.dataset.path;
    let value;
    if (control.type === "checkbox") value = control.checked;
    else if (control.type === "number") {
      value = Number(control.value);
      if (!Number.isFinite(value)) throw new Error(`Pole ${path} musi być liczbą.`);
    } else value = control.value;
    settingSet(cfg, path, value);
  }
  return cfg;
}
function settingsBody(wrapper) {
  if (!wrapper.wrapped) return wrapper.cfg;
  return { ...wrapper.raw, [wrapper.wrapped]: wrapper.cfg };
}
async function loadUsers() {
  try { return { data: await api.get("/api/users") }; }
  catch (err) {
    if (err instanceof ApiError && err.status === 404) {
      try { return { data: await api.get("/v1/system/users") }; }
      catch (next) { return { error: next }; }
    }
    return { error: err };
  }
}
async function viewSecurity(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const settingsBox = h("div", {});
  const usersBox = h("div", {});
  const auditBox = h("div", {});
  view.replaceChildren(pageHead("Security", "Użytkownicy, uprawnienia, audyt i ustawienia bezpieczeństwa.", null), errorBox, resultBox,
    h("div", { class: "grid wide" }, h("div", {}, settingsBox), h("div", {}, usersBox)),
    sectionTitle("Audyt"), auditBox);

  const [settingsRes, auditRes, usersRes] = await Promise.allSettled([api.get("/api/settings"), api.get("/v1/system/audit?limit=200"), loadUsers()]);
  if (!ctx.alive()) return;
  const audit = auditRes.status === "fulfilled" ? asList(auditRes.value, "audit", "records", "entries") : [];
  if (auditRes.status === "rejected") errorBox.replaceChildren(errorPanel(auditRes.reason));
  renderAudit(audit);
  renderUsers(usersRes.status === "fulfilled" ? usersRes.value : { error: usersRes.reason });
  if (settingsRes.status !== "fulfilled") {
    settingsBox.replaceChildren(errorPanel(settingsRes.reason));
    return;
  }
  const wrapper = settingsWrapper(settingsRes.value);
  const cfg = wrapper.cfg;
  const form = h("form", { class: "col" });
  const formError = h("div", {});
  const saveBtn = h("button", { class: "btn btn-primary", type: "submit", text: "Zapisz bezpieczeństwo" });
  form.append(
    h("div", { class: "form-grid" },
      field("Wymagaj logowania", h("label", { class: "check" }, settingsInput("security.require_auth", cfg, { type: "checkbox", default: true }), h("span", { text: "401 bez tokenu" }))),
      field("TTL sesji [h]", settingsInput("security.session_ttl_hours", cfg, { type: "number", min: "1", default: 72 })),
      field("Max prób logowania", settingsInput("security.max_login_attempts", cfg, { type: "number", min: "1", default: 8 })),
      field("Lockout [min]", settingsInput("security.lockout_minutes", cfg, { type: "number", min: "0", default: 15 })),
      field("Retencja audytu [dni]", settingsInput("security.audit_retention_days", cfg, { type: "number", min: "1", default: 90 })),
      field("Backend sekretów", settingsInput("security.secrets_backend", cfg, { default: "file" })),
      field("Domyślny poziom agenta", settingsInput("security.agent_default_level", cfg, { type: "select", options: ["user", "admin", "root"], default: "user" })),
      field("Maks. poziom agenta", settingsInput("security.max_agent_level", cfg, { type: "select", options: ["user", "admin", "root"], default: "admin" })),
      field("Rejestracja zdalna", h("label", { class: "check" }, settingsInput("security.allow_remote_registration", cfg, { type: "checkbox" }), h("span", { text: "zezwalaj" })))),
    h("p", { class: "muted small", text: "Zmiany bezpieczeństwa są zapisywane w /api/settings i audytowane. Ukryj panel przed siecią, jeśli nie używasz Tailscale." }),
    h("div", { class: "form-actions" }, saveBtn), formError);
  form.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    saveBtn.disabled = true; formError.replaceChildren();
    try {
      collectSettings(form, cfg);
      await api.put("/api/settings", settingsBody(wrapper));
      resultBox.replaceChildren(h("div", { class: "notice ok", text: "Ustawienia bezpieczeństwa zapisane." }));
      toast("Ustawienia bezpieczeństwa zapisane", "ok");
    } catch (err) { formError.replaceChildren(errorPanel(err)); }
    finally { saveBtn.disabled = false; }
  });
  settingsBox.replaceChildren(card("Ustawienia bezpieczeństwa", form));
  const auditReload = h("button", { class: "btn btn-sm", type: "button", text: "Odśwież audyt" });
  auditReload.addEventListener("click", async () => {
    auditReload.disabled = true;
    try {
      const data = await api.get("/v1/system/audit?limit=200");
      renderAudit(asList(data, "audit", "records", "entries"));
    } catch (err) { auditBox.replaceChildren(errorPanel(err)); }
    finally { auditReload.disabled = false; }
  });
  auditBox.prepend(h("div", { class: "row end", style: { marginBottom: "8px" } }, auditReload));

  function renderAudit(entries) {
    auditBox.querySelectorAll(".table-wrap, .empty").forEach((node) => node.remove());
    if (!entries.length) { auditBox.append(emptyState("Brak wpisów audytu", "Operacje uprzywilejowane, logowania i zmiany konfiguracji pojawią się tutaj.")); return; }
    auditBox.append(table(["Czas", "Aktor", "Akcja", "Cel", "Poziom", "Wynik"], entries.slice(0, 200).map((record) => [
      { text: fmtDate(record.at || record.timestamp), class: "num small" },
      record.actor || "—", record.action || "—",
      h("span", { class: "mono tiny", text: oneLine(record.target || "—", 50) }),
      badge(record.level || "—", record.level === "root" ? "bad" : record.level === "admin" ? "warn" : ""),
      badge(record.allowed === false ? "denied" : (record.outcome || "allowed"), record.allowed === false ? "bad" : "mint"),
    ])));
  }
  function renderUsers(data) {
    if (data.error) { usersBox.replaceChildren(card("Użytkownicy", errorPanel(data.error))); return; }
    const users = asList(data.data, "users");
    if (!users.length) { usersBox.replaceChildren(card("Użytkownicy", emptyState("Brak użytkowników", "API nie zwróciło listy użytkowników. Konto startowe tworzy `komaros init`."))); return; }
    usersBox.replaceChildren(card("Użytkownicy", table(["Użytkownik", "Rola", "Ostatnie logowanie", "Status"], users.map((user) => [
      h("strong", { text: user.username || "—" }),
      badge(user.role || "user", "blue"),
      { text: user.last_login ? fmtDate(user.last_login) : "nigdy", class: "num small" },
      user.locked_until ? badge("locked", "bad") : badge("active", "mint"),
    ]))));
  }
}

/* ------------------------------------------------------------------- logs */
async function viewLogs(view, ctx) {
  let logs = [];
  let auto = true;
  let timer = null;
  const errorBox = h("div", {});
  const filter = h("input", { type: "search", placeholder: "Filtr tekstowy…" });
  const level = h("select", {}, ["all", "error", "warn", "info", "debug", "trace"].map((l) => h("option", { value: l, text: l })));
  const autoBox = h("input", { type: "checkbox", checked: true });
  const count = h("span", { class: "muted tiny mono" });
  const list = h("div", { class: "log-list" });
  const refreshBtn = h("button", { class: "btn btn-sm", type: "button", text: "Odśwież" });
  const downloadBtn = h("button", { class: "btn btn-sm btn-ghost", type: "button", text: "Pobierz .log" });
  view.replaceChildren(
    pageHead("Logs", "Logi systemowe z filtrowaniem i auto-odświeżaniem.", h("div", { class: "row" }, refreshBtn, downloadBtn)),
    errorBox,
    h("div", { class: "row" }, h("div", { class: "grow" }, filter), h("div", { style: { width: "130px" } }, level),
      h("label", { class: "check" }, autoBox, h("span", { text: "auto 3 s" })), count),
    h("div", { style: { height: "10px" } }), list);

  const render = () => {
    const q = filter.value.trim().toLowerCase();
    const lv = level.value;
    const visible = logs.filter((entry) => {
      const message = String(entry.message || entry.msg || "");
      const target = String(entry.target || entry.module || "");
      if (q && !`${message} ${target}`.toLowerCase().includes(q)) return false;
      if (lv !== "all" && String(entry.level || "").toLowerCase() !== lv) return false;
      return true;
    });
    list.replaceChildren();
    count.textContent = `${visible.length} / ${logs.length}`;
    if (!visible.length) {
      list.append(emptyState("Brak logów", logs.length ? "Zmień filtr lub poziom." : "API nie zwróciło logów. Sprawdź /v1/system/logs?limit=300."));
      return;
    }
    for (const entry of visible) {
      const lvl = String(entry.level || "info").toLowerCase();
      list.append(h("div", { class: "log-row" },
        h("span", { class: "ts", text: fmtDate(entry.at || entry.timestamp || entry.time) }),
        h("span", { class: `lvl lv-${lvl}`, text: lvl }),
        h("span", { class: "msg", text: `${entry.target || entry.module ? `[${entry.target || entry.module}] ` : ""}${entry.message || entry.msg || pretty(entry)}` })));
    }
  };
  const load = async () => {
    try {
      const data = await api.get("/v1/system/logs?limit=300");
      logs = asList(data, "logs", "entries").map((entry) => (typeof entry === "string" ? { message: entry } : entry));
      errorBox.replaceChildren();
      render();
    } catch (err) {
      errorBox.replaceChildren(errorPanel(err));
      list.replaceChildren();
    }
  };
  const schedule = () => {
    if (timer) { clearInterval(timer); timer = null; }
    if (auto) timer = setInterval(load, 3000);
  };
  autoBox.addEventListener("change", () => { auto = autoBox.checked; schedule(); });
  filter.addEventListener("input", render);
  level.addEventListener("change", render);
  refreshBtn.addEventListener("click", load);
  downloadBtn.addEventListener("click", () => {
    const text = logs.map((e) => `${e.at || e.timestamp || ""} ${String(e.level || "info").toUpperCase()} ${e.target || ""} ${e.message || e.msg || ""}`).join("\n");
    downloadText(`komaros-logs-${new Date().toISOString().slice(0, 10)}.log`, text);
  });
  onCleanup(() => { if (timer) clearInterval(timer); });
  schedule();
  await load();
}

/* ---------------------------------------------------------------- updates */
async function viewUpdates(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const infoBox = h("div", {});
  const actionBox = h("div", {});
  const channel = h("select", {}, ["stable", "beta", "nightly"].map((c) => h("option", { value: c, text: c })));
  const checkBtn = h("button", { class: "btn btn-primary", type: "button", text: "Sprawdź aktualizacje" });
  const backupBtn = h("button", { class: "btn btn-blue", type: "button", text: "Wykonaj backup" });
  const restorePath = h("input", { type: "text", placeholder: "ścieżka backupu do przywrócenia", spellcheck: "false" });
  const restoreBtn = h("button", { class: "btn btn-danger", type: "button", text: "Restore" });
  view.replaceChildren(
    pageHead("Updates", "Wersja, kanał aktualizacji, backup i restore.", null),
    errorBox, resultBox,
    h("div", { class: "grid wide" },
      card("Wersja i kanał", h("div", { class: "col" }, infoBox, field("Kanał", channel), h("div", { class: "form-actions" }, checkBtn))),
      card("Backup", h("div", { class: "col" },
        h("p", { class: "muted small", text: "Backup obejmuje konfigurację i bazę. Restore jest operacją destrukcyjną i wymaga potwierdzenia." }),
        h("div", { class: "form-actions" }, backupBtn),
        h("hr"),
        field("Ścieżka backupu", restorePath),
        h("div", { class: "form-actions" }, restoreBtn)))),
    sectionTitle("Szczegóły"), actionBox);

  try {
    const settings = settingsWrapper(await api.get("/api/settings")).cfg;
    const ch = settingGet(settings, "updates.channel", "stable");
    if (["stable", "beta", "nightly"].includes(String(ch))) channel.value = String(ch);
    const version = settingGet(settings, "version", null);
    infoBox.replaceChildren(
      statLine("Wersja", version || settingGet(settings, "app_version", "—")),
      statLine("Kanał", ch),
      statLine("Auto-check", settingGet(settings, "updates.auto_check", "—") === true ? "tak" : "nie"),
      statLine("Backupy", String(settingGet(settings, "updates.keep_backups", "—"))));
  } catch (err) {
    infoBox.replaceChildren(errorPanel(err));
  }
  checkBtn.addEventListener("click", async () => {
    checkBtn.disabled = true; resultBox.replaceChildren();
    try {
      const data = await api.post("/v1/system/update/check", { channel: channel.value });
      const available = data?.available === true || data?.update_available === true;
      const current = data?.current || data?.version || "—";
      const latest = data?.latest || data?.available_version || "—";
      const notes = data?.notes || data?.changelog || data?.body || "";
      resultBox.replaceChildren(card(available ? "Dostępna aktualizacja" : "Brak nowszej wersji", h("div", { class: "col" },
        h("div", { class: "row" }, badge(`teraz: ${current}`, "blue"), available ? badge(`nowa: ${latest}`, "mint") : badge("aktualne", "mint")),
        notes ? h("pre", { class: "out", text: String(notes) }) : h("p", { class: "muted small", text: "API nie zwróciło noty wydania." }),
        data?.url ? h("a", { href: data.url, target: "_blank", rel: "noopener noreferrer", text: "Strona wydania" }) : null)));
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { checkBtn.disabled = false; }
  });
  backupBtn.addEventListener("click", async () => {
    backupBtn.disabled = true; resultBox.replaceChildren(h("div", { class: "loading", text: "Tworzę backup" }));
    try {
      const data = await api.post("/v1/system/backup", {}, { timeout: 300000 });
      const path = data?.path || data?.backup || data?.file;
      resultBox.replaceChildren(h("div", { class: "notice ok", text: path ? `Backup zapisany: ${path}` : (data?.message || "Backup zakończony.") }), path ? outputNode(data) : null);
      if (path) restorePath.value = path;
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { backupBtn.disabled = false; }
  });
  restoreBtn.addEventListener("click", async () => {
    const path = restorePath.value.trim();
    if (!path) { showError(resultBox, "Podaj ścieżkę backupu."); return; }
    const ok = await confirmAction({
      title: "Przywrócić backup?",
      message: "Restore nadpisze bieżącą konfigurację i bazę danych. Wszystkie zmiany po backupie zostaną utracone.",
      confirmLabel: "Wykonaj restore", requireText: "RESTORE",
      details: h("div", { class: "col" }, h("p", { class: "mono small", text: path }), h("p", { class: "notice", text: "Zalecane: wykonaj świeży backup przed restore." })),
      checkboxLabel: "Rozumiem, że dane zostaną nadpisane",
    });
    if (!ok) return;
    restoreBtn.disabled = true;
    try {
      const data = await api.post("/v1/system/restore", { path, confirm: true }, { timeout: 600000 });
      resultBox.replaceChildren(h("div", { class: "notice ok", text: data?.message || "Restore zakończony." }), outputNode(data));
      toast("Restore zakończony", "ok");
    } catch (err) { resultBox.replaceChildren(errorPanel(err)); }
    finally { restoreBtn.disabled = false; }
  });
}

/* ---------------------------------------------------------------- settings */
async function viewSettings(view, ctx) {
  const errorBox = h("div", {});
  const resultBox = h("div", {});
  const formBox = h("div", {});
  view.replaceChildren(pageHead("Settings", "Konfiguracja serwera, modeli, energii, wyszukiwania i wyglądu.", null), errorBox, resultBox, formBox);
  let wrapper;
  try {
    wrapper = settingsWrapper(await api.get("/api/settings"));
  } catch (err) {
    formBox.replaceChildren(errorPanel(err));
    return;
  }
  if (!ctx.alive()) return;
  const cfg = wrapper.cfg;
  let models = [];
  try { models = normalizeModels(await api.get("/api/models")); } catch { models = []; }
  const datalist = h("datalist", { id: "settings-models" }, models.map((m) => h("option", { value: m.name })));
  const form = h("form", { class: "col", style: { gap: "16px" } });
  const formError = h("div", {});
  const saveBtn = h("button", { class: "btn btn-primary", type: "submit", text: "Zapisz konfigurację" });
  const density = h("select", {}, ["comfortable", "compact"].map((d) => h("option", { value: d, text: d, selected: (localStorage.getItem("komaros.density") || settingGet(cfg, "ui.density", "comfortable")) === d })));
  density.addEventListener("change", () => { document.documentElement.dataset.density = density.value; localStorage.setItem("komaros.density", density.value); });

  form.append(
    card("Serwer", h("div", { class: "form-grid" },
      field("Bind", settingsInput("server.bind", cfg, { default: "127.0.0.1" }), "Zmiana wymaga restartu."),
      field("Port", settingsInput("server.port", cfg, { type: "number", min: "1", max: "65535", default: 8080 })),
      field("Tailscale bind", h("label", { class: "check" }, settingsInput("server.tailscale_bind", cfg, { type: "checkbox" }), h("span", { text: "nasłuchuj na interfejsie Tailscale" }))),
      field("Timeout [s]", settingsInput("server.request_timeout_secs", cfg, { type: "number", min: "1", default: 600 })),
      field("Rate limit / min", settingsInput("server.rate_limit_per_minute", cfg, { type: "number", min: "0", default: 240 })))),
    card("AI i model", h("div", { class: "form-grid" },
      field("Domyślny model", h("div", {}, settingsInput("ai.default_model", cfg, { placeholder: "nazwa modelu" }), datalist)),
      field("Domyślny backend", settingsInput("ai.default_backend", cfg, { type: "select", options: ["ollama", "llamacpp", "pithos", "localai", "vllm", "koboldcpp"], default: "ollama" })),
      field("Tryb obliczeń", settingsInput("ai.compute_mode", cfg, { type: "select", options: ["AUTO", "CPU", "GPU", "HYBRID"], default: "AUTO" })),
      field("Kontekst", settingsInput("ai.context_tokens", cfg, { type: "number", min: "512", default: 8192 })),
      field("Max tokenów", settingsInput("ai.max_tokens", cfg, { type: "number", min: "1", default: 1024 })),
      field("Temperatura", settingsInput("ai.temperature", cfg, { type: "number", min: "0", max: "2", step: "0.1", default: 0.7 })))),
    card("Energia", h("div", { class: "col" },
      h("div", { class: "form-grid" },
        field("Normalny %", settingsInput("power.normal_percent", cfg, { type: "number", min: "1", max: "100", default: 60 })),
        field("Saver %", settingsInput("power.saver_percent", cfg, { type: "number", min: "1", max: "100", default: 40 })),
        field("Conserve %", settingsInput("power.conserve_percent", cfg, { type: "number", min: "1", max: "100", default: 25 })),
        field("Krytyczny %", settingsInput("power.critical_percent", cfg, { type: "number", min: "0", max: "100", default: 15 })),
        field("Shutdown %", settingsInput("power.shutdown_percent", cfg, { type: "number", min: "0", max: "100", default: 0 })),
        field("Unload modeli", h("label", { class: "check" }, settingsInput("power.unload_models_on_critical", cfg, { type: "checkbox" }), h("span", { text: "przy krytycznym" })))),
      h("p", { class: "muted small", text: "Wymagane: critical < conserve < saver < normal." }))),
    card("Wyszukiwanie", h("div", { class: "form-grid" },
      field("Włączone", h("label", { class: "check" }, settingsInput("search.enabled", cfg, { type: "checkbox", default: true }), h("span", { text: "search aktywny" }))),
      field("Provider", settingsInput("search.provider", cfg, { default: "duckduckgo" })),
      field("Max wyników", settingsInput("search.max_results", cfg, { type: "number", min: "1", max: "50", default: 8 })),
      field("Timeout [s]", settingsInput("search.fetch_timeout_secs", cfg, { type: "number", min: "1", default: 20 })),
      field("Prywatne sieci", h("label", { class: "check" }, settingsInput("search.allow_private_networks", cfg, { type: "checkbox" }), h("span", { text: "zezwalaj" }))),
      field("User-Agent", settingsInput("search.user_agent", cfg, { default: "KomarOS/0.1 (+local)" })))),
    card("Tailscale", h("div", { class: "form-grid" },
      field("Włączone", h("label", { class: "check" }, settingsInput("tailscale.enabled", cfg, { type: "checkbox" }), h("span", { text: "zdalny dostęp" }))),
      field("Hostname", settingsInput("tailscale.hostname", cfg, { default: "komaros" })),
      field("Auto-install", h("label", { class: "check" }, settingsInput("tailscale.auto_install", cfg, { type: "checkbox" }), h("span", { text: "instaluj automatycznie" }))),
      field("Serve port", settingsInput("tailscale.serve_port", cfg, { type: "number", min: "1", max: "65535", default: 8080 })))),
    card("Aktualizacje i wygląd", h("div", { class: "form-grid" },
      field("Kanał", settingsInput("updates.channel", cfg, { type: "select", options: ["stable", "beta", "nightly"], default: "stable" })),
      field("Auto-check", h("label", { class: "check" }, settingsInput("updates.auto_check", cfg, { type: "checkbox", default: true }), h("span", { text: "sprawdzaj cyklicznie" }))),
      field("Interwał [h]", settingsInput("updates.check_interval_hours", cfg, { type: "number", min: "1", default: 24 })),
      field("Backupy", settingsInput("updates.keep_backups", cfg, { type: "number", min: "0", default: 3 })),
      field("Gęstość UI", density, "Zapis lokalny + ui.density w konfiguracji."),
      field("Motyw", h("input", { type: "text", value: "dark (jedyny)", disabled: true })))),
    h("div", { class: "row between" }, h("span", { class: "muted small", text: "Zmiany bind/port wymagają restartu serwera. Błędy walidacji zwraca API." }), h("div", { class: "form-actions" }, saveBtn)),
    formError);
  form.addEventListener("submit", async (ev) => {
    ev.preventDefault();
    saveBtn.disabled = true; formError.replaceChildren();
    try {
      collectSettings(form, cfg);
      settingSet(cfg, "ui.density", density.value);
      const values = [settingGet(cfg, "power.critical_percent"), settingGet(cfg, "power.conserve_percent"), settingGet(cfg, "power.saver_percent"), settingGet(cfg, "power.normal_percent")].map(Number);
      if (!(values[0] < values[1] && values[1] < values[2] && values[2] < values[3])) {
        throw new Error("Progi energii muszą spełniać: critical < conserve < saver < normal.");
      }
      await api.put("/api/settings", settingsBody(wrapper));
      localStorage.setItem("komaros.density", density.value);
      resultBox.replaceChildren(h("div", { class: "notice ok", text: "Konfiguracja zapisana. Zmiany bind/port mogą wymagać restartu." }));
      toast("Konfiguracja zapisana", "ok");
    } catch (err) { formError.replaceChildren(errorPanel(err)); }
    finally { saveBtn.disabled = false; }
  });
  formBox.replaceChildren(form);
}

/* --------------------------------------------------------------- start app */
boot();

// Minimal KomarOS client for Node 18+ (no dependencies).
//
// import { KomarOS } from "./komaros.mjs";
// const client = new KomarOS("http://127.0.0.1:8080", process.env.KOMAROS_TOKEN);
// console.log(await client.chat([{ role: "user", content: "hello" }]));

export class KomarOSError extends Error {
  constructor(status, message, code = "") {
    super(`HTTP ${status}: ${message}`);
    this.status = status;
    this.code = code;
  }
}

export class KomarOS {
  constructor(baseUrl = "http://127.0.0.1:8080", token = null) {
    this.baseUrl = baseUrl.replace(/\/$/, "");
    this.token = token;
  }

  headers(extra = {}) {
    const headers = { "Content-Type": "application/json", ...extra };
    if (this.token) headers.Authorization = `Bearer ${this.token}`;
    return headers;
  }

  async request(method, path, body) {
    const response = await fetch(this.baseUrl + path, {
      method,
      headers: this.headers(),
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await response.text();
    let value = {};
    try { value = text ? JSON.parse(text) : {}; } catch { value = { raw: text }; }
    if (!response.ok) {
      const error = value.error || {};
      throw new KomarOSError(response.status, error.message || text, error.code || "");
    }
    return value;
  }

  health() { return this.request("GET", "/healthz"); }

  async login(username, password) {
    const result = await this.request("POST", "/api/auth/login", { username, password });
    this.token = result.token;
    return this.token;
  }

  async models() { return (await this.request("GET", "/v1/models")).data; }

  async chat(messages, model, options = {}) {
    const body = { messages, stream: false, ...options };
    if (model) body.model = model;
    const result = await this.request("POST", "/v1/chat/completions", body);
    return result.choices[0].message.content;
  }

  async *chatStream(messages, model, options = {}) {
    const body = { messages, stream: true, ...options };
    if (model) body.model = model;
    const response = await fetch(this.baseUrl + "/v1/chat/completions", {
      method: "POST",
      headers: this.headers({ Accept: "text/event-stream" }),
      body: JSON.stringify(body),
    });
    if (!response.ok || !response.body) {
      throw new KomarOSError(response.status, await response.text());
    }
    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";
    while (true) {
      const { value, done } = await reader.read();
      if (done) return;
      buffer += decoder.decode(value, { stream: true });
      const frames = buffer.split("\n\n");
      buffer = frames.pop() || "";
      for (const frame of frames) {
        for (const line of frame.split("\n")) {
          if (!line.startsWith("data: ")) continue;
          const data = line.slice(6).trim();
          if (data === "[DONE]") return;
          let chunk;
          try { chunk = JSON.parse(data); } catch { continue; }
          const piece = chunk.choices?.[0]?.delta?.content;
          if (piece) yield piece;
        }
      }
    }
  }

  async runAgent(task, options = {}) {
    const result = await this.request("POST", "/v1/agents/run", { task, ...options });
    return result.job;
  }

  job(id) { return this.request("GET", `/v1/jobs/${id}`); }

  async waitJob(id, timeoutMs = 900000, intervalMs = 1000) {
    const deadline = Date.now() + timeoutMs;
    while (Date.now() < deadline) {
      const job = await this.job(id);
      if (["done", "failed", "cancelled"].includes(job.job.status)) return job;
      await new Promise((resolve) => setTimeout(resolve, intervalMs));
    }
    throw new Error(`job ${id} did not finish in ${timeoutMs} ms`);
  }

  async tools() { return (await this.request("GET", "/v1/tools")).tools; }

  async executeTool(tool, args = [], level = "USER", confirm = false) {
    const result = await this.request("POST", "/v1/tools/execute", { tool, args, level, confirm });
    return result.result;
  }

  mapRepository(path) { return this.request("POST", "/api/code/map", { path }); }

  remember(key, content, scope = "long", tags = null) {
    return this.request("POST", "/api/memory", { scope, key, content, tags });
  }

  async searchMemory(query, scope = "long") {
    const params = new URLSearchParams({ scope, q: query });
    return (await this.request("GET", `/api/memory?${params}`)).items;
  }
}

// The app API for JavaScript (host API 1), loaded before the app's script (ADR-0046).
// It mirrors the Rust SDK (sdk/rust): tools, HTTP, storage, notifications and logs, all through
// the host broker. Host calls are synchronous; async tools work too.
"use strict";
(() => {
  const host = globalThis.__bragnan_host;
  delete globalThis.__bragnan_host;
  const OUTPUT = Symbol("bragnan.output");
  const INVALID = Symbol("bragnan.invalid");
  const tools = Object.create(null);

  const call = (request) => {
    const reply = JSON.parse(host(JSON.stringify(request)));
    if (typeof reply.error === "string") throw new Error(reply.error);
    return reply.ok === undefined ? null : reply.ok;
  };

  const text = (v) => {
    if (typeof v === "string") return v;
    if (v instanceof Error) return v.message;
    try {
      return JSON.stringify(v) ?? String(v);
    } catch {
      return String(v);
    }
  };

  const log = (...parts) => {
    call({ op: "log", message: parts.map(text).join(" ") });
  };

  const pairs = (headers) => {
    if (!headers) return [];
    const list = Array.isArray(headers) ? headers : Object.entries(headers);
    return list.map(([k, v]) => [String(k), String(v)]);
  };

  class Response {
    constructor(r) {
      this.status = r.status;
      this.headers = r.headers ?? [];
      this.body = r.body ?? null;
      this.bodyBase64 = r.body_base64 ?? null;
      this.ok = r.status >= 200 && r.status < 300;
    }
    header(name) {
      const n = String(name).toLowerCase();
      const h = this.headers.find(([k]) => k.toLowerCase() === n);
      return h ? h[1] : null;
    }
    text() {
      if (this.body === null) throw new Error("the response is not text");
      return this.body;
    }
    json() {
      if (!this.ok) throw new Error(`the service answered ${this.status}`);
      try {
        return JSON.parse(this.text());
      } catch {
        throw new Error("the service did not answer JSON");
      }
    }
  }

  const request = (method, url, options = {}) => {
    const op = { op: "http", method, url: String(url), headers: pairs(options.headers) };
    if (options.json !== undefined) {
      op.body = JSON.stringify(options.json);
      if (!op.headers.some(([k]) => k.toLowerCase() === "content-type")) {
        op.headers.push(["content-type", "application/json"]);
      }
    } else if (options.body !== undefined) {
      op.body = String(options.body);
    }
    return new Response(call(op));
  };

  const bragnan = {
    /** Registers tools: `bragnan.tools({ forecast(args) { ... } })`, one per manifest tool. */
    tools(defs) {
      for (const [name, f] of Object.entries(defs)) {
        if (typeof f !== "function") throw new TypeError(`tool ${name} is not a function`);
        tools[name] = f;
      }
    },
    /** What a tool returns: `content` goes to the model, `summary` is the line shown in Activity. */
    output(content, summary) {
      return Object.freeze({ [OUTPUT]: true, content, summary: String(summary ?? "") });
    },
    /** `throw bragnan.invalid("...")` when the arguments are wrong: the model may try again. */
    invalid(message) {
      const e = new Error(String(message));
      e[INVALID] = true;
      return e;
    },
    http: Object.freeze({
      request: (o) => request(String(o.method ?? "GET").toUpperCase(), o.url, o),
      get: (url, o) => request("GET", url, o),
      post: (url, o) => request("POST", url, o),
      put: (url, o) => request("PUT", url, o),
      patch: (url, o) => request("PATCH", url, o),
      delete: (url, o) => request("DELETE", url, o),
    }),
    /** A placeholder for a secret from the manifest; the host fills it in, the app never sees it. */
    secret: (name) => `{{secret.${name}}}`,
    db: Object.freeze({
      query: (sql, params = []) => call({ op: "db.query", sql, params }),
      execute: (sql, params = []) => {
        const r = call({ op: "db.execute", sql, params });
        return { changes: r.changes ?? 0, lastInsertRowid: r.last_insert_rowid ?? 0 };
      },
    }),
    notify: (title, body = "") => {
      call({ op: "notify", title: String(title), body: String(body) });
    },
    log,
  };
  globalThis.bragnan = Object.freeze(bragnan);
  globalThis.console = Object.freeze({ log, info: log, warn: log, error: log, debug: log });

  let input;
  let result;
  globalThis.__bragnan_begin = (raw) => {
    input = JSON.parse(raw);
    return typeof input.source === "string" ? input.source : "";
  };
  globalThis.__bragnan_dispatch = () => {
    // The host's check: which tools the script registers.
    if (input.check === true) {
      result = { content: Object.keys(tools), summary: "check" };
      return;
    }
    const name = String(input.tool ?? "");
    const f = tools[name];
    if (!f) {
      result = { error: `unknown tool ${name}`, invalid: true };
      return;
    }
    const settle = (v) => {
      if (!v || v[OUTPUT] !== true) {
        result = { error: `tool ${name} must return bragnan.output(content, summary)` };
      } else {
        result = { content: v.content === undefined ? null : v.content, summary: v.summary };
      }
    };
    const fail = (e) => {
      if (e && e[INVALID] === true) result = { error: e.message, invalid: true };
      else result = { error: text(e) || "the tool failed" };
    };
    try {
      const v = f(input.args ?? {});
      if (v && typeof v.then === "function") v.then(settle, fail);
      else settle(v);
    } catch (e) {
      fail(e);
    }
  };
  globalThis.__bragnan_result = () => {
    if (result === undefined) return JSON.stringify({ error: "the tool's promise never settled" });
    try {
      return JSON.stringify(result);
    } catch (e) {
      return JSON.stringify({ error: `the tool's output is not JSON: ${text(e)}` });
    }
  };
})();

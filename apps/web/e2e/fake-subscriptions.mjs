// Test-only stand-in of the subscription services (ADR-0070) for the end-to-end run
// (scripts/e2e.sh starts it on 127.0.0.1:$PORT): OpenAI's sign-in for open-source apps (dynamic
// registration, PKCE, an ES256 ID token, refresh with rotation, revocation, the model list and the
// Responses API as a stream) and OpenRouter's one-click connection (OAuth PKCE that makes a key).
// Its consent pages ask for nothing but a click. The real services are never reached in tests.
// Never use it outside tests.
import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18095);
const base = `http://127.0.0.1:${port}`;
const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
const jwk = { ...publicKey.export({ format: "jwk" }), kid: "k1", use: "sig", alg: "ES256" };
const clients = new Set();
const codes = new Map();
const access = new Set();
const refresh = new Map();
const routerCodes = new Map();
const routerKeys = new Set();
let next = 0;

const id = (prefix) => `${prefix}${++next}_${randomBytes(9).toString("base64url")}`;
const b64 = (v) => Buffer.from(JSON.stringify(v)).toString("base64url");
const s256 = (v) => createHash("sha256").update(v).digest("base64url");
const escape = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

async function readText(req) {
  let data = "";
  for await (const chunk of req) data += chunk;
  return data;
}

function json(res, status, value) {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(value));
}

function page(res, title, body) {
  res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
  res.end(
    `<!doctype html><html lang="en"><title>${escape(title)}</title><body><h1>${escape(title)}</h1>${body}</body></html>`,
  );
}

function idToken(client, nonce) {
  const now = Math.floor(Date.now() / 1000);
  const claims = {
    iss: base,
    sub: "user-e2e",
    aud: [client],
    email: "ada@example.org",
    email_verified: true,
    nonce,
    iat: now,
    exp: now + 3600,
  };
  const msg = `${b64({ alg: "ES256", kid: "k1" })}.${b64(claims)}`;
  const sig = sign("sha256", Buffer.from(msg), { key: privateKey, dsaEncoding: "ieee-p1363" });
  return `${msg}.${sig.toString("base64url")}`;
}

function issue(res, client, nonce) {
  const at = id("at_");
  const rt = id("rt_");
  access.add(at);
  refresh.set(rt, client);
  return json(res, 200, {
    access_token: at,
    refresh_token: rt,
    id_token: idToken(client, nonce),
    token_type: "Bearer",
    expires_in: 3600,
    scope: "chatgpt.tokens.use.direct email offline_access openid profile resource.invoke",
  });
}

function bearer(req) {
  return (req.headers.authorization ?? "").replace(/^Bearer /, "");
}

function sse(res, events) {
  res.writeHead(200, { "content-type": "text/event-stream" });
  res.end(events.map((e) => `event: ${e.type}\ndata: ${JSON.stringify(e)}\n\n`).join(""));
}

createServer(async (req, res) => {
  const url = new URL(req.url, base);
  const q = url.searchParams;
  const path = url.pathname;

  // ── OpenAI: sign-in for open-source apps ──
  if (path === "/.well-known/openid-configuration") {
    return json(res, 200, {
      issuer: base,
      authorization_endpoint: `${base}/api/accounts/authorize`,
      token_endpoint: `${base}/api/accounts/oauth/token`,
      jwks_uri: `${base}/.well-known/jwks.json`,
      revocation_endpoint: `${base}/api/accounts/oauth/revoke`,
    });
  }
  if (path === "/.well-known/jwks.json") return json(res, 200, { keys: [jwk] });
  if (path === "/api/accounts/authorize" && req.method === "GET") {
    const redirect = q.get("redirect_uri") ?? "";
    const loopback = /^http:\/\/127\.0\.0\.1:\d+\/auth\/callback$/.test(redirect);
    const fresh = q.get("client_id") === "dynamic_agent_client";
    if (!loopback || q.get("code_challenge_method") !== "S256" || !q.get("state") || !q.get("nonce"))
      return json(res, 400, { error: "invalid_request" });
    if (!fresh && !clients.has(q.get("client_id"))) return json(res, 400, { error: "invalid_client" });
    return page(
      res,
      "Sign in with ChatGPT (test)",
      `<p>${escape(q.get("agent_name_hint") ?? "This app")} wants to use your ChatGPT plan.</p>
       <form method="post" action="/api/accounts/authorize?${escape(q.toString())}">
         <button type="submit">Allow</button>
       </form>`,
    );
  }
  if (path === "/api/accounts/authorize" && req.method === "POST") {
    const fresh = q.get("client_id") === "dynamic_agent_client";
    const client = fresh ? id("oaiapp_") : q.get("client_id");
    clients.add(client);
    const code = id("code_");
    codes.set(code, {
      client,
      challenge: q.get("code_challenge"),
      nonce: q.get("nonce"),
      redirect: q.get("redirect_uri"),
    });
    const back = new URL(q.get("redirect_uri"));
    back.searchParams.set("code", code);
    back.searchParams.set("state", q.get("state"));
    back.searchParams.set(
      "scope",
      "chatgpt.tokens.use.direct email offline_access openid profile resource.invoke",
    );
    if (fresh) back.searchParams.set("client_id", client);
    res.writeHead(303, { location: back.toString() });
    return res.end();
  }
  if (path === "/api/accounts/oauth/token" && req.method === "POST") {
    const f = new URLSearchParams(await readText(req));
    const client = f.get("client_id");
    if (f.has("client_secret") || !clients.has(client)) return json(res, 401, { error: "invalid_client" });
    if (f.get("grant_type") === "authorization_code") {
      const c = codes.get(f.get("code"));
      codes.delete(f.get("code"));
      if (
        !c ||
        c.client !== client ||
        c.redirect !== f.get("redirect_uri") ||
        s256(f.get("code_verifier") ?? "") !== c.challenge
      )
        return json(res, 400, { error: "invalid_grant" });
      return issue(res, client, c.nonce);
    }
    if (f.get("grant_type") === "refresh_token") {
      const owner = refresh.get(f.get("refresh_token"));
      if (owner !== client) return json(res, 400, { error: "refresh_token_reused" });
      refresh.delete(f.get("refresh_token"));
      return issue(res, client, undefined);
    }
    return json(res, 400, { error: "unsupported_grant_type" });
  }
  if (path === "/api/accounts/oauth/revoke" && req.method === "POST") {
    const f = new URLSearchParams(await readText(req));
    refresh.delete(f.get("token"));
    res.writeHead(200);
    return res.end();
  }
  if (path === "/v1/models") {
    if (!access.has(bearer(req))) return json(res, 401, { detail: "Unauthorized" });
    return json(res, 200, {
      models: [
        { slug: "gpt-test-sol", display_name: "GPT Test Sol", visibility: "list" },
        { slug: "gpt-test-mini", display_name: "GPT Test Mini", visibility: "list" },
      ],
    });
  }
  if (path === "/v1/responses" && req.method === "POST") {
    if (!access.has(bearer(req))) return json(res, 401, { detail: "Unauthorized" });
    const body = JSON.parse(await readText(req));
    if (body.store !== false || body.stream !== true)
      return json(res, 400, { error: { code: "subscription_sharing_unsupported_capability" } });
    return sse(res, [
      { type: "response.created", response: { status: "in_progress" } },
      { type: "response.output_text.delta", delta: "Hello from your ChatGPT plan." },
      {
        type: "response.completed",
        response: { status: "completed", usage: { input_tokens: 12, output_tokens: 6 } },
      },
    ]);
  }

  // ── OpenRouter: connect in one click ──
  if (path === "/auth" && req.method === "GET") {
    if (q.get("code_challenge_method") !== "S256" || !q.get("code_challenge"))
      return json(res, 400, { error: "invalid_request" });
    return page(
      res,
      "Connect to OpenRouter (test)",
      `<p>Make a key named ${escape(q.get("key_label") ?? "")}?</p>
       <form method="post" action="/auth?${escape(q.toString())}"><button type="submit">Authorize</button></form>`,
    );
  }
  if (path === "/auth" && req.method === "POST") {
    const code = id("orc_");
    routerCodes.set(code, q.get("code_challenge"));
    const callback = q.get("callback_url");
    if (!callback)
      return page(res, "Your code", `<p>Paste this code in the app:</p><code id="code">${code}</code>`);
    const back = new URL(callback);
    back.searchParams.set("code", code);
    if (q.get("state")) back.searchParams.set("state", q.get("state"));
    res.writeHead(303, { location: back.toString() });
    return res.end();
  }
  if (path === "/api/v1/auth/keys" && req.method === "POST") {
    const b = JSON.parse(await readText(req));
    const challenge = routerCodes.get(b.code);
    routerCodes.delete(b.code);
    if (!challenge || b.code_challenge_method !== "S256" || s256(b.code_verifier ?? "") !== challenge)
      return json(res, 403, { error: { message: "Invalid code or code_verifier" } });
    const key = id("sk-or-v1-");
    routerKeys.add(key);
    return json(res, 200, { key, user_id: "user-e2e" });
  }
  if (path === "/api/v1/models") {
    if (!routerKeys.has(bearer(req)))
      return json(res, 401, { error: { message: "No auth credentials found" } });
    return json(res, 200, {
      data: [{ id: "openrouter/test-model", name: "Test model", context_length: 8192 }],
    });
  }
  return json(res, 404, { error: "not_found" });
}).listen(port, "127.0.0.1", () => console.log(`fake subscriptions on ${base}`));

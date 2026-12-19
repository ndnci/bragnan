// Test-only OpenID Connect provider for the end-to-end run (scripts/e2e.sh starts it on
// 127.0.0.1:$PORT). Its sign-in page asks for nothing but who to be; it implements just enough of
// the protocol for Bragnan's authorization code flow: discovery, keys (ES256), PKCE and a token
// endpoint, which also stands for a service an administrator registers Bragnan with. Never use it outside tests.
import { createHash, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18090);
const clientId = process.env.CLIENT_ID ?? "bragnan-e2e";
const clientSecret = process.env.CLIENT_SECRET ?? "e2e-secret";
const issuer = `http://127.0.0.1:${port}`;
const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
const jwk = { ...publicKey.export({ format: "jwk" }), kid: "e2e", use: "sig", alg: "ES256" };
const codes = new Map();

const b64url = (b) => Buffer.from(b).toString("base64url");
const escape = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

function idToken(claims) {
  const now = Math.floor(Date.now() / 1000);
  const head = b64url(JSON.stringify({ alg: "ES256", kid: "e2e", typ: "JWT" }));
  const body = b64url(JSON.stringify({ iss: issuer, aud: clientId, iat: now, exp: now + 300, ...claims }));
  const sig = sign("sha256", Buffer.from(`${head}.${body}`), { key: privateKey, dsaEncoding: "ieee-p1363" });
  return `${head}.${body}.${b64url(sig)}`;
}

async function readBody(req) {
  let data = "";
  for await (const chunk of req) data += chunk;
  return new URLSearchParams(data);
}

function json(res, status, value) {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(value));
}

createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", issuer);
  if (url.pathname === "/.well-known/openid-configuration") {
    return json(res, 200, {
      issuer,
      authorization_endpoint: `${issuer}/authorize`,
      token_endpoint: `${issuer}/token`,
      jwks_uri: `${issuer}/jwks`,
    });
  }
  if (url.pathname === "/jwks") return json(res, 200, { keys: [jwk] });
  if (url.pathname === "/authorize" && req.method === "GET") {
    const q = url.searchParams;
    if (q.get("client_id") !== clientId || q.get("code_challenge_method") !== "S256") {
      return json(res, 400, { error: "invalid_request" });
    }
    const hidden = ["redirect_uri", "state", "nonce", "code_challenge"]
      .map((k) => `<input type="hidden" name="${k}" value="${escape(q.get(k) ?? "")}">`)
      .join("");
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    return res.end(`<!doctype html><html lang="en"><title>Test identity provider</title>
<main><h1>Test identity provider</h1><form method="post" action="/authorize">${hidden}
<label>Subject <input name="sub" required></label>
<label>Email <input name="email" type="email" required></label>
<button>Sign in</button></form></main></html>`);
  }
  if (url.pathname === "/authorize" && req.method === "POST") {
    const f = await readBody(req);
    const code = b64url(randomBytes(24));
    codes.set(code, {
      claims: { sub: f.get("sub"), email: f.get("email"), email_verified: true, nonce: f.get("nonce") },
      challenge: f.get("code_challenge"),
    });
    const back = new URL(f.get("redirect_uri") ?? "");
    back.searchParams.set("code", code);
    back.searchParams.set("state", f.get("state") ?? "");
    res.writeHead(303, { location: back.toString() });
    return res.end();
  }
  if (url.pathname === "/token" && req.method === "POST") {
    const expected = `Basic ${Buffer.from(`${encodeURIComponent(clientId)}:${encodeURIComponent(clientSecret)}`).toString("base64")}`;
    const f = await readBody(req);
    // In the header, as for single sign-on, or in the body, as Bragnan asks Google and the others.
    const named = f.get("client_id") === clientId && f.get("client_secret") === clientSecret;
    if (req.headers.authorization !== expected && !named) return json(res, 401, { error: "invalid_client" });
    const grant = codes.get(f.get("code") ?? "");
    codes.delete(f.get("code") ?? "");
    const verifier = f.get("code_verifier") ?? "";
    if (!grant || createHash("sha256").update(verifier).digest("base64url") !== grant.challenge) {
      return json(res, 400, { error: "invalid_grant" });
    }
    return json(res, 200, { access_token: "unused", token_type: "Bearer", id_token: idToken(grant.claims) });
  }
  res.writeHead(404);
  res.end();
}).listen(port, "127.0.0.1");

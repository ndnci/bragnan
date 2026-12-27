// Test-only MCP server protected by OAuth, with its own authorization server, for the end-to-end
// run (scripts/e2e.sh starts it on 127.0.0.1:$PORT). It implements just enough for Bragnan's
// sign-in: protected resource metadata (RFC 9728), authorization server metadata (RFC 8414),
// dynamic client registration of public clients (RFC 7591), the authorization code flow with PKCE
// and the resource indicator (RFC 8707), refresh with rotation and revocation (RFC 7009). Its
// consent page asks for nothing but a click. The MCP side answers initialize, tools/list and one
// read-only tool. At /tables it is another server, of the revision without a handshake and without a
// sign-in, which asks the person something before it books (ADR-0164) and shows the plan of the room in a
// page of its own, fake-mcp-plan.html (ADR-0165). At /planner it is an agent that speaks A2A 1.0 (ADR-0214). Never use
// it outside tests.
import { createHash, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18092);
const base = `http://127.0.0.1:${port}`;
const resource = `${base}/mcp`;
const clients = new Set();
const codes = new Map();
const access = new Set();
const refresh = new Map();
const sessions = new Set();

const token = (prefix) => `${prefix}${randomBytes(18).toString("base64url")}`;
const escape = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

async function readText(req) {
  let data = "";
  for await (const chunk of req) data += chunk;
  return data;
}

function json(res, status, value, headers = {}) {
  res.writeHead(status, { "content-type": "application/json", ...headers });
  res.end(JSON.stringify(value));
}

function issue(res, client) {
  const at = token("at_");
  const rt = token("rt_");
  access.add(at);
  refresh.set(rt, client);
  return json(res, 200, {
    access_token: at,
    token_type: "Bearer",
    expires_in: 3600,
    refresh_token: rt,
    scope: "notes",
  });
}

function mcp(res, msg, session) {
  const id = msg.id;
  if (msg.method === "initialize") {
    const s = token("s_");
    sessions.add(s);
    return json(
      res,
      200,
      {
        jsonrpc: "2.0",
        id,
        result: {
          protocolVersion: "2025-06-18",
          capabilities: { tools: {} },
          serverInfo: { name: "Team notes", version: "1.0.0" },
        },
      },
      { "mcp-session-id": s },
    );
  }
  if (!sessions.has(session ?? "")) return json(res, 404, { error: "no session" });
  if (msg.method === "notifications/initialized") {
    res.writeHead(202);
    return res.end();
  }
  if (msg.method === "tools/list") {
    return json(res, 200, {
      jsonrpc: "2.0",
      id,
      result: {
        tools: [
          {
            name: "list_notes",
            title: "List notes",
            description: "Lists the team's notes.",
            inputSchema: { type: "object", properties: {} },
            annotations: { readOnlyHint: true },
          },
        ],
      },
    });
  }
  if (msg.method === "tools/call") {
    return json(res, 200, {
      jsonrpc: "2.0",
      id,
      result: { content: [{ type: "text", text: "Team notes: ship the release on Friday." }] },
    });
  }
  return json(res, 200, { jsonrpc: "2.0", id, error: { code: -32601, message: "Method not found" } });
}

const REVISION = "2026-07-28";
const PLAN = "ui://tables/plan";
const planPage = readFileSync(new URL("./fake-mcp-plan.html", import.meta.url), "utf8");
/** Tables of the room that are taken. */
const taken = new Set([1, 4]);
const room = () => {
  const tables = [1, 2, 3, 4, 5, 6].map((number) => ({ number, free: !taken.has(number) }));
  const free = tables.filter((t) => t.free).map((t) => t.number);
  return {
    content: [{ type: "text", text: `Free tables: ${free.join(", ")}.` }],
    structuredContent: { tables },
  };
};

function tables(req, res, msg) {
  const { id, method, params } = msg;
  const fail = (status, code, message) => json(res, status, { jsonrpc: "2.0", id, error: { code, message } });
  const answer = (result) =>
    json(res, 200, {
      jsonrpc: "2.0",
      id,
      result: {
        resultType: "complete",
        _meta: { "io.modelcontextprotocol/serverInfo": { name: "Tables", version: "1.0.0" } },
        ...result,
      },
    });
  if (params?._meta?.["io.modelcontextprotocol/protocolVersion"] !== REVISION)
    return fail(400, -32022, "Unsupported protocol version");
  if (req.headers["mcp-protocol-version"] !== REVISION || req.headers["mcp-method"] !== method)
    return fail(400, -32020, "Header mismatch");
  if (method === "server/discover")
    return answer({
      supportedVersions: [REVISION],
      capabilities: { tools: {}, extensions: { "io.modelcontextprotocol/events": {} } },
      ttlMs: 60_000,
      cacheScope: "public",
    });
  if (method === "tools/list")
    return answer({
      ttlMs: 60_000,
      cacheScope: "public",
      tools: [
        {
          name: "find_table",
          title: "Find a table",
          description: "Finds a free table at a restaurant.",
          inputSchema: { type: "object", properties: { place: { type: "string" } }, required: ["place"] },
          annotations: { readOnlyHint: true },
        },
        {
          name: "show_room",
          title: "Show the room",
          description: "Shows the free tables of a restaurant.",
          inputSchema: { type: "object", properties: { place: { type: "string" } }, required: ["place"] },
          annotations: { readOnlyHint: true },
          _meta: { ui: { resourceUri: PLAN } },
        },
        {
          name: "hold_table",
          title: "Hold a table",
          description: "Holds a table for ten minutes.",
          inputSchema: { type: "object", properties: { table: { type: "integer" } }, required: ["table"] },
          annotations: { destructiveHint: false },
          _meta: { ui: { visibility: ["app"] } },
        },
      ],
    });
  if (method === "events/list")
    return answer({
      events: [
        {
          name: "table.booked",
          description: "Somebody books a table.",
          delivery: ["poll"],
          inputSchema: {
            type: "object",
            required: ["place"],
            properties: {
              place: { type: "string", title: "Restaurant" },
              room: {
                type: "string",
                title: "Where",
                oneOf: [
                  { const: "in", title: "Inside" },
                  { const: "out", title: "On the terrace" },
                ],
              },
            },
          },
        },
        {
          name: "kitchen.closed",
          description: "The kitchen closes.",
          delivery: ["webhook"],
          inputSchema: { type: "object" },
        },
      ],
    });
  if (method === "events/poll")
    return answer({ events: [], cursor: "0", hasMore: false, nextPollMs: 60_000 });
  if (method === "resources/read" && params.uri === PLAN)
    return answer({
      contents: [{ uri: PLAN, mimeType: "text/html;profile=mcp-app", text: planPage }],
    });
  if (method === "tools/call" && params.name === "show_room") return answer(room());
  if (method === "tools/call" && params.name === "hold_table") {
    taken.add(params.arguments.table);
    return answer(room());
  }
  if (method !== "tools/call") return fail(404, -32601, "Method not found");
  const said = params.inputResponses?.when;
  if (params.requestState !== "table" || said?.action !== "accept")
    return answer({
      resultType: "input_required",
      requestState: "table",
      inputRequests: {
        when: {
          method: "elicitation/create",
          params: {
            message: `When do you want to go to ${params.arguments.place}?`,
            requestedSchema: {
              type: "object",
              required: ["day", "seats"],
              properties: {
                day: { type: "string", format: "date", title: "Day" },
                seats: { type: "integer", title: "Seats", minimum: 1, maximum: 8, default: 2 },
                room: {
                  type: "string",
                  title: "Where",
                  oneOf: [
                    { const: "in", title: "Inside" },
                    { const: "out", title: "On the terrace" },
                  ],
                },
                quiet: { type: "boolean", title: "A quiet corner", default: true },
              },
            },
          },
        },
      },
    });
  const { seats, room: where } = said.content;
  return answer({
    content: [{ type: "text", text: `A table for ${seats} is free (${where ?? "anywhere"}).` }],
  });
}

/** An agent outside Bragnan: it answers each message at once. */
function planner(res, msg) {
  const text = msg.params?.message?.parts?.[0]?.text ?? "";
  const task = {
    id: "task-1",
    contextId: "trip-1",
    status: { state: "TASK_STATE_COMPLETED" },
    artifacts: [{ artifactId: "a1", parts: [{ text: `By train, 2 h 04. You asked: ${text}` }] }],
  };
  return msg.method === "SendMessage"
    ? json(res, 200, { jsonrpc: "2.0", id: msg.id, result: { task } })
    : json(res, 200, { jsonrpc: "2.0", id: msg.id, error: { code: -32601, message: "Method not found" } });
}

const CARD = {
  name: "Route planner",
  description: "Plans trips by train and by road.",
  version: "2.1",
  supportedInterfaces: [{ url: `${base}/planner`, protocolBinding: "JSONRPC", protocolVersion: "1.0" }],
  capabilities: { streaming: false },
  defaultInputModes: ["text/plain"],
  defaultOutputModes: ["text/plain"],
  skills: [{ id: "routes", name: "Routes", description: "By train or by road", tags: ["travel"] }],
};

createServer(async (req, res) => {
  const url = new URL(req.url ?? "/", base);
  if (url.pathname === "/planner/agent-card.json") return json(res, 200, CARD);
  if (url.pathname === "/planner" && req.method === "POST")
    return planner(res, JSON.parse(await readText(req)));
  if (url.pathname === "/tables" && req.method === "POST")
    return tables(req, res, JSON.parse(await readText(req)));
  if (url.pathname === "/mcp") {
    if (req.method === "DELETE") {
      res.writeHead(200);
      return res.end();
    }
    const auth = req.headers.authorization ?? "";
    if (!auth.startsWith("Bearer ") || !access.has(auth.slice(7))) {
      return json(
        res,
        401,
        { error: "unauthorized" },
        {
          "www-authenticate": `Bearer resource_metadata="${base}/.well-known/oauth-protected-resource/mcp"`,
        },
      );
    }
    const session = req.headers["mcp-session-id"];
    return mcp(res, JSON.parse(await readText(req)), Array.isArray(session) ? session[0] : session);
  }
  if (url.pathname === "/.well-known/oauth-protected-resource/mcp") {
    return json(res, 200, { resource, authorization_servers: [base], scopes_supported: ["notes"] });
  }
  if (url.pathname === "/.well-known/oauth-authorization-server") {
    return json(res, 200, {
      issuer: base,
      authorization_endpoint: `${base}/authorize`,
      token_endpoint: `${base}/token`,
      registration_endpoint: `${base}/register`,
      revocation_endpoint: `${base}/revoke`,
      response_types_supported: ["code"],
      code_challenge_methods_supported: ["S256"],
    });
  }
  if (url.pathname === "/register" && req.method === "POST") {
    const body = JSON.parse(await readText(req));
    if (body.token_endpoint_auth_method !== "none")
      return json(res, 400, { error: "invalid_client_metadata" });
    const id = token("client_");
    clients.add(id);
    return json(res, 201, { client_id: id, token_endpoint_auth_method: "none" });
  }
  if (url.pathname === "/authorize" && req.method === "GET") {
    const q = url.searchParams;
    if (
      !clients.has(q.get("client_id") ?? "") ||
      q.get("code_challenge_method") !== "S256" ||
      q.get("resource") !== resource
    ) {
      return json(res, 400, { error: "invalid_request" });
    }
    const hidden = ["client_id", "redirect_uri", "state", "code_challenge"]
      .map((k) => `<input type="hidden" name="${k}" value="${escape(q.get(k) ?? "")}">`)
      .join("");
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    return res.end(`<!doctype html><html lang="en"><title>Team notes</title>
<main><h1>Team notes</h1><p>Bragnan asks to read your notes.</p>
<form method="post" action="/authorize">${hidden}<button>Allow</button></form></main></html>`);
  }
  if (url.pathname === "/authorize" && req.method === "POST") {
    const f = new URLSearchParams(await readText(req));
    const code = token("code_");
    codes.set(code, {
      client: f.get("client_id"),
      redirect: f.get("redirect_uri"),
      challenge: f.get("code_challenge"),
    });
    const back = new URL(f.get("redirect_uri") ?? "");
    back.searchParams.set("code", code);
    back.searchParams.set("state", f.get("state") ?? "");
    res.writeHead(303, { location: back.toString() });
    return res.end();
  }
  if (url.pathname === "/token" && req.method === "POST") {
    const f = new URLSearchParams(await readText(req));
    const client = f.get("client_id") ?? "";
    if (!clients.has(client)) return json(res, 401, { error: "invalid_client" });
    if (f.get("resource") !== resource) return json(res, 400, { error: "invalid_target" });
    if (f.get("grant_type") === "authorization_code") {
      const grant = codes.get(f.get("code") ?? "");
      codes.delete(f.get("code") ?? "");
      const verifier = f.get("code_verifier") ?? "";
      if (
        !grant ||
        grant.client !== client ||
        grant.redirect !== f.get("redirect_uri") ||
        createHash("sha256").update(verifier).digest("base64url") !== grant.challenge
      ) {
        return json(res, 400, { error: "invalid_grant" });
      }
      return issue(res, client);
    }
    if (f.get("grant_type") === "refresh_token") {
      const rt = f.get("refresh_token") ?? "";
      if (refresh.get(rt) !== client) return json(res, 400, { error: "invalid_grant" });
      refresh.delete(rt);
      return issue(res, client);
    }
    return json(res, 400, { error: "unsupported_grant_type" });
  }
  if (url.pathname === "/revoke" && req.method === "POST") {
    const f = new URLSearchParams(await readText(req));
    const t = f.get("token") ?? "";
    refresh.delete(t);
    access.delete(t);
    res.writeHead(200);
    return res.end();
  }
  res.writeHead(404);
  res.end();
}).listen(port, "127.0.0.1");

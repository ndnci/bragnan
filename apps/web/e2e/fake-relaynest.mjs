// Test-only stand-in for Relaynest (ADR-0074) and for a DNS over HTTPS resolver, for the
// end-to-end run (scripts/e2e.sh starts it on 127.0.0.1:$PORT and gives the API its address and
// $TOKEN). Its answers have the shapes of Relaynest's API (apps/api of Relaynest: provider
// definitions, providers, domains and their records, mailboxes, identities, aliases with
// `expiresAt`, messages, send with an idempotency key) and of the DNS JSON API. It sends nothing:
// a sent message is only kept. Each new mailbox gets two received messages, so an inbox has
// something to show. The domain's DKIM record is published after the first check, so "Check
// again" has something to find. `POST /dns-publish` adds a record by hand, for the instance
// domains story. Never use it outside tests.
import { randomUUID } from "node:crypto";
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18101);
const token = process.env.TOKEN ?? "";
if (!/^rn_[A-Za-z0-9]{10}_[A-Za-z0-9]{40}$/.test(token)) throw new Error("TOKEN must be a Relaynest token");

// The two definitions as Relaynest describes them (packages/providers of Relaynest).
const definitions = [
  {
    key: "resend",
    kind: "email",
    displayName: "Resend",
    maturity: "stable",
    docsUrl: "https://resend.com/docs",
    description:
      "Sending API with scheduling, domain verification, Svix-signed webhooks and inbound receiving (raw MIME download).",
    configFields: [
      { key: "apiKey", type: "secret", required: true, placeholder: "re_..." },
      {
        key: "region",
        type: "select",
        required: true,
        default: "us-east-1",
        options: ["us-east-1", "eu-west-1", "sa-east-1", "ap-northeast-1"].map((v) => ({
          value: v,
          label: v,
        })),
      },
      { key: "receivingEnabled", type: "boolean", required: false, default: false },
    ],
    secretFields: ["apiKey"],
  },
  {
    key: "generic-smtp",
    kind: "email",
    displayName: "Generic SMTP",
    maturity: "stable",
    docsUrl: "https://github.com/ndnci/relaynest/blob/main/docs/smtp.md",
    description:
      "Send through any standard SMTP server (STARTTLS, implicit TLS or plain) with optional sender domain restrictions.",
    configFields: [
      { key: "host", type: "string", required: true, placeholder: "smtp.example.net" },
      { key: "port", type: "number", required: true, default: 587 },
      {
        key: "security",
        type: "select",
        required: true,
        default: "starttls",
        options: [
          { value: "starttls", label: "STARTTLS (required)" },
          { value: "tls", label: "Implicit TLS" },
          { value: "none", label: "None (insecure)" },
        ],
      },
      { key: "username", type: "string", required: false },
      { key: "password", type: "secret", required: false },
    ],
    secretFields: ["password"],
  },
];

const providers = new Map();
const domains = new Map();
const mailboxes = new Set();
const identities = new Map();
const aliases = new Map();
const messages = [];
const sent = new Map();
/** What the resolver publishes: "name TYPE" → values, as the DNS JSON API gives them. */
const dns = new Map();

function records(name, receiving) {
  const out = [];
  if (receiving)
    out.push({
      type: "MX",
      name,
      value: "inbound.mail-provider.example",
      priority: 10,
      purpose: "mx",
      required: true,
    });
  out.push(
    {
      type: "TXT",
      name,
      value: "v=spf1 include:spf.mail-provider.example ~all",
      purpose: "spf",
      required: true,
      spfMechanism: "include:spf.mail-provider.example",
    },
    {
      type: "TXT",
      name: `resend._domainkey.${name}`,
      value: "p=AB12CD34EF56GH78IJ90KL12MN34OP56QR78ST90",
      purpose: "dkim",
      required: true,
    },
    {
      type: "TXT",
      name: `_dmarc.${name}`,
      value: "v=DMARC1; p=none; adkim=r; aspf=r",
      purpose: "dmarc",
      required: false,
    },
  );
  return out.map((r) => ({ ...r, status: "pending" }));
}

/** Publishes a record the way a registrar would: TXT quoted, host names with their final dot. */
function publish(r) {
  const data =
    r.type === "TXT"
      ? `"${r.value}"`
      : r.type === "MX"
        ? `${r.priority} ${r.value}.`
        : r.type === "A" || r.type === "AAAA"
          ? r.value
          : `${r.value}.`;
  dns.set(`${r.name} ${r.type}`, [data]);
}

function inbound(mailboxId, from, fromName, subject, text, minutesAgo) {
  const at = new Date(Date.now() - minutesAgo * 60_000).toISOString();
  messages.push({
    id: randomUUID(),
    direction: "inbound",
    status: "received",
    mailboxId,
    identityId: null,
    subject,
    fromAddress: from,
    fromName,
    snippet: text.slice(0, 80),
    hasAttachments: false,
    isRead: false,
    receivedAt: at,
    sentAt: null,
    createdAt: at,
    to: [],
    textBody: text,
  });
}

const json = (res, status, body) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(body === undefined ? "" : JSON.stringify(body));
};
const refused = (res, status, code) => json(res, status, { errors: [{ code, message: code }] });

function answer(req, res, url, body) {
  const path = url.pathname;
  if (path === "/dns-query") {
    const name = (url.searchParams.get("name") ?? "").replace(/\.$/, "");
    const type = url.searchParams.get("type") ?? "A";
    const code = { A: 1, AAAA: 28, MX: 15, TXT: 16, CNAME: 5 }[type] ?? 1;
    const data = dns.get(`${name} ${type}`) ?? [];
    return json(res, 200, {
      Status: data.length ? 0 : 3,
      Answer: data.map((d) => ({ name: `${name}.`, type: code, TTL: 300, data: d })),
    });
  }
  // The instance domains story publishes the records an administrator would add at a registrar.
  if (path === "/dns-publish" && req.method === "POST") {
    if (!["A", "AAAA", "CNAME", "TXT"].includes(body?.type) || typeof body?.name !== "string")
      return refused(res, 422, "validation_failed");
    publish({ type: body.type, name: body.name, value: String(body.value ?? "") });
    return json(res, 204);
  }
  if (req.headers.authorization !== `Bearer ${token}`) return refused(res, 401, "unauthorized");
  const parts = path.replace(/^\/api\/v1\//, "").split("/");
  const route =
    path === "/api/v1/messages/send"
      ? "POST messages/send"
      : `${req.method} ${parts[0]}${parts.length > 1 ? "/:id" : ""}${parts[2] ? `/${parts[2]}` : ""}`;
  const id = parts[1];
  switch (route) {
    case "GET token/:id":
      return json(res, 200, { type: "token" });
    case "GET provider-definitions":
      return json(res, 200, definitions);
    case "POST providers": {
      const def = definitions.find((d) => d.key === body.providerKey);
      if (!def) return refused(res, 422, "validation_failed");
      for (const f of def.configFields)
        if (f.required && (body.config?.[f.key] === undefined || body.config?.[f.key] === ""))
          return refused(res, 422, "provider_config_invalid");
      const p = { id: randomUUID(), providerKey: body.providerKey, name: body.name };
      providers.set(p.id, p);
      return json(res, 201, p);
    }
    case "DELETE providers/:id":
      providers.delete(id);
      return json(res, 204);
    case "POST domains": {
      const d = {
        id: randomUUID(),
        name: body.name,
        status: "pending",
        checks: 0,
        records: records(body.name, body.receivingEnabled !== false),
      };
      domains.set(d.id, d);
      // Like a careful administrator: everything but the signature is already there.
      for (const r of d.records) if (r.purpose !== "dkim") publish(r);
      const { checks: _, ...shown } = d;
      return json(res, 201, shown);
    }
    case "GET domains/:id":
    case "POST domains/:id/check": {
      const d = domains.get(id);
      if (!d) return refused(res, 404, "not_found");
      if (req.method === "POST") {
        d.checks += 1;
        for (const r of d.records) publish(r);
        d.status = "verified";
        for (const r of d.records) r.status = "verified";
      }
      const { checks: _, ...shown } = d;
      return json(res, 200, shown);
    }
    case "POST mailboxes": {
      const mailboxId = randomUUID();
      mailboxes.add(mailboxId);
      inbound(
        mailboxId,
        "lina.ortiz@example.org",
        "Lina Ortiz",
        "Dinner on Friday?",
        "Hi! Are you free on Friday evening? I found a new place near the river.\n\nLina",
        42,
      );
      inbound(
        mailboxId,
        "orders@shop.example",
        "Green Shop",
        "Your order has shipped",
        "Your order 4821 left our warehouse today and should arrive on Tuesday.",
        180,
      );
      return json(res, 201, { id: mailboxId, name: body.name });
    }
    case "DELETE mailboxes/:id":
      mailboxes.delete(id);
      return json(res, 204);
    case "POST identities":
    case "POST aliases": {
      const taken = [...identities.values(), ...aliases.values()].some((v) => v.address === body.address);
      if (taken) return refused(res, 409, "address_in_use");
      const v = { ...body, id: randomUUID() };
      (parts[0] === "identities" ? identities : aliases).set(v.id, v);
      return json(res, 201, v);
    }
    case "DELETE identities/:id":
    case "DELETE aliases/:id": {
      const gone = identities.delete(id) || aliases.delete(id);
      return gone ? json(res, 204) : refused(res, 404, "not_found");
    }
    case "GET messages": {
      const mailboxId = url.searchParams.get("mailboxId");
      const perPage = Number(url.searchParams.get("perPage") ?? 25);
      const page = Number(url.searchParams.get("page") ?? 1);
      const all = messages
        .filter((m) => m.mailboxId === mailboxId)
        .sort((a, b) => b.createdAt.localeCompare(a.createdAt));
      const data = all.slice((page - 1) * perPage, page * perPage).map(({ textBody: _, ...m }) => m);
      return json(res, 200, {
        data,
        meta: {
          total: all.length,
          perPage,
          currentPage: page,
          lastPage: Math.max(1, Math.ceil(all.length / perPage)),
        },
      });
    }
    case "GET messages/:id": {
      const m = messages.find((x) => x.id === id);
      if (!m) return refused(res, 404, "not_found");
      m.isRead = true;
      // Mail that came in was sent to the mailbox's address.
      const to = m.to.length
        ? m.to
        : [...identities.values()].filter((i) => i.mailboxId === m.mailboxId).map((i) => i.address);
      const recipients = to.map((address) => ({ kind: "to", address }));
      return json(res, 200, { ...m, recipients, attachments: [] });
    }
    case "POST messages/send": {
      const key = req.headers["idempotency-key"] ?? "";
      if (sent.has(key)) return json(res, 202, sent.get(key));
      const identity = identities.get(body.identityId);
      if (!identity) return refused(res, 422, "validation_failed");
      const at = new Date().toISOString();
      const m = {
        id: randomUUID(),
        direction: "outbound",
        status: "queued",
        mailboxId: identity.mailboxId,
        identityId: body.identityId,
        subject: body.subject,
        fromAddress: body.from,
        fromName: identity.displayName,
        snippet: String(body.text).slice(0, 80),
        hasAttachments: false,
        isRead: true,
        receivedAt: null,
        sentAt: at,
        createdAt: at,
        to: body.to,
        textBody: body.text,
      };
      messages.push(m);
      const { textBody: _, ...shown } = m;
      sent.set(key, shown);
      return json(res, 202, shown);
    }
    default:
      return refused(res, 404, "not_found");
  }
}

createServer((req, res) => {
  const chunks = [];
  req.on("data", (c) => chunks.push(c));
  req.on("end", () => {
    const url = new URL(req.url ?? "/", "http://127.0.0.1");
    let body = {};
    try {
      body = chunks.length ? JSON.parse(Buffer.concat(chunks).toString("utf8")) : {};
    } catch {
      return refused(res, 400, "validation_failed");
    }
    answer(req, res, url, body);
  });
}).listen(port, "127.0.0.1");

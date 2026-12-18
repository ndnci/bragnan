// Test-only WebDAV server for the drives story of the end-to-end run (scripts/e2e.sh starts it on
// 127.0.0.1:$PORT). Files live in memory under /dav/files/ada/, for the user `ada` with the
// password `$PASSWORD`; it answers PROPFIND (depth 1), GET, PUT (If-None-Match: *), MOVE,
// DELETE and MKCOL, as Nextcloud does for what Bragnan uses. Never use it outside tests.
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18100);
const password = process.env.PASSWORD ?? "drive-pass";
const ROOT = "/dav/files/ada/";
const expected = `Basic ${Buffer.from(`ada:${password}`).toString("base64")}`;

/** path (no leading or trailing slash, "" for the root) → { folder, data, type, modified } */
const items = new Map();
const now = () => new Date();
const put = (path, data, type = "text/plain") =>
  items.set(path, { folder: false, data: Buffer.from(data), type, modified: now() });
const mkdir = (path) => items.set(path, { folder: true, modified: now() });
mkdir("");
mkdir("Projects");
put("Welcome.md", "# Welcome\n\nThese files live on a WebDAV server.\n", "text/markdown");
put("Projects/Garden plan.txt", "Tomatoes in April, beans in May.\n");
put("Projects/Budget.csv", "item,cost\nseeds,12\nsoil,30\n", "text/csv");

const parent = (path) => (path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "");
const escape = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const href = (path, folder) =>
  ROOT + path.split("/").filter(Boolean).map(encodeURIComponent).join("/") + (folder && path ? "/" : "");

function response(path, item) {
  const props = item.folder
    ? "<d:resourcetype><d:collection/></d:resourcetype>"
    : `<d:resourcetype/><d:getcontentlength>${item.data.length}</d:getcontentlength>` +
      `<d:getcontenttype>${escape(item.type)}</d:getcontenttype>`;
  return (
    `<d:response><d:href>${escape(href(path, item.folder))}</d:href><d:propstat><d:prop>${props}` +
    `<d:getlastmodified>${item.modified.toUTCString()}</d:getlastmodified></d:prop>` +
    `<d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`
  );
}

/** The item path of a request path or a Destination URL, or null outside the root. */
function itemPath(raw) {
  let p = raw;
  try {
    p = new URL(raw, `http://127.0.0.1:${port}`).pathname;
  } catch {
    return null;
  }
  p = decodeURIComponent(p);
  if (`${p}/` === ROOT) return "";
  if (!p.startsWith(ROOT)) return null;
  return p.slice(ROOT.length).replace(/\/+$/, "");
}

function send(res, status, body = "", type = "text/plain") {
  res.writeHead(status, { "content-type": type });
  res.end(body);
}

createServer((req, res) => {
  if (req.headers.authorization !== expected) {
    res.writeHead(401, { "www-authenticate": 'Basic realm="files"' });
    res.end();
    return;
  }
  const path = itemPath(req.url ?? "/");
  if (path === null) return send(res, 404);
  const chunks = [];
  req.on("data", (c) => chunks.push(c));
  req.on("end", () => {
    const item = items.get(path);
    switch (req.method) {
      case "PROPFIND": {
        if (!item) return send(res, 404);
        const listed = [response(path, item)];
        if (item.folder && req.headers.depth !== "0") {
          for (const [p, it] of items) if (p !== path && parent(p) === path) listed.push(response(p, it));
        }
        return send(
          res,
          207,
          `<?xml version="1.0" encoding="utf-8"?><d:multistatus xmlns:d="DAV:">${listed.join("")}</d:multistatus>`,
          "application/xml; charset=utf-8",
        );
      }
      case "GET":
        if (!item || item.folder) return send(res, 404);
        res.writeHead(200, { "content-type": item.type, "content-length": item.data.length });
        return res.end(item.data);
      case "PUT":
        if (!items.get(parent(path))?.folder) return send(res, 409);
        if (item && req.headers["if-none-match"] === "*") return send(res, 412);
        put(path, Buffer.concat(chunks), req.headers["content-type"] ?? "application/octet-stream");
        return send(res, item ? 204 : 201);
      case "MKCOL":
        if (item) return send(res, 405);
        mkdir(path);
        return send(res, 201);
      case "DELETE":
        if (!item || path === "") return send(res, 404);
        for (const p of [...items.keys()]) if (p === path || p.startsWith(`${path}/`)) items.delete(p);
        return send(res, 204);
      case "MOVE": {
        const target = itemPath(req.headers.destination ?? "");
        if (!item || target === null || target === "") return send(res, 400);
        if (items.has(target) && req.headers.overwrite === "F") return send(res, 412);
        for (const [p, it] of [...items]) {
          if (p === path || p.startsWith(`${path}/`)) {
            items.delete(p);
            items.set(target + p.slice(path.length), { ...it, modified: now() });
          }
        }
        return send(res, 201);
      }
      default:
        return send(res, 405);
    }
  });
}).listen(port, "127.0.0.1", () => console.log(`fake WebDAV on 127.0.0.1:${port}${ROOT}`));

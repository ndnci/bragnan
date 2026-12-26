// Test-only calendar services for the end-to-end run (scripts/e2e.sh starts it on 127.0.0.1:$PORT
// and lists that origin in BRAGNAN_CALENDAR_PRIVATE): a CalDAV server under /dav (user "ada",
// app password "app-password-1"; a "Work" calendar Ada may write and a read-only "Holidays") and an
// ICS feed at /feeds/school.ics. Events are placed around today so every view shows some.
// Never use it outside tests.
import { createServer } from "node:http";

const port = Number(process.env.PORT ?? 18098);
const USER = "ada";
const PASSWORD = "app-password-1";
const WORK = "/dav/calendars/ada/work/";
const HOLIDAYS = "/dav/calendars/ada/holidays/";

/** `YYYYMMDD` of today plus `days` (UTC). */
function day(days) {
  const d = new Date();
  d.setUTCDate(d.getUTCDate() + days);
  return d.toISOString().slice(0, 10).replaceAll("-", "");
}

function vevent(uid, lines) {
  return [
    "BEGIN:VCALENDAR",
    "VERSION:2.0",
    "PRODID:-//Bragnan tests//EN",
    "BEGIN:VEVENT",
    `UID:${uid}`,
    "DTSTAMP:20260101T000000Z",
    ...lines,
    "END:VEVENT",
    "END:VCALENDAR",
    "",
  ].join("\r\n");
}

let seq = 1;
/** href → { ics, etag, deleted } */
const resources = new Map();
function put(href, ics) {
  seq += 1;
  resources.set(href, { ics, etag: `"e${seq}"`, deleted: false });
}
/** Placed when the calendars are first asked for: a run that starts before midnight and tells this story
 * after it would look for them on the wrong day. */
let placed = false;
function place() {
  if (placed) return;
  placed = true;
  put(
    `${WORK}standup.ics`,
    vevent("standup@fake", [
      `DTSTART;TZID=Europe/Paris:${day(-3)}T093000`,
      `DTEND;TZID=Europe/Paris:${day(-3)}T094500`,
      "RRULE:FREQ=DAILY;COUNT=10",
      "SUMMARY:Team standup",
    ]),
  );
  put(
    `${WORK}review.ics`,
    vevent("review@fake", [
      `DTSTART:${day(1)}T130000Z`,
      `DTEND:${day(1)}T143000Z`,
      "SUMMARY:Design review",
      "LOCATION:Room 2",
    ]),
  );
  put(
    `${HOLIDAYS}founders.ics`,
    vevent("founders@fake", [
      `DTSTART;VALUE=DATE:${day(2)}`,
      `DTEND;VALUE=DATE:${day(3)}`,
      "SUMMARY:Office closed",
    ]),
  );
}

const feed = () =>
  [
    "BEGIN:VCALENDAR",
    "VERSION:2.0",
    "PRODID:-//Bragnan tests//EN",
    "X-WR-CALNAME:School holidays",
    "BEGIN:VEVENT",
    "UID:break@school",
    "DTSTAMP:20260101T000000Z",
    `DTSTART;VALUE=DATE:${day(4)}`,
    `DTEND;VALUE=DATE:${day(6)}`,
    "SUMMARY:School break",
    "END:VEVENT",
    "END:VCALENDAR",
    "",
  ].join("\r\n");

const ns =
  'xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:a="http://apple.com/ns/ical/"';
const multistatus = (inner) =>
  `<?xml version="1.0" encoding="utf-8"?><d:multistatus ${ns}>${inner}</d:multistatus>`;
const ok = (href, props) =>
  `<d:response><d:href>${href}</d:href><d:propstat><d:prop>${props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`;
const escape = (s) => s.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");

function calendarProps(href) {
  const work = href === WORK;
  const privileges = work
    ? "<d:privilege><d:read/></d:privilege><d:privilege><d:write/></d:privilege>"
    : "<d:privilege><d:read/></d:privilege>";
  return (
    `<d:resourcetype><d:collection/><c:calendar/></d:resourcetype><d:displayname>${work ? "Work" : "Holidays"}</d:displayname>` +
    `<a:calendar-color>${work ? "#3366FFFF" : "#22AA44FF"}</a:calendar-color>` +
    '<c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>' +
    `<d:current-user-privilege-set>${privileges}</d:current-user-privilege-set><cs:getctag>${seq}</cs:getctag>`
  );
}

function send(res, status, body = "", headers = {}) {
  res.writeHead(status, { "content-type": "application/xml; charset=utf-8", ...headers });
  res.end(body);
}

function dav(req, res, body) {
  place();
  const path = decodeURIComponent(new URL(req.url, "http://x").pathname);
  const calendars = [WORK, HOLIDAYS];
  const calendarOf = (p) => calendars.find((c) => p.startsWith(c) && p.length > c.length);
  switch (req.method) {
    case "PROPFIND": {
      const depth = req.headers.depth ?? "0";
      if (path === "/" || path === "/dav/" || path === "/dav")
        return send(
          res,
          207,
          multistatus(
            ok(
              path,
              "<d:current-user-principal><d:href>/dav/principals/ada/</d:href></d:current-user-principal>",
            ),
          ),
        );
      if (path === "/dav/principals/ada/")
        return send(
          res,
          207,
          multistatus(
            ok(path, "<c:calendar-home-set><d:href>/dav/calendars/ada/</d:href></c:calendar-home-set>"),
          ),
        );
      if (path === "/dav/calendars/ada/") {
        let inner = ok(path, "<d:resourcetype><d:collection/></d:resourcetype>");
        if (depth === "1") for (const c of calendars) inner += ok(c, calendarProps(c));
        return send(res, 207, multistatus(inner));
      }
      if (calendars.includes(path)) {
        let inner = ok(path, calendarProps(path));
        if (depth === "1")
          for (const [href, r] of resources)
            if (!r.deleted && href.startsWith(path))
              inner += ok(href, `<d:getetag>${r.etag}</d:getetag><d:resourcetype/>`);
        return send(res, 207, multistatus(inner));
      }
      return send(res, 404);
    }
    case "REPORT": {
      if (!calendars.includes(path)) return send(res, 404);
      // No sync-collection here: the client compares ETags instead.
      if (body.includes("sync-collection"))
        return send(res, 403, '<d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>');
      let inner = "";
      for (const part of body.split("<d:href>").slice(1)) {
        const href = part.split("</d:href>")[0];
        const r = resources.get(href);
        if (r && !r.deleted)
          inner += ok(
            href,
            `<d:getetag>${r.etag}</d:getetag><c:calendar-data>${escape(r.ics)}</c:calendar-data>`,
          );
      }
      return send(res, 207, multistatus(inner));
    }
    case "PUT": {
      const cal = calendarOf(path);
      if (!cal || cal === HOLIDAYS) return send(res, 403);
      const current = resources.get(path);
      const live = current && !current.deleted;
      if (live && req.headers["if-none-match"]) return send(res, 412);
      if (req.headers["if-match"] && (!live || req.headers["if-match"] !== current.etag))
        return send(res, 412);
      put(path, body);
      return send(res, live ? 204 : 201, "", { etag: resources.get(path).etag });
    }
    case "GET": {
      const r = resources.get(path);
      if (!r || r.deleted) return send(res, 404);
      return send(res, 200, r.ics, { "content-type": "text/calendar", etag: r.etag });
    }
    case "DELETE": {
      if (calendarOf(path) === HOLIDAYS) return send(res, 403);
      const r = resources.get(path);
      if (!r || r.deleted) return send(res, 404);
      if (req.headers["if-match"] && req.headers["if-match"] !== r.etag) return send(res, 412);
      seq += 1;
      r.deleted = true;
      return send(res, 204);
    }
    default:
      return send(res, 405);
  }
}

createServer((req, res) => {
  let body = "";
  req.on("data", (chunk) => (body += chunk));
  req.on("end", () => {
    const path = new URL(req.url, "http://x").pathname;
    if (req.method === "GET" && path === "/feeds/school.ics") {
      res.writeHead(200, { "content-type": "text/calendar; charset=utf-8" });
      return res.end(feed());
    }
    if (path === "/.well-known/caldav") return send(res, 301, "", { location: "/dav/" });
    // The server address itself leads to the principal too.
    if (path === "/" || path.startsWith("/dav")) {
      const expected = `Basic ${Buffer.from(`${USER}:${PASSWORD}`).toString("base64")}`;
      if (req.headers.authorization !== expected)
        return send(res, 401, "", { "www-authenticate": 'Basic realm="dav"' });
      return dav(req, res, body);
    }
    send(res, 404);
  });
}).listen(port, "127.0.0.1", () => console.log(`fake calendar on 127.0.0.1:${port}`));

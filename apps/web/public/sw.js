/* Bragnan service worker (W-017): shows Web Push notifications and opens the app on click, and opens the app
   from what this device keeps (ADR-0245).
   Payloads are encrypted end to end (RFC 8291); the browser decrypts them before this runs. */

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));

/* The page of the app and its files, put there by the app (src/lib/offline/shell.ts) when this device keeps them.
   Without them, everything goes to the server as if this were not here. Nothing of the API passes here. */
const SHELL = "bragnan-shell";
const FILES = "bragnan-files";
/* Pages that are not the app: signing in, what others are given, what the server answers itself. */
const ELSEWHERE =
  /^\/(api|login|setup|invite|shared|p|connect|import|auth|wake|maps|embed|robot-check|healthz|readyz|\.well-known)(\/|$)/;

self.addEventListener("fetch", (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== "GET" || url.origin !== self.location.origin) return;
  if (url.pathname.startsWith("/_next/static/")) event.respondWith(file(request, url));
  else if (request.mode === "navigate" && !ELSEWHERE.test(url.pathname))
    event.respondWith(page(request, url));
});

/* A file has another name when it changes: the one that is kept is the right one. */
async function file(request, url) {
  const kept = await caches.match(url.pathname, { cacheName: FILES });
  if (kept) return kept;
  const answer = await fetch(request);
  if (answer.ok && (await caches.has(SHELL))) {
    const copy = answer.clone();
    await caches
      .open(FILES)
      .then((files) => files.put(url.pathname, copy))
      .catch(() => undefined);
  }
  return answer;
}

/* The home page opens at once from here, and the app reads the server right after. Any other address asks the server
   first; the page kept is the same for all of them, and reads its address by itself. */
async function page(request, url) {
  const kept = await caches.match("/", { cacheName: SHELL });
  if (!kept) return fetch(request);
  if (url.pathname === "/" && !url.search) return kept;
  try {
    const answer = await fetch(request);
    return [502, 503, 504].includes(answer.status) ? kept : answer;
  } catch {
    return kept;
  }
}

self.addEventListener("push", (event) => {
  let data = {};
  try {
    data = event.data ? event.data.json() : {};
  } catch {
    data = {};
  }
  const title = typeof data.title === "string" && data.title ? data.title : "Bragnan";
  const url = typeof data.url === "string" ? data.url : "/";
  event.waitUntil(
    (async () => {
      await self.registration.showNotification(title, {
        body: typeof data.body === "string" ? data.body : undefined,
        tag: typeof data.tag === "string" ? data.tag : undefined,
        icon: "/icons/icon-192.png",
        badge: "/icons/badge-96.png",
        data: { url },
      });
      // An open page that just sent a test can say that it came all the way.
      if (typeof data.id !== "string") return;
      const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
      for (const client of windows) client.postMessage({ type: "bragnan:push", id: data.id });
    })(),
  );
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const target = new URL(event.notification.data?.url || "/", self.location.origin);
  // Only ever open pages of this app.
  if (target.origin !== self.location.origin) return;
  event.waitUntil(
    (async () => {
      const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
      for (const client of windows) {
        if (new URL(client.url).origin === target.origin && "focus" in client) {
          await client.focus();
          client.postMessage({ type: "bragnan:open", url: target.pathname + target.search });
          return;
        }
      }
      await self.clients.openWindow(target.href);
    })(),
  );
});

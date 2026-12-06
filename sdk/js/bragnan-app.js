// Bragnan app interface bridge (host API 1). Copy this file into your app's `ui/` folder and load
// it with <script src="bragnan-app.js"></script>.
//
// Your interface runs in a sandboxed frame with no network access and no cookies: it reaches
// Bragnan only through these messages, and only to call this app's own tools.
//
//   const ctx = await bragnan.ready();            // { appId, locale, theme }
//   const out = await bragnan.call("habit_summary", {}); // { content, summary }
//   bragnan.resize();                             // fit the frame to the page
//
// Tools that act outside Bragnan ask the person to confirm first.
(function () {
  "use strict";
  const PROTOCOL = 1;
  const pending = new Map();
  let next = 0;
  let context = null;
  let waiting = [];

  function send(message) {
    // The host checks that messages come from this frame; the frame's own origin is opaque.
    window.parent.postMessage(Object.assign({ bragnan: PROTOCOL }, message), "*");
  }

  window.addEventListener("message", function (event) {
    if (event.source !== window.parent) return;
    const m = event.data;
    if (!m || m.bragnan !== PROTOCOL) return;
    if (m.type === "context") {
      context = { appId: m.app_id, locale: m.locale, theme: m.theme };
      document.documentElement.dataset.theme = m.theme;
      document.documentElement.lang = m.locale;
      waiting.forEach(function (resolve) {
        resolve(context);
      });
      waiting = [];
      return;
    }
    const entry = typeof m.id === "string" && pending.get(m.id);
    if (!entry) return;
    pending.delete(m.id);
    if (typeof m.error === "string") entry.reject(new Error(m.error));
    else entry.resolve(m.ok);
  });

  function ready() {
    if (context) return Promise.resolve(context);
    return new Promise(function (resolve) {
      waiting.push(resolve);
      send({ type: "ready" });
    });
  }

  function call(tool, args) {
    if (typeof tool !== "string") return Promise.reject(new Error("tool must be a string"));
    const id = "c" + ++next;
    return new Promise(function (resolve, reject) {
      pending.set(id, { resolve: resolve, reject: reject });
      send({ type: "call", id: id, tool: tool, args: args || {} });
    });
  }

  function resize() {
    send({ type: "resize", height: Math.ceil(document.documentElement.scrollHeight) });
  }

  window.bragnan = Object.freeze({ ready: ready, call: call, resize: resize });
})();

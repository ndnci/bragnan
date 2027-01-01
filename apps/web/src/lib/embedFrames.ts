import { EMBED, policyOf, READY, sandboxOf, SITE_ALLOW, SITE_SANDBOX } from "@bragnan/client/embeds";

/**
 * The pages in which a widget shows another site, or code somebody pasted (ADR-0295). Each is empty until the page around it
 * says what to show: nothing of it is in an address, so that no link opens one on something chosen by a stranger. The policy
 * of the app stays as it is, and only these pages may load what is not from this Bragnan.
 */
export function embedFrame(path: string, nonce: string): { html: string; csp: string } | null {
  switch (path) {
    case EMBED.alone:
      return code(false);
    case EMBED.outside:
      return code(true);
    case EMBED.site:
      return site(nonce);
    default:
      return null;
  }
}

const HEAD = `<!doctype html><meta charset="utf-8"><meta name="robots" content="noindex"><title>Bragnan</title>`;

/** The code takes the place of this page, and keeps its policy and its walls: those are in its headers. */
function code(outside: boolean) {
  return {
    html: `${HEAD}<script>
addEventListener("message", function (e) {
  if (e.source !== parent || typeof e.data !== "string") return;
  document.open();
  document.write(e.data);
  document.close();
}, { once: true });
parent.postMessage("${READY}", "*");
</script>`,
    csp: `${policyOf(outside)}; sandbox ${sandboxOf(outside)}; frame-ancestors 'self'`,
  };
}

/** The site is one frame further: it may go from one of its pages to another, and never shows this Bragnan inside itself. */
function site(nonce: string) {
  return {
    html: `${HEAD}<style>html,body{margin:0;height:100%;overflow:hidden}iframe{display:block;width:100%;height:100%;border:0}</style>
<body><script nonce="${nonce}">
addEventListener("message", function (e) {
  if (e.source !== parent || e.origin !== location.origin || typeof e.data !== "string") return;
  var at;
  try { at = new URL(e.data); } catch (wrong) { return; }
  if (!/^https?:$/.test(at.protocol) || at.hostname === location.hostname) return;
  var frame = document.createElement("iframe");
  frame.title = at.hostname;
  frame.setAttribute("sandbox", "${SITE_SANDBOX}");
  frame.allow = "${SITE_ALLOW}";
  frame.src = at.href;
  document.body.replaceChildren(frame);
});
parent.postMessage("${READY}", location.origin);
</script></body>`,
    csp: [
      "default-src 'none'",
      `script-src 'nonce-${nonce}'`,
      "style-src 'unsafe-inline'",
      "frame-src https: http:",
      "base-uri 'none'",
      "form-action 'none'",
      "frame-ancestors 'self'",
    ].join("; "),
  };
}

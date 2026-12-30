import { isOutside, type OutsideCheckId } from "./robotCheck";

/**
 * The check of an outside service, in a frame of its own (ADR-0278): the sign-in page keeps its policy, and only this
 * page may load that service, whichever way somebody came to it. The addresses are those each service documents.
 */
interface Service {
  /** `{lang}` is replaced. */
  script: string;
  /** Read as a module. */
  module?: boolean;
  frames: string[];
  /** Beside its script, which the nonce lets in. */
  connects?: string[];
  styles?: string[];
  images?: string[];
  /** Shows it, once its script is there. `say`, `key`, `dark` and `lang` are defined; `box` is where it goes. */
  show: string;
}

const HCAPTCHA = ["https://hcaptcha.com", "https://*.hcaptcha.com"];

export const CHECK_SERVICES: Record<OutsideCheckId, Service> = {
  turnstile: {
    script: "https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit&onload=ready",
    frames: ["https://challenges.cloudflare.com"],
    show: `turnstile.render(box, { sitekey: key, theme: dark ? "dark" : "light", language: lang, size: "flexible",
      callback: answer, "expired-callback": gone, "error-callback": function () { failed(); return true; } });`,
  },
  hcaptcha: {
    script: "https://js.hcaptcha.com/1/api.js?render=explicit&onload=ready&hl={lang}",
    frames: HCAPTCHA,
    connects: HCAPTCHA,
    styles: HCAPTCHA,
    show: `hcaptcha.render(box, { sitekey: key, theme: dark ? "dark" : "light",
      callback: answer, "expired-callback": gone, "error-callback": failed });`,
  },
  recaptcha: {
    script: "https://www.google.com/recaptcha/api.js?render=explicit&onload=ready&hl={lang}",
    frames: ["https://www.google.com/recaptcha/", "https://recaptcha.google.com/recaptcha/"],
    connects: ["https://www.google.com/recaptcha/"],
    images: ["https://www.gstatic.com/recaptcha/"],
    show: `grecaptcha.render(box, { sitekey: key, theme: dark ? "dark" : "light",
      callback: answer, "expired-callback": gone, "error-callback": failed });`,
  },
  friendly_captcha: {
    script: "https://cdn.jsdelivr.net/npm/@friendlycaptcha/sdk@1.1.5/site.min.js",
    module: true,
    frames: ["https://*.frcapi.com"],
    show: `box.addEventListener("frc:widget.complete", function (e) { answer(e.detail.response); });
      box.addEventListener("frc:widget.expire", gone);
      box.addEventListener("frc:widget.error", failed);
      frcaptcha.createWidget({ element: box, sitekey: key, language: lang, startMode: "auto", theme: dark ? "dark" : "light" });`,
  },
};

/** A public key as the services write them: letters, digits, `-` and `_`. It goes into a page. */
const KEY = /^[A-Za-z0-9_-]{4,200}$/;
const LANG = /^[a-z]{2}(-[A-Z]{2})?$/;

/** The page and its policy; null when what is asked for is not one of these. */
export function checkFrame(asked: URLSearchParams, nonce: string): { html: string; csp: string } | null {
  const id = asked.get("service");
  const key = asked.get("key") ?? "";
  if (!isOutside(id) || !KEY.test(key)) return null;
  const said = asked.get("lang") ?? "";
  const lang = LANG.test(said) ? said : "en";
  const dark = asked.get("dark") === "1";
  const s = CHECK_SERVICES[id];
  const csp = [
    "default-src 'none'",
    `script-src 'nonce-${nonce}' 'strict-dynamic'`,
    ["style-src 'unsafe-inline'", ...(s.styles ?? [])].join(" "),
    ["img-src data:", ...(s.images ?? [])].join(" "),
    `frame-src ${s.frames.join(" ")}`,
    `connect-src ${(s.connects ?? s.frames).join(" ")}`,
    "worker-src blob:",
    "base-uri 'none'",
    "form-action 'none'",
    "frame-ancestors 'self'",
  ].join("; ");
  const src = s.script.replace("{lang}", lang).replaceAll("&", "&amp;");
  // Its size is told again and again: a service opens a window with pictures under its box, and says it to nobody.
  const html = `<!doctype html>
<html lang="${lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex"><meta name="color-scheme" content="${dark ? "dark" : "light"}">
<style>html,body{margin:0;background:transparent}#box{min-height:65px}</style></head><body><div id="box"></div>
<script nonce="${nonce}">
var key = ${JSON.stringify(key)}, lang = ${JSON.stringify(lang)}, dark = ${dark}, box = document.getElementById("box"), shown = 0;
function say(m) { parent.postMessage(m, location.origin); }
function answer(a) { say({ bragnanCheck: "answer", answer: String(a) }); }
function gone() { say({ bragnanCheck: "gone" }); }
function failed() { say({ bragnanCheck: "failed" }); }
function ready() { try { ${s.show} } catch (e) { failed(); } }
setInterval(function () {
  var most = box.getBoundingClientRect().bottom;
  document.querySelectorAll("iframe").forEach(function (f) {
    var r = f.getBoundingClientRect();
    if (r.top >= 0 && r.height > 1 && getComputedStyle(f).visibility === "visible") most = Math.max(most, r.bottom);
  });
  most = Math.ceil(most);
  if (most !== shown) say({ bragnanCheck: "size", height: (shown = most) });
}, 200);
</script>
<script nonce="${nonce}" id="service" src="${src}" ${s.module ? 'type="module"' : "async"}></script>
<script nonce="${nonce}">
var service = document.getElementById("service");
service.addEventListener("error", failed);
${s.module ? 'service.addEventListener("load", ready);' : ""}
</script></body></html>`;
  return { html, csp };
}

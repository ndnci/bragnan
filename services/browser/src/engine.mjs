// @ts-check
// The browsers the driver can start (ADR-0153). Each image has one, and says which with BROWSER_ENGINE:
//   full    Chromium with a window, on a virtual screen (ADR-0151)
//   light   Chromium without a window, made for servers
//   chrome  Google Chrome with a window; its image is made on the server that uses it
//   text    Lightpanda: it reads and fills in pages, and draws none
//   own     somebody's own browser, which runs elsewhere (ADR-0154): any image can drive it
// Everything after `connect` is the same for all of them; `draws` says whether a page can be looked at.
import { spawn } from "node:child_process";
import { connect as reach } from "node:net";
import { chromium as patched } from "patchright-core";
import { chromium } from "playwright-core";
import { ownBrowser } from "./own.mjs";
import { SCREEN, startScreen } from "./screen.mjs";

export const VIEWPORT = { width: 1280, height: 800 };

/**
 * @typedef {{ id: string, name: string, draws: boolean, window: boolean, remote?: boolean, camouflage?: boolean }} Engine
 * @typedef {{ proxy: string | undefined, locale: string, timezone: string, camouflage?: boolean, sound?: Record<string, string> }} Person
 */

/** @type {Record<string, Omit<Engine, "id">>} */
const ENGINES = {
  full: { name: "Chromium", draws: true, window: true, camouflage: true },
  light: { name: "Chromium", draws: true, window: false },
  chrome: { name: "Google Chrome", draws: true, window: true, camouflage: true },
  text: { name: "Lightpanda", draws: false, window: false },
  own: { name: "Chrome", draws: true, window: false, remote: true },
};

/** The one of this image. @param {string | undefined} id @returns {Engine} */
export function engineOf(id) {
  const known = ENGINES[id || "full"];
  if (!known) throw new Error(`Unknown browser: ${id}`);
  return { id: id || "full", ...known };
}

/** The arguments Lightpanda starts with. @param {number} port @param {Person} p */
export function lightpandaArguments(port, p) {
  return [
    "serve",
    "--host",
    "127.0.0.1",
    "--port",
    String(port),
    "--disable-metrics",
    "--locale",
    p.locale,
    "--timezone",
    p.timezone,
    // What hides a part of a page, and the frames a form may be in: a page is read as a person sees it.
    "--load-resources",
    "stylesheet",
    "--load-resources",
    "iframe",
    // Its destinations go through the session's proxy, its only way out.
    ...(p.proxy ? ["--http-proxy", p.proxy] : []),
  ];
}

const PORT = 9222;
const PATIENCE = 15_000;

/** Waits until something answers on the port. @returns {Promise<void>} */
async function answered() {
  const until = Date.now() + PATIENCE;
  for (;;) {
    const there = await new Promise((resolve) => {
      const s = reach(PORT, "127.0.0.1");
      s.once("connect", () => (s.destroy(), resolve(true)));
      s.once("error", () => resolve(false));
    });
    if (there) return;
    if (Date.now() > until) throw new Error("The browser did not start in time.");
    await new Promise((r) => setTimeout(r, 50));
  }
}

/** @param {Person} p */
async function lightpanda(p) {
  // It tells its makers how it is used unless it is told not to.
  const env = { ...process.env, LIGHTPANDA_DISABLE_TELEMETRY: "true" };
  const child = spawn("lightpanda", lightpandaArguments(PORT, p), {
    env,
    stdio: ["ignore", "ignore", "pipe"],
  });
  let said = "";
  child.stderr?.on("data", (d) => (said = (said + d).slice(-2000)));
  const gone = new Promise((_, reject) => {
    child.once("error", reject);
    child.once("exit", (code) => reject(new Error(`The browser stopped (${code}). ${said}`)));
  });
  gone.catch(() => undefined);
  await Promise.race([answered(), gone]);
  // By its socket, not by its address: that one would be asked for through the proxy.
  return chromium.connectOverCDP(`ws://127.0.0.1:${PORT}/`);
}

/**
 * What starts the browser and drives it. Patchright is Playwright without the marks it leaves for a page to find
 * (ADR-0155): nothing is made up about the browser or the computer. Only when an administrator asked for it.
 * @param {Engine} engine @param {Person} p
 */
export function launcherOf(engine, p) {
  // The same program, whose types are its own.
  return engine.camouflage && p.camouflage
    ? /** @type {typeof chromium} */ (/** @type {unknown} */ (patched))
    : chromium;
}

/** Starts the browser of this image. @param {Engine} engine @param {Person} p */
export async function startBrowser(engine, p) {
  if (engine.id === "text") return lightpanda(p);
  if (engine.remote) return ownBrowser(process.env.BROWSER_ADDRESS, p.proxy);
  // The time zone is the one of the whole browser, rather than one put on each page.
  const env = { ...process.env, ...p.sound, TZ: p.timezone };
  return launcherOf(engine, p).launch({
    // A window, as people have: many sites refuse a browser without one, and draw their pages differently.
    headless: !engine.window,
    ...(engine.id === "chrome" ? { channel: "chrome" } : {}),
    env: engine.window ? { ...env, DISPLAY: await startScreen() } : env,
    // The container is the sandbox: no capabilities, so Chromium's own sandbox cannot start.
    chromiumSandbox: false,
    // Pages are silent, unless they are a call that is listened to (ADR-0222). There is no microphone and no camera
    // to give, and what a call says goes by the proxy like everything else.
    ...(p.sound ? { ignoreDefaultArgs: ["--mute-audio"] } : {}),
    args: [
      ...(p.sound
        ? [
            "--autoplay-policy=no-user-gesture-required",
            "--deny-permission-prompts",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
          ]
        : []),
      "--no-first-run",
      "--disable-background-networking",
      "--disable-sync",
      `--lang=${p.locale}`,
      // What the page does not have of the window: the tabs and the address.
      ...(engine.window
        ? [`--window-size=${VIEWPORT.width},${VIEWPORT.height + 88}`, "--window-position=40,40"]
        : []),
    ],
    // Every destination goes through the proxy, the loopback too (Chromium skips the proxy for it
    // otherwise, and the container's own loopback has nothing to offer).
    ...(p.proxy ? { proxy: { server: p.proxy, bypass: "<-loopback>" } } : {}),
  });
}

/** What each page is opened with. @param {Engine} engine @param {string} locale */
export function contextOf(engine, locale) {
  return /** @type {import("playwright-core").BrowserContextOptions} */ ({
    acceptDownloads: true,
    viewport: VIEWPORT,
    // The one there is: else a page is told that the screen is as small as the page.
    ...(engine.window || engine.remote ? { screen: SCREEN } : {}),
    serviceWorkers: "block",
    locale,
  });
}

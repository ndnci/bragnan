import { existsSync, readdirSync } from "node:fs";
import type { NextConfig } from "next";
import createNextIntlPlugin from "next-intl/plugin";

const withNextIntl = createNextIntlPlugin("./src/i18n/request.ts");

// Where the Rust API listens. In production a reverse proxy serves both on one origin;
// in development Next.js forwards /api and probes to it.
const apiUrl = process.env.BRAGNAN_API_URL ?? "http://127.0.0.1:8080";

const securityHeaders = [
  { key: "X-Content-Type-Options", value: "nosniff" },
  { key: "X-Frame-Options", value: "DENY" },
  { key: "Referrer-Policy", value: "no-referrer" },
  { key: "Permissions-Policy", value: "camera=(self), geolocation=(self), microphone=(self)" },
  { key: "Cross-Origin-Opener-Policy", value: "same-origin" },
];

// The static demo (ADR-0047): the same app exported as files under a base path, its API answered
// in the browser by the demo's service worker (packages/demo). No server, so no rewrites or
// headers: the demo's host sets what it can.
const demo = process.env.BRAGNAN_DEMO_BUILD === "1";
const basePath = demo ? (process.env.BRAGNAN_DEMO_BASE_PATH ?? "/demo").replace(/\/$/, "") : "";

// The pictures of the arrangements of the home screen that this build has (scripts/screenshots/layouts.sh): none in
// development, where the app draws them instead.
const LAYOUTS = "./public/layouts";
const pictures = existsSync(LAYOUTS)
  ? readdirSync(LAYOUTS).flatMap((file) => /^(.+)-light\.webp$/.exec(file)?.[1] ?? [])
  : [];
const env = { NEXT_PUBLIC_LAYOUT_PICTURES: pictures.join(",") };

const demoConfig: NextConfig = {
  reactStrictMode: true,
  output: "export",
  basePath,
  trailingSlash: true,
  images: { unoptimized: true },
  transpilePackages: [
    "@bragnan/client",
    "@bragnan/i18n",
    "@bragnan/maps",
    "@bragnan/presence",
    "@bragnan/sdk",
    "@bragnan/wake",
  ],
  env: { ...env, NEXT_PUBLIC_BRAGNAN_DEMO: "1", NEXT_PUBLIC_BASE_PATH: basePath },
};

/**
 * How long this server waits for the API, which has its own limits: a little more than the longest of them (what the
 * voice service writes down, 300 s). Without it, everything that takes more than 30 s is cut.
 */
const API_WAIT_MS = 330_000;

const config: NextConfig = {
  reactStrictMode: true,
  poweredByHeader: false,
  env,
  output: "standalone",
  experimental: { proxyTimeout: API_WAIT_MS },
  transpilePackages: [
    "@bragnan/client",
    "@bragnan/i18n",
    "@bragnan/maps",
    "@bragnan/presence",
    "@bragnan/sdk",
    "@bragnan/wake",
  ],
  async rewrites() {
    return [
      { source: "/api/:path*", destination: `${apiUrl}/api/:path*` },
      { source: "/healthz", destination: `${apiUrl}/healthz` },
      { source: "/readyz", destination: `${apiUrl}/readyz` },
      { source: "/.well-known/bragnan", destination: `${apiUrl}/.well-known/bragnan` },
      // OpenAI sends a ChatGPT sign-in back to http://127.0.0.1:<this port>/auth/callback (ADR-0070).
      { source: "/auth/callback", destination: `${apiUrl}/api/v1/providers/chatgpt/callback` },
    ];
  },
  async headers() {
    // The API sets its own headers (framing of file previews and app interfaces included).
    return [
      // So do the check against robots, which the sign-in page frames, and the frames of a page (src/proxy.ts).
      { source: "/((?!api/|robot-check$|embed/(?:site|alone|outside)$).*)", headers: securityHeaders },
      // What listens for the phrase (packages/wake): the engine and its model, whose version names their folder…
      {
        source: "/wake/:path*",
        headers: [{ key: "Cache-Control", value: "public, max-age=31536000, immutable" }],
      },
      // …and the small files around them, which also change with a version of Bragnan.
      ...["/wake/phone.html", "/wake/:version/:file(worker.js|phone.js|tap.js)"].map((source) => ({
        source,
        headers: [{ key: "Cache-Control", value: "no-cache" }],
      })),
      // The page of the streets (packages/maps) is shown inside an answer; its files are in a folder named by the
      // version of the library, and ours among them change with a version of Bragnan.
      {
        source: "/maps/:path*",
        headers: [
          { key: "X-Frame-Options", value: "SAMEORIGIN" },
          { key: "Cache-Control", value: "no-cache" },
        ],
      },
    ];
  },
};

export default withNextIntl(demo ? demoConfig : config);

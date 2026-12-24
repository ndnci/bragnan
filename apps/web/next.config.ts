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
  { key: "Permissions-Policy", value: "camera=(), geolocation=(), microphone=(self)" },
  { key: "Cross-Origin-Opener-Policy", value: "same-origin" },
];

// The static demo (ADR-0047): the same app exported as files under a base path, its API answered
// in the browser by the demo's service worker (packages/demo). No server, so no rewrites or
// headers: the demo's host sets what it can.
const demo = process.env.BRAGNAN_DEMO_BUILD === "1";
const basePath = demo ? (process.env.BRAGNAN_DEMO_BASE_PATH ?? "/demo").replace(/\/$/, "") : "";

const demoConfig: NextConfig = {
  reactStrictMode: true,
  output: "export",
  basePath,
  trailingSlash: true,
  images: { unoptimized: true },
  transpilePackages: [
    "@bragnan/client",
    "@bragnan/i18n",
    "@bragnan/presence",
    "@bragnan/sdk",
    "@bragnan/wake",
  ],
  env: { NEXT_PUBLIC_BRAGNAN_DEMO: "1", NEXT_PUBLIC_BASE_PATH: basePath },
};

const config: NextConfig = {
  reactStrictMode: true,
  poweredByHeader: false,
  output: "standalone",
  transpilePackages: [
    "@bragnan/client",
    "@bragnan/i18n",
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
      { source: "/((?!api/).*)", headers: securityHeaders },
      // The files that listen for the phrase: their folder has the version in its name (packages/wake).
      {
        source: "/wake/:path*",
        headers: [{ key: "Cache-Control", value: "public, max-age=31536000, immutable" }],
      },
      // This one is not: it names the version.
      { source: "/wake/phone.html", headers: [{ key: "Cache-Control", value: "no-cache" }] },
    ];
  },
};

export default withNextIntl(demo ? demoConfig : config);

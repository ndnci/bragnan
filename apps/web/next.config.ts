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

const config: NextConfig = {
  reactStrictMode: true,
  poweredByHeader: false,
  output: "standalone",
  transpilePackages: ["@bragnan/i18n", "@bragnan/sdk"],
  async rewrites() {
    return [
      { source: "/api/:path*", destination: `${apiUrl}/api/:path*` },
      { source: "/healthz", destination: `${apiUrl}/healthz` },
      { source: "/readyz", destination: `${apiUrl}/readyz` },
      { source: "/.well-known/bragnan", destination: `${apiUrl}/.well-known/bragnan` },
    ];
  },
  async headers() {
    // The API sets its own headers (framing of file previews and app interfaces included).
    return [{ source: "/((?!api/).*)", headers: securityHeaders }];
  },
};

export default withNextIntl(config);

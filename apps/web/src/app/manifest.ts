import type { MetadataRoute } from "next";

export const dynamic = "force-static";
const base = process.env.NEXT_PUBLIC_BASE_PATH ?? "";

/** Web app manifest (W-017): installable app with the Bragnan mark. */
export default function manifest(): MetadataRoute.Manifest {
  return {
    // Who this app is, whatever its first address becomes.
    id: `${base}/`,
    name: "Bragnan",
    short_name: "Bragnan",
    description:
      "An open-source personal AI that remembers, works, learns and lives on your own infrastructure.",
    start_url: `${base}/`,
    scope: `${base}/`,
    display: "standalone",
    background_color: "#05021a",
    theme_color: "#05021a",
    // Made from docs/assets/brand by scripts/brand-assets.mjs.
    icons: [
      { src: `${base}/icons/icon-192.png`, sizes: "192x192", type: "image/png", purpose: "any" },
      { src: `${base}/icons/icon-512.png`, sizes: "512x512", type: "image/png", purpose: "any" },
      { src: `${base}/icons/maskable-512.png`, sizes: "512x512", type: "image/png", purpose: "maskable" },
    ],
  };
}

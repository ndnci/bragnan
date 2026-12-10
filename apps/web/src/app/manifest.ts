import type { MetadataRoute } from "next";

/** Web app manifest (W-017): installable app with the Bragnan mark. */
export default function manifest(): MetadataRoute.Manifest {
  return {
    name: "Bragnan",
    short_name: "Bragnan",
    description:
      "An open-source personal AI that remembers, works, learns and lives on your own infrastructure.",
    start_url: "/",
    scope: "/",
    display: "standalone",
    background_color: "#05021a",
    theme_color: "#05021a",
    // Made from docs/assets/brand by scripts/brand-assets.mjs.
    icons: [
      { src: "/icons/icon-192.png", sizes: "192x192", type: "image/png", purpose: "any" },
      { src: "/icons/icon-512.png", sizes: "512x512", type: "image/png", purpose: "any" },
      { src: "/icons/maskable-512.png", sizes: "512x512", type: "image/png", purpose: "maskable" },
    ],
  };
}

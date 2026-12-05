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
    background_color: "#14121f",
    theme_color: "#14121f",
    icons: [{ src: "/icon.svg", sizes: "any", type: "image/svg+xml", purpose: "any" }],
  };
}

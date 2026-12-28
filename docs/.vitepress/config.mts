// Sample text in other languages, on purpose. cspell:ignore Apparence Accueil cette demarrage Démarrage Français privé propre précédente rapide Revenir suivante Votre votre
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type DefaultTheme } from "vitepress";
import { allPages, menu } from "./menu.mts";
import { findRelease, releaseFiles } from "./release-files.mts";

// Where the site is served and which repository it documents come from the environment, so the
// same sources build for any fork: DOCS_BASE (e.g. /bragnan/ on GitHub Pages) and
// DOCS_REPOSITORY_URL (e.g. https://github.com/<owner>/bragnan). BRAGNAN_DOCS_URL,
// BRAGNAN_INSTALL_URL and BRAGNAN_CLOUD_URL, when set, are the project's own addresses.
const base = process.env.DOCS_BASE ?? "/";
const repo = process.env.DOCS_REPOSITORY_URL?.replace(/\/$/, "");
// The project's managed hosting (BRAGNAN_CLOUD_URL, e.g. https://www.bragnan.com): a menu entry when set.
const cloudUrl = process.env.BRAGNAN_CLOUD_URL?.trim().replace(/\/$/, "") || undefined;
const docsDir = resolve(dirname(fileURLToPath(import.meta.url)), "..");
// The latest release: deployment files and commands are shown as it published them.
const release = findRelease(resolve(docsDir, ".."), repo);

const adrs: DefaultTheme.SidebarItem[] = readdirSync(join(docsDir, "architecture/adr"))
  .filter((f) => /^\d{4}-.*\.md$/.test(f))
  .sort()
  .map((f) => {
    const title = readFileSync(join(docsDir, "architecture/adr", f), "utf8").split("\n")[0]!;
    return {
      text: title.replace(/^#\s*ADR-?\s*/, "").replace(/^(\d{4})\s*[—:-]\s*/, "$1 · "),
      link: `/architecture/adr/${f.replace(/\.md$/, "")}`,
    };
  });

const sidebar = menu(adrs);
allPages(docsDir, sidebar);

export default defineConfig({
  base,
  title: "Bragnan",
  description: "Your own intelligence: a private assistant on your own infrastructure.",
  cleanUrls: true,
  // The folders' README.md files are their index pages, as they are on the repository.
  rewrites: {
    "apps/README.md": "apps/index.md",
    "architecture/adr/README.md": "architecture/adr/index.md",
  },
  lastUpdated: false,
  srcExclude: ["assets/**", "scripts/**", "node_modules/**"],
  // The site's own address (BRAGNAN_DOCS_URL, e.g. https://docs.bragnan.com) gives it a sitemap.
  sitemap: release.docsUrl ? { hostname: `${release.docsUrl}/` } : undefined,
  head: [
    ["link", { rel: "icon", type: "image/png", href: `${base}favicon.png` }],
    ["meta", { name: "theme-color", content: "#05021a" }],
  ],
  // Links to files outside docs/ (source, examples, .env.example) go to the repository when
  // its address is known, and are left alone otherwise.
  ignoreDeadLinks: repo ? false : [/^(\.\/)?(\.\.\/)+/],
  markdown: {
    config(md) {
      releaseFiles(md, resolve(docsDir, ".."), release);
      // Inline code is shown as written: `{{secret.NAME}}` is not a Vue expression.
      const code = md.renderer.rules.code_inline!;
      md.renderer.rules.code_inline = (tokens, idx, options, env, self) => {
        tokens[idx]!.attrSet("v-pre", "");
        return code(tokens, idx, options, env, self);
      };
      if (!repo) return;
      const rule = md.renderer.rules.link_open;
      md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
        const href = tokens[idx]!.attrGet("href");
        if (href && !/^[a-z]+:|^#|^\//i.test(href) && env.realPath) {
          const target = resolve(dirname(env.realPath), href.split("#")[0]!);
          const rel = relative(docsDir, target);
          if (rel.startsWith("..")) {
            const path = relative(resolve(docsDir, ".."), target);
            tokens[idx]!.attrSet(
              "href",
              `${repo}/blob/main/${path}${href.includes("#") ? "#" + href.split("#")[1] : ""}`,
            );
          }
        }
        return rule ? rule(tokens, idx, options, env, self) : self.renderToken(tokens, idx, options);
      };
    },
  },
  themeConfig: {
    // Only the home page and the quickstart are translated: the language menu goes to the
    // other language's home page rather than to a page that does not exist.
    i18nRouting: false,
    logo: "/logo.png",
    search: { provider: "local" },
    socialLinks: repo
      ? [
          { icon: "github", link: repo },
          { icon: "discord", link: "https://discord.gg/mxJagshw8j" },
          { icon: "reddit", link: "https://www.reddit.com/r/bragnan/" },
          { icon: "x", link: "https://x.com/bragnan_" },
          { icon: "facebook", link: "https://www.facebook.com/bragnan.agent" },
          { icon: "youtube", link: "https://www.youtube.com/@bragnan_official" },
        ]
      : [],
    editLink: repo ? { pattern: `${repo}/edit/main/docs/:path` } : undefined,
    footer: { message: "Apache-2.0 licensed." },
  },
  locales: {
    root: {
      label: "English",
      lang: "en",
      themeConfig: {
        nav: [
          { text: "Guide", link: "/guide/quickstart" },
          // The static demo is published next to the site (ADR-0047), not one of its pages.
          { text: "Demo", link: "/demo/", target: "_blank" },
          {
            text: "Install",
            link: "/operations/install",
            activeMatch: "^/operations/install(-(windows|mac|linux))?$",
          },
          { text: "API", link: "/reference/api" },
          { text: "Architecture", link: "/architecture/overview" },
          { text: "Changelog", link: "/changelog" },
          ...(cloudUrl ? [{ text: "Managed hosting", link: cloudUrl }] : []),
        ],
        sidebar: { "/": sidebar },
      },
    },
    fr: {
      label: "Français",
      lang: "fr",
      title: "Bragnan",
      description: "Votre propre intelligence : un assistant privé sur votre infrastructure.",
      themeConfig: {
        nav: [
          { text: "Démarrage rapide", link: "/fr/guide/demarrage-rapide" },
          { text: "Documentation (anglais)", link: "/guide/what-is-bragnan" },
        ],
        sidebar: {
          "/fr/": [
            {
              text: "Pour commencer",
              items: [
                { text: "Accueil", link: "/fr/" },
                { text: "Démarrage rapide", link: "/fr/guide/demarrage-rapide" },
              ],
            },
          ],
        },
        outline: { label: "Sur cette page" },
        docFooter: { prev: "Page précédente", next: "Page suivante" },
        lastUpdated: { text: "Mis à jour" },
        returnToTopLabel: "Revenir en haut",
        sidebarMenuLabel: "Menu",
        darkModeSwitchLabel: "Apparence",
        langMenuLabel: "Langue",
      },
    },
  },
});

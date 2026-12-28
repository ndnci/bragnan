// Sample text in other languages, on purpose. cspell:ignore Apparence Accueil cette demarrage Démarrage Français privé propre précédente rapide Revenir suivante Votre votre
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type DefaultTheme } from "vitepress";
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

const sidebar: DefaultTheme.Sidebar = {
  "/": [
    {
      text: "Getting started",
      items: [
        { text: "What Bragnan is", link: "/guide/what-is-bragnan" },
        { text: "Quickstart", link: "/guide/quickstart" },
        { text: "First steps", link: "/guide/first-steps" },
        { text: "Models and costs", link: "/guide/models" },
        { text: "Notes of a recording", link: "/guide/recordings" },
        { text: "Talk in real time", link: "/guide/talk" },
        { text: "Interpreter", link: "/guide/interpreter" },
        { text: "Phone calls", link: "/guide/phone-calls" },
        { text: "Notes of video calls", link: "/guide/calls" },
        { text: "Use a subscription you already have", link: "/guide/subscriptions" },
        { text: "Your profile and your spaces", link: "/guide/profile-and-spaces" },
        { text: "Email accounts", link: "/guide/email" },
        { text: "Your own domain", link: "/guide/domains" },
        { text: "Moving from another assistant", link: "/guide/import-from-another-assistant" },
        { text: "Your backups", link: "/guide/backups" },
        { text: "A tour of the features", link: "/guide/features" },
        { text: "Answers you can see and use", link: "/guide/answers" },
        { text: "Deep research and budgets", link: "/guide/deep-research" },
        { text: "Private requests", link: "/guide/private-requests" },
        { text: "Virtual cards", link: "/guide/virtual-cards" },
        { text: "Tasks left to Bragnan", link: "/guide/tasks" },
        { text: "Goals", link: "/guide/goals" },
        { text: "Files", link: "/guide/files" },
        { text: "Packs", link: "/guide/packs" },
        { text: "Tidying the memory", link: "/guide/memory-tidying" },
        { text: "Messages that never mix", link: "/guide/inbox-subjects" },
        { text: "Chat apps", link: "/guide/chat-apps" },
        { text: "Calendars", link: "/guide/calendars" },
        { text: "Tables", link: "/guide/tables" },
        { text: "Contacts", link: "/guide/contacts" },
        { text: "Bank accounts", link: "/guide/bank" },
        { text: "Health data", link: "/guide/health-data" },
        { text: "Notes and comments", link: "/guide/notes" },
        { text: "GitHub", link: "/guide/github" },
        { text: "Connect an API", link: "/guide/apis" },
        { text: "Your own checks", link: "/guide/checks" },
        { text: "Ways out", link: "/guide/ways-out" },
        { text: "The workshop", link: "/guide/workshop" },
        { text: "Training a model", link: "/guide/training" },
        { text: "Bragnan for a team", link: "/guide/team" },
        { text: "Roles", link: "/guide/roles" },
        { text: "Autonomy", link: "/guide/autonomy" },
      ],
    },
    {
      text: "Running an instance",
      collapsed: false,
      items: [
        { text: "All in one container", link: "/operations/all-in-one" },
        { text: "Installing", link: "/operations/install" },
        { text: "Docker Compose", link: "/operations/docker-compose" },
        { text: "Coolify, Dokploy, OpenShip", link: "/operations/platforms" },
        { text: "Settings", link: "/operations/settings" },
        { text: "Updates", link: "/operations/updates" },
        { text: "The manager", link: "/operations/manager" },
        { text: "Domains", link: "/operations/domains" },
        { text: "A way in without an open port", link: "/operations/way-in" },
        { text: "Health center", link: "/operations/health" },
        { text: "Server activity", link: "/operations/server-activity" },
        { text: "The count of installations", link: "/operations/install-count" },
        { text: "Resource use", link: "/operations/resources" },
        { text: "Statistics and costs", link: "/operations/statistics" },
        { text: "Files and storage", link: "/operations/files" },
        { text: "Command line of the server", link: "/operations/cli" },
      ],
    },
    {
      text: "Features",
      collapsed: true,
      items: [
        { text: "Automations", link: "/operations/automations" },
        { text: "Single sign-on", link: "/operations/single-sign-on" },
        { text: "Company directory", link: "/operations/company-directory" },
        { text: "Email and calendar sign-in (OAuth)", link: "/operations/oauth" },
        { text: "Calendars", link: "/operations/calendars" },
        { text: "Contacts", link: "/operations/contacts" },
        { text: "Drives", link: "/operations/drives" },
        { text: "Notifications", link: "/operations/notifications" },
        { text: "Chat apps", link: "/operations/chat-apps" },
        { text: "MCP servers", link: "/operations/mcp" },
        { text: "Code sandbox and browser", link: "/operations/sandbox" },
        { text: "The sandbox on other machines", link: "/operations/sandbox-machines" },
        { text: "Web search and papers", link: "/operations/web-search" },
        { text: "Science kits", link: "/operations/kits" },
        { text: "Training services", link: "/operations/training" },
        { text: "Traces", link: "/operations/traces" },
        { text: "Voice", link: "/operations/voice" },
        { text: "Bragnan in other programs", link: "/operations/openai-address" },
        { text: "Models on your server", link: "/operations/local-models" },
        { text: "Addresses on your domain", link: "/operations/own-addresses" },
        { text: "Local embeddings", link: "/operations/local-embeddings" },
        { text: "Memory evaluation", link: "/operations/evaluation" },
      ],
    },
    {
      text: "Devices",
      collapsed: true,
      items: [
        { text: "Phone app", link: "/operations/mobile" },
        { text: "Publishing the phone app", link: "/operations/mobile-publishing" },
        { text: "Computer", link: "/guide/desktop" },
        { text: "Bragnan working on your computer", link: "/guide/computers" },
        { text: "Coding agents", link: "/guide/coding-agents" },
        { text: "Your assistant in your own browser", link: "/guide/browser" },
        { text: "Terminal", link: "/guide/terminal" },
        { text: "Browser extension", link: "/operations/extension" },
      ],
    },
    {
      text: "Apps and the SDK",
      collapsed: true,
      items: [
        { text: "Writing apps", link: "/apps/" },
        { text: "JavaScript apps", link: "/apps/javascript" },
        { text: "Python apps", link: "/apps/python" },
        { text: "Manifest", link: "/apps/manifest" },
        { text: "Interfaces", link: "/apps/interfaces" },
        { text: "ABI", link: "/apps/abi" },
        { text: "Registries", link: "/apps/registry" },
        { text: "Skills", link: "/apps/skills" },
        { text: "Showing how you do it", link: "/guide/demonstrations" },
      ],
    },
    {
      text: "API",
      collapsed: true,
      items: [
        { text: "Overview, curl and SDK", link: "/reference/api" },
        { text: "Endpoints", link: "/reference/api-endpoints" },
        { text: "Protocols and versions", link: "/reference/protocols" },
        { text: "Changelog", link: "/reference/changelog" },
      ],
    },
    {
      text: "Security and data",
      collapsed: true,
      items: [
        { text: "Threat model", link: "/security/threat-model" },
        { text: "Watched actions", link: "/security/watched-actions" },
        { text: "Hiding personal data", link: "/security/personal-data" },
        { text: "Data retention", link: "/security/data-retention" },
        { text: "Reporting a vulnerability", link: "/security/policy" },
      ],
    },
    {
      text: "Architecture",
      collapsed: true,
      items: [
        { text: "Overview", link: "/architecture/overview" },
        { text: "Requirements matrix", link: "/architecture/requirements-matrix" },
        { text: "Decisions (ADRs)", link: "/architecture/adr/", collapsed: true, items: adrs },
      ],
    },
    { text: "Contributing", link: "/contributing" },
  ],
};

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
          { text: "Install", link: "/operations/install" },
          { text: "API", link: "/reference/api" },
          { text: "Architecture", link: "/architecture/overview" },
          ...(cloudUrl ? [{ text: "Managed hosting", link: cloudUrl }] : []),
        ],
        sidebar,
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

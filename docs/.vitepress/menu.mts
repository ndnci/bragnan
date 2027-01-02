// The menu of the documentation, by what people want to do. Every page is in it once: `allPages` stops the build
// when one is missing, there twice, or gone.
import { readdirSync } from "node:fs";
import { join, relative } from "node:path";
import type { DefaultTheme } from "vitepress";

type Item = DefaultTheme.SidebarItem;
const page = (text: string, link: string): Item => ({ text, link });
const section = (text: string, items: Item[], collapsed = true): Item => ({ text, collapsed, items });

export const menu = (adrs: Item[]): Item[] => [
  section(
    "Getting started",
    [
      page("What Bragnan is", "/guide/what-is-bragnan"),
      page("Quickstart", "/guide/quickstart"),
      page("First steps", "/guide/first-steps"),
      page("A tour of the features", "/guide/features"),
      page("Moving from another assistant", "/guide/import-from-another-assistant"),
      page("Changelog", "/changelog"),
    ],
    false,
  ),
  section(
    "Install and update",
    [
      page("On a server or a VPS", "/operations/install"),
      page("On Windows", "/operations/install-windows"),
      page("On a Mac", "/operations/install-mac"),
      page("On a Linux computer", "/operations/install-linux"),
      page("On Coolify, Dokploy, OpenShip", "/operations/platforms"),
      page("All in one container", "/operations/all-in-one"),
      page("Docker Compose", "/operations/docker-compose"),
      page("Podman", "/operations/podman"),
      page("Without containers", "/operations/without-containers"),
      page("Updates", "/operations/updates"),
      page("The manager", "/operations/manager"),
      page("Terminal of the server", "/operations/server-terminal"),
      page("Domains", "/operations/domains"),
      page("A way in without an open port", "/operations/way-in"),
    ],
    false,
  ),
  section("Asking and talking", [
    page("Models and costs", "/guide/models"),
    page("Use a subscription you already have", "/guide/subscriptions"),
    page("Answers you can see and use", "/guide/answers"),
    page("Deep research and budgets", "/guide/deep-research"),
    page("Commands", "/guide/commands"),
    page("What every request starts with", "/guide/usual-options"),
    page("Accept everything", "/guide/accept-everything"),
    page("Fast mode", "/guide/fast-mode"),
    page("Private requests", "/guide/private-requests"),
    page("Talk in real time", "/guide/talk"),
    page("Interpreter", "/guide/interpreter"),
    page("Phone calls", "/guide/phone-calls"),
    page("Notes of a recording", "/guide/recordings"),
    page("Notes of video calls", "/guide/calls"),
  ]),
  section("Organising your work", [
    page("Tasks left to Bragnan", "/guide/tasks"),
    page("Goals", "/guide/goals"),
    page("Automations", "/operations/automations"),
    page("Notes and comments", "/guide/notes"),
    page("Pages", "/guide/pages"),
    page("Home", "/guide/home"),
    page("Tables", "/guide/tables"),
    page("Files", "/guide/files"),
    page("Instructions of a topic", "/guide/topic-instructions"),
    page("Reading your day again", "/guide/memory-at-night"),
    page("Tidying the memory", "/guide/memory-tidying"),
    page("Showing how you do it", "/guide/demonstrations"),
    page("Packs", "/guide/packs"),
    page("The workshop", "/guide/workshop"),
    page("Training a model", "/guide/training"),
  ]),
  section("Connecting your accounts", [
    page("Email accounts", "/guide/email"),
    page("Your own domain", "/guide/domains"),
    page("Calendars", "/guide/calendars"),
    page("Contacts", "/guide/contacts"),
    page("Chat apps", "/guide/chat-apps"),
    page("Messages that never mix", "/guide/inbox-subjects"),
    page("Bank accounts", "/guide/bank"),
    page("Virtual cards", "/guide/virtual-cards"),
    page("Health data", "/guide/health-data"),
    page("GitHub", "/guide/github"),
    page("Connect an API", "/guide/apis"),
    page("Webhooks: a service calls Bragnan", "/guide/webhooks"),
    page("MCP servers", "/operations/mcp"),
  ]),
  section("Your devices", [
    page("Phone app", "/operations/mobile"),
    page("App for computers", "/guide/desktop"),
    page("Bragnan working on your computer", "/guide/computers"),
    page("Your assistant in your own browser", "/guide/browser"),
    page("Browser extension", "/operations/extension"),
    page("Terminal", "/guide/terminal"),
    page("Coding agents", "/guide/coding-agents"),
    page("Bragnan in other programs", "/operations/openai-address"),
  ]),
  section("Control and privacy", [
    page("The features you use", "/guide/choosing-features"),
    page("Autonomy", "/guide/autonomy"),
    page("Your own checks", "/guide/checks"),
    page("Ways out", "/guide/ways-out"),
    page("Your profile and your spaces", "/guide/profile-and-spaces"),
    page("Your backups", "/guide/backups"),
  ]),
  section("Teams", [
    page("Bragnan for a team", "/guide/team"),
    page("Roles", "/guide/roles"),
    page("Sign-in security", "/operations/sign-in-security"),
    page("Single sign-on", "/operations/single-sign-on"),
    page("Company directory", "/operations/company-directory"),
  ]),
  section("Running the server", [
    page("Settings", "/operations/settings"),
    page("Health center", "/operations/health"),
    page("Server activity", "/operations/server-activity"),
    page("Resource use", "/operations/resources"),
    page("Statistics and costs", "/operations/statistics"),
    page("Files and storage", "/operations/files"),
    page("Command line of the server", "/operations/cli"),
    page("Traces", "/operations/traces"),
    page("The count of installations", "/operations/install-count"),
  ]),
  section("Setting up services", [
    page("Code sandbox and browser", "/operations/sandbox"),
    page("The sandbox on other machines", "/operations/sandbox-machines"),
    page("Web search and papers", "/operations/web-search"),
    page("Voice", "/operations/voice"),
    page("Models on your server", "/operations/local-models"),
    page("Memory search by meaning", "/operations/local-embeddings"),
    page("Science kits", "/operations/kits"),
    page("Training services", "/operations/training"),
    page("Google and Microsoft sign-in (OAuth)", "/operations/oauth"),
    page("Calendars: server setup", "/operations/calendars"),
    page("Contacts: server setup", "/operations/contacts"),
    page("Chat apps: server setup", "/operations/chat-apps"),
    page("Addresses on your domain", "/operations/own-addresses"),
    page("Drives", "/operations/drives"),
    page("Notifications", "/operations/notifications"),
  ]),
  section("Developers", [
    section("Apps and skills", [
      page("Writing apps", "/apps/"),
      page("JavaScript apps", "/apps/javascript"),
      page("Python apps", "/apps/python"),
      page("Manifest", "/apps/manifest"),
      page("Interfaces", "/apps/interfaces"),
      page("ABI", "/apps/abi"),
      page("Registries", "/apps/registry"),
      page("Skills", "/apps/skills"),
    ]),
    section("API", [
      page("Overview, curl and SDK", "/reference/api"),
      page("Endpoints", "/reference/api-endpoints"),
      page("Protocols and versions", "/reference/protocols"),
    ]),
    section("Architecture", [
      page("Overview", "/architecture/overview"),
      page("Registry API", "/architecture/registry-api"),
      page("Requirements matrix", "/architecture/requirements-matrix"),
      page("Memory evaluation", "/operations/evaluation"),
      { text: "Decisions (ADRs)", link: "/architecture/adr/", collapsed: true, items: adrs },
    ]),
    page("Publishing the phone app", "/operations/mobile-publishing"),
    page("Contributing", "/contributing"),
  ]),
  section("Security and data", [
    page("Threat model", "/security/threat-model"),
    page("Watched actions", "/security/watched-actions"),
    page("Hiding personal data", "/security/personal-data"),
    page("Data retention", "/security/data-retention"),
    page("Reporting a vulnerability", "/security/policy"),
  ]),
];

/** Pages of the site that are in no menu: the home page, and the other language, which has its own. */
const ELSEWHERE = /^\/(index)?$|^\/fr\//;

export function allPages(docsDir: string, items: Item[]): void {
  const links = (from: Item[]): string[] =>
    from.flatMap((i) => [...(i.link ? [i.link] : []), ...links(i.items ?? [])]);
  const inMenu = links(items);
  const twice = inMenu.filter((l, at) => inMenu.indexOf(l) !== at);
  const pages = readdirSync(docsDir, { recursive: true, withFileTypes: true })
    .filter((f) => f.isFile() && f.name.endsWith(".md"))
    .map((f) => `/${relative(docsDir, join(f.parentPath, f.name)).replaceAll("\\", "/")}`)
    .filter((p) => !/^\/(assets|scripts|node_modules|\.vitepress)\//.test(p))
    .map((p) => p.replace(/(README|index)?\.md$/, ""))
    .filter((p) => !ELSEWHERE.test(p));
  const missing = pages.filter((p) => !inMenu.includes(p));
  const gone = inMenu.filter((l) => !pages.includes(l));
  const wrong = [
    ...missing.map((p) => `${p} is in no section`),
    ...twice.map((p) => `${p} is there twice`),
    ...gone.map((p) => `${p} is no page`),
  ];
  if (wrong.length > 0) throw new Error(`docs/.vitepress/menu.mts:\n${wrong.join("\n")}`);
}

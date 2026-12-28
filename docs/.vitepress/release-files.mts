// Release-aware Markdown: the documentation shows deployment files exactly as the latest release
// published them, and never asks readers to fill in the repository owner or the version.
//
// In a page, on a line of its own:
//   <!-- release-file deploy/platforms/coolify/bragnan.yaml [title] -->
//       a code block with the file as released (placeholders filled by scripts/fill-template.sh)
//   <!-- dokploy-import deploy/platforms/dokploy/bragnan -->
//       the base64 payload of Dokploy's Import (the templates catalogue's format:
//       base64 of JSON.stringify({ compose, config }, null, 2), app/src/components/TemplateDialog.tsx)
// Anywhere in a page:
//   <owner>, ghcr.io/OWNER/   the repository owner
//   <version>                 the latest released version
//   @RELEASE_DOWNLOAD@        <repository>/releases/download/v<version>
//   @RELEASE_SOURCE@          <repository>/blob/v<version> (blob/main before the first release)
//   @REPOSITORY@              <repository>
//   @INSTALL_URL@             the one-line installer's address: BRAGNAN_INSTALL_URL (e.g.
//                             https://get.bragnan.com), else the latest release's install.sh
//   @INSTALL_HOST@            its host name
//   @DOCS_URL@                this site: BRAGNAN_DOCS_URL, else the repository's GitHub Pages
// Lines of their own:
//   <!-- if-short-install --> … <!-- /if-short-install -->
//       kept only when BRAGNAN_INSTALL_URL gives a short address (the fallback to GitHub's)
//   <!-- tabs --> … <!-- /tabs -->
//       a list of links to pages beside this one, drawn as tabs; the one in bold is this page
//
// The latest release is the newest v* tag reachable from HEAD (CI checks out with tags). Without
// one, files come from the working tree, filled with the code's version, under a warning. Without
// a known repository (no DOCS_REPOSITORY_URL and no origin remote) nothing is replaced.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { MarkdownRenderer } from "vitepress";

export interface Release {
  repo?: string;
  owner?: string;
  version: string;
  tag?: string;
  /** The project's own addresses, when it has them (repository variables in CI). */
  installUrl?: string;
  docsUrl?: string;
}

function git(root: string, args: string[]): string | undefined {
  try {
    return execFileSync("git", args, { cwd: root, encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  } catch {
    return undefined;
  }
}

/** `git@github.com:o/n.git` or `https://github.com/o/n.git` → `https://github.com/o/n`. */
export function httpsRemote(url: string): string | undefined {
  const m = url
    .trim()
    .match(/^(?:git@([^:]+):|https?:\/\/(?:[^@/]+@)?([^/]+)\/)([^/]+\/[^/]+?)(?:\.git)?\/?$/);
  return m ? `https://${m[1] ?? m[2]}/${m[3]}` : undefined;
}

export function findRelease(root: string, repoFromEnv?: string): Release {
  const remote = git(root, ["remote", "get-url", "origin"]);
  const repo = repoFromEnv?.replace(/\/$/, "") || (remote ? httpsRemote(remote) : undefined);
  const owner = repo?.split("/").at(-2)?.toLowerCase();
  const tag =
    git(root, ["describe", "--tags", "--abbrev=0", "--match", "v[0-9]*", "HEAD"])?.trim() || undefined;
  const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
  const codeVersion = cargo.match(/\[workspace\.package\][^[]*?\nversion = "([^"]+)"/)?.[1] ?? "0.0.0";
  const installUrl = process.env.BRAGNAN_INSTALL_URL?.trim() || undefined;
  const docsUrl = process.env.BRAGNAN_DOCS_URL?.trim().replace(/\/$/, "") || undefined;
  return { repo, owner, tag, version: tag ? tag.slice(1) : codeVersion, installUrl, docsUrl };
}

interface Shown {
  text: string;
  /** false when the file is not (or not like this) in a release yet. */
  released: boolean;
}

/** The file as the latest release has it, filled in like the release files. */
export function releasedFile(root: string, rel: Release, path: string): Shown {
  let raw = rel.tag ? git(root, ["show", `${rel.tag}:${path}`]) : undefined;
  const released = raw !== undefined;
  if (raw === undefined) {
    const file = join(root, path);
    if (!existsSync(file)) throw new Error(`release-file: no ${path}`);
    raw = readFileSync(file, "utf8");
  }
  if (!rel.repo) return { text: raw, released: false };
  const text = execFileSync(
    "bash",
    [join(root, "scripts/fill-template.sh"), "--version", rel.version, "--repository-url", rel.repo, "-"],
    { input: raw, encoding: "utf8" },
  );
  return { text, released };
}

function language(path: string): string {
  const ext = path.split(".").at(-1)!;
  return { yml: "yaml", yaml: "yaml", toml: "toml", json: "json", sh: "sh" }[ext] ?? "text";
}

function fence(lang: string, title: string, body: string): string {
  // A fence longer than any backtick run in the file.
  const ticks = "`".repeat(Math.max(3, ...[...body.matchAll(/`+/g)].map((m) => m[0].length + 1)));
  return `${ticks}${lang} [${title}]\n${body.replace(/\n$/, "")}\n${ticks}`;
}

function unreleasedNote(rel: Release): string {
  return rel.tag
    ? `::: warning Not released yet\nThis file changed after ${rel.tag}; the next release will carry this version.\n:::`
    : `::: warning Not released yet\nNo release has been published from this repository yet.\n:::`;
}

export function expand(root: string, rel: Release, src: string): string {
  let out = src.replace(
    /^<!--\s*release-file\s+(\S+)(?:\s+(.+?))?\s*-->$/gm,
    (_, path: string, title?: string) => {
      const shown = releasedFile(root, rel, path);
      const block = fence(language(path), title ?? path.split("/").at(-1)!, shown.text);
      return shown.released ? block : `${block}\n\n${unreleasedNote(rel)}`;
    },
  );
  out = out.replace(/^<!--\s*dokploy-import\s+(\S+)\s*-->$/gm, (_, dir: string) => {
    const compose = releasedFile(root, rel, `${dir}/docker-compose.yml`);
    const config = releasedFile(root, rel, `${dir}/template.toml`);
    const payload = Buffer.from(
      JSON.stringify({ compose: compose.text, config: config.text }, null, 2),
      "utf8",
    ).toString("base64");
    const block = fence("text", "Base64 for Dokploy's Import", payload);
    return compose.released && config.released ? block : `${block}\n\n${unreleasedNote(rel)}`;
  });
  out = out.replace(
    /^<!--\s*if-short-install\s*-->\n([\s\S]*?)^<!--\s*\/if-short-install\s*-->$/gm,
    (_, body: string) => (rel.installUrl ? body : ""),
  );
  out = out
    .replace(/^<!--\s*tabs\s*-->$/gm, '<nav class="br-tabs">')
    .replace(/^<!--\s*\/tabs\s*-->$/gm, "</nav>");
  if (!rel.repo || !rel.owner) return out;
  const source = rel.tag ? `${rel.repo}/blob/${rel.tag}` : `${rel.repo}/blob/main`;
  const installUrl = rel.installUrl ?? `${rel.repo}/releases/latest/download/install.sh`;
  const name = rel.repo.split("/").at(-1)!;
  return out
    .replaceAll("@INSTALL_URL@", installUrl)
    .replaceAll("@INSTALL_HOST@", new URL(installUrl).host)
    .replaceAll("@DOCS_URL@", rel.docsUrl ?? `https://${rel.owner}.github.io/${name}`)
    .replaceAll("@RELEASE_DOWNLOAD@", `${rel.repo}/releases/download/v${rel.version}`)
    .replaceAll("@RELEASE_SOURCE@", source)
    .replaceAll("@REPOSITORY@", rel.repo)
    .replaceAll("ghcr.io/OWNER/", `ghcr.io/${rel.owner}/`)
    .replaceAll("<owner>", rel.owner)
    .replaceAll("<version>", rel.version);
}

/** Expands the page before Markdown parses it, so code blocks get the theme's highlighting,
 * copy button and code groups. */
export function releaseFiles(md: MarkdownRenderer, root: string, rel: Release): void {
  md.core.ruler.before("normalize", "release-files", (state) => {
    state.src = expand(root, rel, state.src);
  });
}

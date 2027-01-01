/**
 * The videos and sounds of other platforms that play where the answer is read (ADR-0180). Which platforms, and
 * which address of theirs, is in `contracts/media-players.json`: nothing else is ever put in a frame. Without
 * a player, a link stays a link.
 */
import contract from "../../../contracts/media-players.json";
import { wordsOf } from "./links";
import type { Block } from "./markdown";

interface Rule {
  link: string;
  frame: string;
  height?: number;
}
interface Platform {
  id: string;
  name: string;
  kind: "video" | "sound";
  origin: string;
  app_origin?: string;
  start?: string;
  sites?: boolean;
  rules: Rule[];
}
const platforms = (contract.players as Platform[]).map((p) => ({
  ...p,
  rules: p.rules.map((r) => ({ ...r, link: new RegExp(r.link) })),
}));

const plays = new RegExp(contract.plays);

/** The address of a player that is shown before anybody presses: it waits, and plays once they do (ADR-0295). */
export const waiting = (player: Player): Player => ({ ...player, frame: player.frame.replace(plays, "") });

/** The names of the sites that play here, for people. */
export const PLAYERS: readonly string[] = platforms.map((p) => p.name);

export interface Player {
  platform: string;
  /** As people call it: YouTube. */
  name: string;
  kind: "video" | "sound";
  /** What the frame shows once the person asked for it. */
  frame: string;
  origin: string;
  /** In pixels; without it, 16:9. */
  height?: number;
}

/** `90`, `90s`, `1h2m3s` of a link, in seconds. */
function moment(url: string): number {
  const said = /[?&#](?:t|start)=(?:(\d{1,2})h)?(?:(\d{1,3})m)?(?:(\d{1,6})s?)?(?=$|[&#])/.exec(url);
  if (!said) return 0;
  const [h, m, s] = said.slice(1).map((n) => Number(n ?? 0));
  return h! * 3600 + m! * 60 + s!;
}

/** The player of a link, when its platform has one here. `sites`: the PeerTube servers the instance trusts. */
export function playerOf(
  url: string,
  { sites = [], app = false }: { sites?: readonly string[]; app?: boolean } = {},
): Player | null {
  // `https://name@elsewhere` and what is written to look like another address.
  if (url.length > 2000 || /[\s\\@]/.test(url)) return null;
  const [, server, rest] = /^https?:\/\/([^/?#:]+)(\/.*)?$/i.exec(url) ?? [];
  if (!server) return null;
  const site = server.toLowerCase();
  for (const { rules, ...p } of platforms) {
    if (p.sites && !sites.includes(site)) continue;
    for (const { link, frame, height } of rules) {
      const found = link.exec(p.sites ? (rest ?? "") : url.replace(server, site));
      if (!found) continue;
      const origin = ((app && p.app_origin) || p.origin).replace("{site}", site);
      const path = frame.replace(/\{(\d)\}/g, (_, n: string) => encodeURIComponent(found[Number(n)] ?? ""));
      const from = p.start ? moment(url) : 0;
      return {
        platform: p.id,
        name: p.name,
        kind: p.kind,
        frame: `${origin}${path}${from > 0 ? `&${p.start}=${from}` : ""}`,
        origin,
        ...(height !== undefined && { height }),
      };
    }
  }
  return null;
}

/** Whether a link could have a player, whatever the servers this instance named: what is worth asking further. */
export function mayPlay(url: string): boolean {
  const [, server] = /^https?:\/\/([^/?#:]+)/i.exec(url) ?? [];
  return server !== undefined && playerOf(url, { sites: [server.toLowerCase()] }) !== null;
}

/** A link alone in its paragraph, with its words when they are more than its address. */
export function linkAlone(block: Block): { url: string; title?: string } | null {
  if (block.kind !== "paragraph") return null;
  const said = block.content.filter((c) => !(c.kind === "text" && !c.text.trim()));
  const [only] = said;
  if (said.length !== 1 || only?.kind !== "link") return null;
  const title = wordsOf(only.content).trim();
  const bare = (text: string) => text.replace(/^https?:\/\//, "").replace(/\/$/, "");
  return { url: only.href, ...(title && bare(title) !== bare(only.href) && { title }) };
}

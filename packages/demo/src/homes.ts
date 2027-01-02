// The fictional homes of the demo (ADR-0309): the visitor's, which gathers two systems and is open to the people they live
// with, and the one that somebody opened to them.

import type { ConnectedHome, HomeAction, HomeDevice, HomeRole, HomeShares } from "@bragnan/client/home";
import type { Item } from "./contract";
import { CABIN, DemoHome, HOUSE_DEVICES, SHED } from "./home";
import { ELIAS, FACES, HOUSE, NORA, OUR_HOME, Refused } from "./pages";
import type { State } from "./state";

const PATH = /^\/api\/v1\/homes(?:\/([^/]+)(?:\/(hubs|mine|shares|devices|command))?(?:\/([^/]+))?)?$/;

const CABIN_OF_NORA = "018f0000-0000-7000-8000-00000000b002";
const OF_ELIAS = "018f0000-0000-7000-8000-00000000b003";
const OF_NORA = "018f0000-0000-7000-8000-00000000b004";

type Who = Pick<HomeShares["candidates"][number], "user_id" | "workspace_id" | "name">;
interface Arranged {
  name: string | null;
  room: string | null;
  hidden: boolean;
}
interface Kept extends ConnectedHome {
  shares: HomeShares["shares"];
  arranged: Map<string, Arranged>;
}

const text = (v: unknown): string => (typeof v === "string" ? v.trim() : "");
const faced = <W extends Who>(who: W) => ({
  ...who,
  avatar: who.user_id ? { drawn: FACES[who.user_id] ?? null, picture_url: null } : null,
});
const hub = (number: number, connection_id: string, name: string, connected_by: string, mine = false) => ({
  number,
  connection_id,
  name,
  service: "homeassistant",
  commands: true,
  connected_by,
  mine,
});

export class DemoHomes {
  private homes: Kept[] = [];
  /** The devices of each system, by the connection to it. */
  private readonly systems = new Map<string, DemoHome>();

  constructor(
    private readonly state: State,
    private readonly now: () => number,
  ) {}

  /** `mine`: the visitor's connection to their Home Assistant. */
  fill(mine: string, me: string) {
    this.systems.set(mine, new DemoHome(this.now, HOUSE_DEVICES));
    this.systems.set(OF_ELIAS, new DemoHome(this.now, SHED));
    this.systems.set(OF_NORA, new DemoHome(this.now, CABIN));
    const created_at = this.state.now();
    const share = (who: Who, role: HomeRole) => ({ ...faced(who), id: this.state.uuid(), role });
    this.homes = [
      {
        id: OUR_HOME,
        name: "Our house",
        role: "own",
        owner: null,
        shared: true,
        hubs: [hub(1, mine, "Home Assistant", me, true), hub(2, OF_ELIAS, "Garden shed", ELIAS.name)],
        shares: [share(ELIAS, "manage"), share(NORA, "command")],
        arranged: new Map(),
        created_at,
      },
      {
        id: CABIN_OF_NORA,
        name: "Nora’s cabin",
        role: "command",
        owner: NORA.name,
        shared: true,
        hubs: [hub(1, OF_NORA, "Home Assistant", NORA.name)],
        shares: [],
        arranged: new Map(),
        created_at,
      },
    ];
  }

  private shown({ shares, arranged: _, ...home }: Kept): ConnectedHome {
    return { ...home, shared: home.owner !== null || shares.length > 0 };
  }

  private sharesOf({ shares }: Kept): HomeShares {
    const there = (one: Who) =>
      shares.some((s) => s.user_id === one.user_id && s.workspace_id === one.workspace_id);
    return { shares, candidates: [HOUSE, ELIAS, NORA].filter((one) => !there(one)).map(faced) };
  }

  /** Answers a request about them: `undefined` for one that does not exist, `null` when there is nothing to say. */
  answer(method: string, url: URL, input: Item): unknown {
    const [there, id, part, last] = PATH.exec(url.pathname) ?? [];
    if (!there) return undefined;
    if (!id) {
      if (method === "GET") return this.homes.map((h) => this.shown(h));
      const home: Kept = {
        id: this.state.uuid(),
        name: text(input.name),
        role: "own",
        owner: null,
        shared: false,
        hubs: [],
        shares: [],
        arranged: new Map(),
        created_at: this.state.now(),
      };
      this.homes.push(home);
      return this.shown(home);
    }
    const home = this.homes.find((h) => h.id === id);
    if (!home) return undefined;
    switch (part) {
      case undefined:
        if (method === "PATCH") home.name = text(input.name);
        else if (method === "DELETE") this.homes = this.homes.filter((h) => h !== home);
        return method === "DELETE" ? null : this.shown(home);
      case "mine":
        this.homes = this.homes.filter((h) => h !== home);
        return null;
      case "hubs":
        return this.system(method, home, last, input);
      case "shares":
        return this.share(method, home, last, input);
      case "devices":
        return method === "PUT" ? this.arrange(home, input) : this.devices(home, url.searchParams);
      default:
        return this.command(home, input);
    }
  }

  private system(method: string, home: Kept, number: string | undefined, input: Item): unknown {
    if (method === "DELETE") {
      home.hubs = home.hubs.filter((h) => String(h.number) !== number);
      return null;
    }
    const connection = text(input.connection_id);
    if (home.hubs.some((h) => h.connection_id === connection)) return new Refused("connection_id", "taken");
    if (!this.systems.has(connection)) this.systems.set(connection, new DemoHome(this.now, SHED));
    const next = Math.max(0, ...home.hubs.map((h) => h.number)) + 1;
    home.hubs = [...home.hubs, hub(next, connection, "Home Assistant", "", true)];
    return this.shown(home);
  }

  private share(method: string, home: Kept, id: string | undefined, input: Item): unknown {
    if (method === "DELETE") {
      home.shares = home.shares.filter((s) => s.id !== id);
      return null;
    }
    if (method === "PUT") {
      const is = (one: Who) =>
        one.user_id === (input.user_id ?? null) && one.workspace_id === (input.workspace_id ?? null);
      const role = input.role as HomeRole;
      const other = [HOUSE, ELIAS, NORA].find(is);
      if (home.shares.some(is)) home.shares = home.shares.map((s) => (is(s) ? { ...s, role } : s));
      else if (other) home.shares = [...home.shares, { ...faced(other), id: this.state.uuid(), role }];
      else return new Refused("with", "invalid");
    }
    return this.sharesOf(home);
  }

  private arrange(home: Kept, input: Item): null {
    home.arranged.set(text(input.device), {
      name: text(input.name) || null,
      room: text(input.room) || null,
      hidden: input.hidden === true,
    });
    return null;
  }

  private devices(home: Kept, asked: URLSearchParams) {
    const ids = asked.get("devices")?.split(",");
    const all = home.hubs.flatMap((h) =>
      (this.systems.get(h.connection_id)?.read() ?? []).map((d): HomeDevice => {
        const id = `${h.number}/${d.id}`;
        const said = home.arranged.get(id);
        return {
          ...d,
          id,
          name: said?.name ?? d.name,
          own_name: said?.name ? d.name : null,
          room: said?.room ?? d.room,
          own_room: said?.room ? (d.room ?? "") : null,
          hidden: said?.hidden ?? false,
        };
      }),
    );
    return {
      devices: ids
        ? ids.flatMap((id) => all.find((d) => d.id === id) ?? [])
        : all.filter((d) => !d.hidden || asked.get("all") === "true"),
      hubs: home.hubs.map(({ number, name }) => ({ number, name, problem: null })),
    };
  }

  private command(home: Kept, input: Item): unknown {
    const [number, device = ""] = text(input.device).split("/");
    const system = home.hubs.find((h) => String(h.number) === number);
    const value = typeof input.value === "number" ? input.value : undefined;
    this.systems.get(system?.connection_id ?? "")?.press(device, input.action as HomeAction, value);
    return { problem: null, said: null };
  }
}

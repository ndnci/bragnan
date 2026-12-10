/**
 * The app's connection state: paired instances, the one in use, its session and API client, and
 * what the person must know about it (signed out, a new address offered, an untrusted server).
 */
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useQueryClient } from "@tanstack/react-query";
import { createBragnanClient, type BragnanClient } from "@bragnan/sdk";
import { Instances, type Instance } from "./lib/instances";
import { checkAddress, type Paired } from "./lib/pairing";
import { secureStore } from "./lib/secure";
import { Session } from "./lib/session";

/** Development builds also talk to plain-HTTP test instances. */
export const allowHttp = __DEV__;

export type Notice =
  | { kind: "signedOut"; host: string }
  | { kind: "moved"; host: string; url: string }
  | { kind: "untrusted"; host: string };

interface AppState {
  ready: boolean;
  instances: Instance[];
  instance?: Instance;
  session?: Session;
  api?: BragnanClient;
  notice: Notice | null;
  paired(p: Paired): Promise<void>;
  use(id: string): Promise<void>;
  forget(id: string): Promise<void>;
  acceptMove(): Promise<void>;
  /** Remembers whether this phone gets notifications from the instance in use. */
  setPush(on: boolean): Promise<void>;
  dismiss(): void;
}

const Ctx = createContext<AppState | null>(null);
const store = new Instances(secureStore);

export function AppProvider({ children }: { children: ReactNode }) {
  const qc = useQueryClient();
  const [ready, setReady] = useState(false);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [instance, setInstance] = useState<Instance>();
  const [notice, setNotice] = useState<Notice | null>(null);
  const checked = useRef(new Set<string>());

  const reload = useCallback(async () => {
    setInstances(await store.list());
    setInstance(await store.active());
  }, []);

  useEffect(() => {
    void reload().finally(() => setReady(true));
  }, [reload]);

  const session = useMemo(
    () =>
      instance &&
      new Session(instance, store, fetch, () =>
        setNotice({ kind: "signedOut", host: new URL(instance.url).host }),
      ),
    [instance],
  );
  const api = useMemo(
    () =>
      session ? createBragnanClient({ baseUrl: session.instance.url, fetch: session.fetch }) : undefined,
    [session],
  );

  // Once per instance and launch: does it still answer with its key, and at which address?
  useEffect(() => {
    if (!instance || checked.current.has(instance.id)) return;
    checked.current.add(instance.id);
    const host = new URL(instance.url).host;
    void checkAddress(instance, fetch, allowHttp).then((r) => {
      if (r.kind === "moved") setNotice({ kind: "moved", host, url: r.url });
      if (r.kind === "untrusted") setNotice({ kind: "untrusted", host });
    });
  }, [instance]);

  const value: AppState = {
    ready,
    instances,
    instance,
    session,
    api,
    notice,
    async paired(p) {
      await store.add(p.instance, p.tokens);
      checked.current.add(p.instance.id);
      qc.clear();
      setNotice(null);
      await reload();
    },
    async use(id) {
      await store.setActive(id);
      qc.clear();
      setNotice(null);
      await reload();
    },
    async forget(id) {
      const target = instances.find((i) => i.id === id);
      if (target) {
        // Ends this phone's session on the instance, then forgets it here whatever the answer.
        const s = new Session(target, store, fetch, () => undefined);
        await s
          .fetch(`${target.url}/api/v1/notifications/phone`, { method: "DELETE" })
          .catch(() => undefined);
        await s.fetch(`${target.url}/api/v1/auth/logout`, { method: "POST" }).catch(() => undefined);
      }
      await store.remove(id);
      qc.clear();
      setNotice(null);
      await reload();
    },
    async acceptMove() {
      if (notice?.kind !== "moved" || !instance) return;
      await store.update(instance.id, { url: notice.url, name: new URL(notice.url).host });
      setNotice(null);
      await reload();
    },
    async setPush(on) {
      if (!instance) return;
      await store.update(instance.id, { push: on });
      await reload();
    },
    dismiss() {
      setNotice(null);
    },
  };
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useApp(): AppState {
  const v = useContext(Ctx);
  if (!v) throw new Error("useApp outside AppProvider");
  return v;
}

/** The API client of the instance in use (screens behind the pairing gate only). */
export function useApi(): BragnanClient {
  const { api } = useApp();
  if (!api) throw new Error("no paired instance");
  return api;
}

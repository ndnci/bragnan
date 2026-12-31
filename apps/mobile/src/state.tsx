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
import {
  checkAddress,
  Instances,
  Session,
  type Instance,
  type Paired,
  type StreamingFetch,
} from "@bragnan/client";
import { fetch as streamingFetch } from "expo/fetch";
import { forgetVoices } from "./keptVoice";
import { openDemo, type Demo } from "./demo";
import { forgetGlance } from "./glance";
import { deviceLocale } from "./i18n";
import { forgetPictures } from "./native";
import { keepFirstPage, stopHealth, stopWaking } from "./phone";
import { secureStore } from "./secure";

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
  /** A `fetch` whose answer is read as it arrives, for the streams of the instance in use. */
  streaming: StreamingFetch;
  /** The demo, while it is open: it is then the instance in use (ADR-0129). */
  demo?: Demo;
  notice: Notice | null;
  paired(p: Paired): Promise<void>;
  use(id: string): Promise<void>;
  forget(id: string): Promise<void>;
  acceptMove(): Promise<void>;
  /** Remembers whether this phone gets notifications from the instance in use. */
  setPush(on: boolean): Promise<void>;
  dismiss(): void;
  tryDemo(): Promise<void>;
  /** Goes back to the person's own instance, if this phone has one. */
  leaveDemo(): void;
}

const Ctx = createContext<AppState | null>(null);
const store = new Instances(secureStore);

export function AppProvider({ children }: { children: ReactNode }) {
  const qc = useQueryClient();
  const [ready, setReady] = useState(false);
  const [instances, setInstances] = useState<Instance[]>([]);
  const [own, setInstance] = useState<Instance>();
  const [demo, setDemo] = useState<Demo>();
  const [notice, setNotice] = useState<Notice | null>(null);
  const checked = useRef(new Set<string>());

  const reload = useCallback(async () => {
    setInstances(await store.list());
    setInstance(await store.active());
  }, []);

  useEffect(() => {
    void reload().finally(() => setReady(true));
  }, [reload]);

  const paired = useMemo(
    () =>
      own &&
      new Session(own, store, fetch, () => setNotice({ kind: "signedOut", host: new URL(own.url).host })),
    [own],
  );
  const session = demo?.session ?? paired;
  const instance = session?.instance;
  const api = useMemo(
    () =>
      session ? createBragnanClient({ baseUrl: session.instance.url, fetch: session.fetch }) : undefined,
    [session],
  );

  // Once per instance and launch: does it still answer with its key, and at which address?
  useEffect(() => {
    if (!own || checked.current.has(own.id)) return;
    checked.current.add(own.id);
    const host = new URL(own.url).host;
    void checkAddress(own, fetch, allowHttp).then((r) => {
      if (r.kind === "moved") setNotice({ kind: "moved", host, url: r.url });
      if (r.kind === "untrusted") setNotice({ kind: "untrusted", host });
    });
  }, [own]);

  const value: AppState = {
    ready,
    instances,
    instance,
    session,
    api,
    streaming: demo?.streaming ?? (streamingFetch as unknown as StreamingFetch),
    demo,
    notice: demo ? null : notice,
    async paired(p) {
      await store.add(p.instance, p.tokens);
      checked.current.add(p.instance.id);
      setDemo(undefined);
      qc.clear();
      setNotice(null);
      await reload();
    },
    async use(id) {
      await store.setActive(id);
      setDemo(undefined);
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
      await stopWaking(id);
      await keepFirstPage(id, false);
      await stopHealth(id);
      await forgetGlance(id);
      forgetPictures();
      forgetVoices();
      qc.clear();
      setNotice(null);
      await reload();
    },
    async acceptMove() {
      if (notice?.kind !== "moved" || !own) return;
      await store.update(own.id, { url: notice.url, name: new URL(notice.url).host });
      setNotice(null);
      await reload();
    },
    async setPush(on) {
      if (!own || demo) return;
      await store.update(own.id, { push: on });
      await reload();
    },
    dismiss() {
      setNotice(null);
    },
    async tryDemo() {
      const opened = await openDemo(deviceLocale());
      qc.clear();
      setDemo(opened);
    },
    leaveDemo() {
      setDemo(undefined);
      qc.clear();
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

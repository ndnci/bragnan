/**
 * The demo (ADR-0129): the app as it is with an instance, answered on this phone from a recording of a
 * fictional one, the same as the web's (packages/demo). It is kept in memory alone: leaving it, or
 * closing the app, forgets everything that was changed.
 */
import Constants from "expo-constants";
import { Instances, memoryStore, Session, type Instance, type StreamingFetch } from "@bragnan/client";
import {
  DemoApi,
  demoFetch,
  demoStreaming,
  inLanguage,
  isDemoData,
  translator,
  type ApiDocument,
} from "@bragnan/demo/engine";
import type { Locale } from "@bragnan/i18n";

/** Whether this build has the recording (app.config.ts). */
export const hasDemo = (Constants.expoConfig?.extra as { demo?: boolean } | undefined)?.demo === true;

/** The identifier of its instance, on this phone alone. */
const ID = "demo";
/** Whether what is asked is answered here: nothing can be sent another way, or opened on its site. */
export const isDemo = (session: Session | undefined) => session?.instance.id === ID;

/** What is asked at first: the answers that show the most. */
const SHOWN_FIRST = ["budget", "orbits", "trip"];

export interface Demo {
  session: Session;
  streaming: StreamingFetch;
  /** Requests it can answer, in the person's language. */
  requests: string[];
}

/** Nobody's identifier: it only has to differ from the others of the demo. */
const uuid = () =>
  "xxxxxxxx-xxxx-4xxx-8xxx-xxxxxxxxxxxx".replace(/x/g, () => Math.floor(Math.random() * 16).toString(16));

export async function openDemo(locale: Locale): Promise<Demo> {
  const { contract, recording, spoken, starts } = await import("./data");
  if (!isDemoData(recording)) throw new Error("no recording");
  const [recorded, said] = [spoken("en"), spoken(locale)];
  const api = new DemoApi(recording.accounts.lived, recording.runs, recording.recordedAt, {
    contract: contract as ApiDocument,
    unknownReply: () => said.demo.unknownReply,
    recordedRequest: (text) => inLanguage(text, said.demo, recorded.demo),
    shown: translator(recorded, said),
    starts: () => starts[locale],
    cards: true,
    emptyLists: true,
    uuid,
  });
  const instance: Instance = {
    id: ID,
    // A name that never exists on any network: what would not come through here goes nowhere.
    url: "https://demo.invalid",
    fingerprint: "",
    name: "Bragnan",
    pairedAt: new Date().toISOString(),
  };
  const store = new Instances(memoryStore());
  await store.add(instance, { token: "demo", refreshToken: "demo", expiresAt: "9999-12-31T00:00:00Z" });
  const session = new Session(instance, store, demoFetch(api), () => undefined);
  api.handle("PATCH", new URL("/api/v1/me", instance.url), JSON.stringify({ locale }));
  return {
    session,
    streaming: demoStreaming(api),
    requests: SHOWN_FIRST.flatMap((name) => said.demo.requests[name] ?? []),
  };
}

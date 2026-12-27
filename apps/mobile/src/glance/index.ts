/** The widgets of this phone and its watch, through the app's own module (modules/glance). Expo Go does not have it. */
import { requireOptionalNativeModule } from "expo";
import type { Look } from "./look";

/** `none`: no watch is paired with this phone; `no_app`: Bragnan is not on it. */
export type WatchState = "none" | "no_app" | "ready";

interface Native {
  show(look: string | null): Promise<void>;
  key(): string;
  /** On an iPhone only. */
  watch?(): Promise<WatchState>;
  tellWatch?(said: Record<string, string>): Promise<void>;
}

export const glance = requireOptionalNativeModule<Native>("BragnanGlance");

/** Null: they show nothing until the app gives them something again. */
export const show = async (look: Look | null) => glance?.show(look && JSON.stringify(look));

/** Each thing said to the watch is told from the one before, which it may hear again. */
const mark = () => `${Date.now()}`;

/** Gives the watch what it connects with: a code that works once, for a session of its own. */
export async function connectWatch(with_: {
  url: string;
  code: string;
  fingerprint: string;
  instance: string;
}) {
  await glance?.tellWatch?.({ ...with_, mark: mark() });
}

/** The instance is forgotten on this phone: nothing of it stays on the widgets nor on the watch. */
export async function forgetGlance(instance: string): Promise<void> {
  // A watch that does not hear it is still in the list of devices.
  await Promise.all([show(null), glance?.tellWatch?.({ forget: instance, mark: mark() })]).catch(
    () => undefined,
  );
}

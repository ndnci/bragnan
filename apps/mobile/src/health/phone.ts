/**
 * The health app of this phone (ADR-0217): Health on an iPhone (`phone.ios.ts`), Health Connect on Android (`phone.android.ts`).
 * Both are in the apps that are built, not in Expo Go.
 */
import type { PhoneDay } from "@bragnan/client/health";

/** `update`: the phone's health app is missing or too old, and can be installed. */
export type HealthState = "ready" | "update" | "missing";

export interface PhoneHealth {
  source: "apple" | "android";
  state(): Promise<HealthState>;
  /** Asks the person what may be read. An iPhone never says what they answered: there, true only means that they were asked. */
  ask(): Promise<boolean>;
  /** Whether it may be read without asking anything. */
  asked(): Promise<boolean>;
  /** The days from the first of these moments to the second. */
  read(from: Date, to: Date): Promise<PhoneDay[]>;
  /** Opens the place where the person changes what Bragnan may read. */
  settings(): void;
}

export const phoneHealth: PhoneHealth | null = null;

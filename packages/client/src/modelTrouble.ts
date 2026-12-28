/**
 * Why a model could not do what was asked, for people (ADR-0145): a sentence of the app for each kind of
 * failure, with the words of the provider kept apart for whoever wants them.
 */
import type { NextModel } from "./modelChoice";

/** The codes of `ErrorKind` in `crates/providers`, without their `provider_`; each has its sentence. */
export const MODEL_FAILURES = [
  "auth_failed",
  "rate_limited",
  "quota_exceeded",
  "bad_request",
  "model_not_found",
  "unavailable",
  "network_error",
  "destination_blocked",
  "protocol_error",
  "capability_unsupported",
  "model_without_tools",
  "model_without_pictures",
  "way_out",
] as const;
/** A model that wrote nothing at all, even asked again: Bragnan's own word, no provider said anything. */
const NOTHING_SAID = "empty_response";
export type ModelFailure = (typeof MODEL_FAILURES)[number] | typeof NOTHING_SAID;

/** What a model failed at, or null for anything else that went wrong. */
export function modelFailure(code: string | null | undefined): ModelFailure | null {
  if (code === NOTHING_SAID) return NOTHING_SAID;
  return MODEL_FAILURES.find((f) => code === `provider_${f}`) ?? null;
}

/** The pictures of a request that its model could not read: it answered without them. */
export interface PicturesUnseen {
  model: string;
  provider: string;
  /** The model reads no picture; else its provider refused these ones. */
  blind: boolean;
  /** The words of the provider, when it refused them. */
  error: string | null;
  /** Models of the person that read pictures, the nearest first. */
  offers: NextModel[];
}

/** What `pictures.unseen` says. */
export function picturesUnseen(p: Record<string, unknown>): PicturesUnseen {
  const str = (v: unknown) => (typeof v === "string" ? v : "");
  const offers = Array.isArray(p.offers) ? (p.offers as Record<string, unknown>[]) : [];
  return {
    model: str(p.model),
    provider: str(p.provider),
    blind: p.blind === true,
    error: str(p.error) || null,
    offers: offers
      .map((o) => ({
        provider_id: str(o.provider_id),
        provider_label: str(o.provider_label),
        model: str(o.model),
      }))
      .filter((o) => o.provider_id && o.model),
  };
}

/** Whether the provider said something of its own about this failure, worth reading as it came. */
export function providerSaid(failure: ModelFailure | null): boolean {
  return failure !== null && failure !== NOTHING_SAID;
}

/** A model as people call it: `deepseek/deepseek-v4.1-flash` is said without its maker, which it says itself. */
export function shortModel(model: string): string {
  return model.slice(model.lastIndexOf("/") + 1) || model;
}

/** The words of a provider as they came, with the JSON they often end with laid out on several lines. */
export function originalError(message: string): string {
  const at = message.indexOf("{");
  if (at < 0) return message;
  try {
    const laidOut = JSON.stringify(JSON.parse(message.slice(at)), null, 2);
    return [message.slice(0, at).trim(), laidOut].filter(Boolean).join("\n");
  } catch {
    return message; // Cut, or not JSON.
  }
}

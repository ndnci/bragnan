import {
  IconMicrophone2,
  IconMovie,
  IconMusic,
  IconPhoto,
  IconVolume,
  type TablerIcon,
} from "@tabler/icons-react";

/** What models create (ADR-0086); `settings.profiles.uses` names and explains each. */
export const MODEL_USES = ["image", "video", "music", "sound", "speech"] as const;
export type ModelUse = (typeof MODEL_USES)[number];

export const USE_ICONS: Record<ModelUse, TablerIcon> = {
  image: IconPhoto,
  video: IconMovie,
  music: IconMusic,
  sound: IconVolume,
  speech: IconMicrophone2,
};

export const modelUse = (name: string | null | undefined): ModelUse | undefined =>
  MODEL_USES.find((u) => u === name);

type Listed = {
  models?: readonly { id: string; uses?: readonly string[] }[] | null;
  default_model?: string | null;
};
type Entry = { capabilities: { chat: boolean } & Partial<Record<ModelUse, boolean>> } | undefined;

/** Whether a provider answers messages; some services only create images, videos or sounds. */
export const thinks = (entry: Entry) => entry?.capabilities.chat !== false;

/** Whether Bragnan can ask this provider to create it. */
export const creates = (entry: Entry, use: ModelUse) => !!entry?.capabilities[use];

/** The models of a provider that answer (`chat`) or that create something, as it listed them. */
export function modelsFor(provider: Listed | undefined, use: ModelUse | "chat"): string[] {
  const listed = (provider?.models ?? []).filter((m) => !m.uses?.length || m.uses.includes(use));
  // The default model answers: it stays in the list even when the provider no longer names it.
  const kept = use === "chat" && provider?.default_model ? [provider.default_model] : [];
  return [...new Set([...listed.map((m) => m.id), ...kept])];
}

import { IconBolt, IconCoins, IconLock, IconScale, type TablerIcon } from "@tabler/icons-react";

/** How the agent balances cost, speed and quality (`settings.profiles` names and explains each). */
export const PROFILES = ["economical", "balanced", "performance", "local_private"] as const;
export type Profile = (typeof PROFILES)[number];

export const PROFILE_ICONS: Record<Profile, TablerIcon> = {
  economical: IconCoins,
  balanced: IconScale,
  performance: IconBolt,
  local_private: IconLock,
};

/** A profile the server names, or the one used when nothing is chosen. */
export const profileOf = (name: string | null | undefined): Profile =>
  PROFILES.find((p) => p === name) ?? "balanced";

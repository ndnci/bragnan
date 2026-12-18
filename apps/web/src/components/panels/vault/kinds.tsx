import {
  IconCreditCard,
  IconKey,
  IconLogin2,
  IconNote,
  IconPlugConnected,
  IconShieldLock,
  type Icon,
} from "@tabler/icons-react";
import type { VaultKind } from "@/lib/api";

export const vaultKinds: VaultKind[] = ["login", "api_key", "note", "totp", "card"];

const icons: Record<string, Icon> = {
  login: IconLogin2,
  api_key: IconKey,
  note: IconNote,
  totp: IconShieldLock,
  card: IconCreditCard,
};

/** The icon of a kind; secrets managed by connections share one icon. */
export function KindIcon({ kind, size = 16 }: { kind: string; size?: number }) {
  const Glyph = icons[kind] ?? IconPlugConnected;
  return <Glyph size={size} stroke={1.6} aria-hidden="true" />;
}

/** The encrypted fields of a kind, in display order. Secret ones are masked until revealed. */
export const kindFields: Record<VaultKind, { key: string; secret: boolean; multiline?: boolean }[]> = {
  login: [
    { key: "username", secret: false },
    { key: "password", secret: true },
    { key: "notes", secret: false, multiline: true },
  ],
  api_key: [
    { key: "key", secret: true },
    { key: "notes", secret: false, multiline: true },
  ],
  note: [{ key: "text", secret: true, multiline: true }],
  totp: [{ key: "notes", secret: false, multiline: true }],
  card: [
    { key: "number", secret: true },
    { key: "expiry", secret: true },
    { key: "cvc", secret: true },
    { key: "holder", secret: false },
    { key: "address_line1", secret: false },
    { key: "address_line2", secret: false },
    { key: "city", secret: false },
    { key: "postal_code", secret: false },
    { key: "region", secret: false },
    { key: "country", secret: false },
    { key: "notes", secret: false, multiline: true },
  ],
};

/** The tag of a virtual card Bragnan made for one purchase (ADR-0079): it closes by itself. */
export const VIRTUAL_CARD_TAG = "virtual-card";

/** A card as it shows in clear: its brand and last four digits (ADR-0054). */
export function cardLabel(
  card: { brand: string; last4: string } | null | undefined,
  brandName: string,
): string | null {
  return card ? `${brandName} •••• ${card.last4}` : null;
}

export function hostOf(url: string | null | undefined): string | null {
  if (!url) return null;
  try {
    return new URL(url).host;
  } catch {
    return null;
  }
}

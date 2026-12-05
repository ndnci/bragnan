import {
  IconKey,
  IconLogin2,
  IconNote,
  IconPlugConnected,
  IconShieldLock,
  type Icon,
} from "@tabler/icons-react";
import type { VaultKind } from "@/lib/api";

export const vaultKinds: VaultKind[] = ["login", "api_key", "note", "totp"];

const icons: Record<string, Icon> = {
  login: IconLogin2,
  api_key: IconKey,
  note: IconNote,
  totp: IconShieldLock,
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
};

export function hostOf(url: string | null | undefined): string | null {
  if (!url) return null;
  try {
    return new URL(url).host;
  } catch {
    return null;
  }
}

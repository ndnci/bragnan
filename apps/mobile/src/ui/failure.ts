/** Why the instance said no, in the person's language; what the screen says of any other failure. */
import { Alert } from "react-native";
import { useTranslations } from "use-intl";
import { refusedByDemo, refusedByRole } from "@bragnan/client";
import { blockedOf, blockWays, type Blocked } from "@bragnan/client/blocks";
import { ApiError } from "@bragnan/sdk";

export function useFailure() {
  const t = useTranslations();
  // What is full, and who can allow more (ADR-0142).
  const full = (blocked: Blocked) => {
    const { kind, used, limit } = blocked;
    const said = t(`shared.blocks.kinds.${kind}`, { used: used ?? 0, limit: limit ?? 0 });
    return blockWays(blocked, false)?.ask ? `${said} ${t("shared.blocks.ask")}` : said;
  };
  return (e: unknown, other = t("common.error")): string => {
    const blocked = e instanceof ApiError ? blockedOf(e.blocked) : null;
    if (blocked) return full(blocked);
    return refusedByDemo(e) ? t("shared.demo.refused") : refusedByRole(e) ? t("common.role") : other;
  };
}

/** Says a failure over the screen, for an action whose screen has no place for it: none fails in silence. */
export function useRefused() {
  const failure = useFailure();
  return (e: unknown) => Alert.alert(failure(e));
}

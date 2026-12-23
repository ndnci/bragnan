/** Why the instance said no, in the person's language; what the screen says of any other failure. */
import { useTranslations } from "use-intl";
import { refusedByDemo, refusedByRole } from "@bragnan/client";

export function useFailure() {
  const t = useTranslations();
  return (e: unknown, other = t("common.error")): string =>
    refusedByDemo(e) ? t("shared.demo.refused") : refusedByRole(e) ? t("common.role") : other;
}

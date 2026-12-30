import { useTranslations } from "next-intl";
import type { Layout } from "@/lib/layouts";

/** What an arrangement is called: by its owner, by the administrators who made it, or in the list. */
export function useLayoutName() {
  const t = useTranslations("settings.layout");
  return ({ id, name, made }: Layout, phone = false) =>
    name ?? (made ? t("make.ofAdministrators") : t(`${phone ? "phone." : ""}names.${id}`));
}

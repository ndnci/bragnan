import { useTranslations } from "next-intl";
import { kindKey } from "@/lib/serverWork";

/** What a kind of work is called; its own name for one newer than this page. */
export function useKindName() {
  const t = useTranslations("work.kinds");
  return (kind: string) => (t.has(kindKey(kind)) ? t(kindKey(kind)) : kind);
}

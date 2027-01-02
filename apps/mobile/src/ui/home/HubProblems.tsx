/** The systems of a home that gave nothing, each with the reason, and a button that asks them again. */
import { useTranslations } from "use-intl";
import type { HomeDevices } from "@bragnan/client/home";
import { Actions, Button, Notice } from "../kit";
import { useApiProblem } from "../pages/ApiFields";

export function HubProblems({
  hubs,
  reading,
  onAgain,
}: {
  hubs: HomeDevices["hubs"];
  reading: boolean;
  onAgain: () => void;
}) {
  const t = useTranslations("shared.pages.devices");
  const problemOf = useApiProblem();
  const failed = hubs.filter((h) => h.problem);
  if (failed.length === 0) return null;
  return (
    <>
      <Notice>{failed.map((h) => problemOf(h.problem!, h.name)).join("\n")}</Notice>
      <Actions>
        <Button small kind="light" label={t("again")} busy={reading} onPress={onAgain} />
      </Actions>
    </>
  );
}

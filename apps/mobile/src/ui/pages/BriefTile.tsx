/** What the last morning brief of the person said, and when the next one comes (ADR-0305), as on the web. */
import { View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { AnswerValues } from "../answer/context";
import { Note } from "../kit";
import { Markdown } from "../Markdown";
import { Failed, styles } from "./parts";
import { TileSkeleton } from "./Waiting";

export function BriefTile() {
  const t = useTranslations("shared.pages");
  const format = useFormatter();
  const api = useApi();
  const { instance } = useApp();
  const read = useQuery({
    queryKey: ["automations", instance?.id, "brief"],
    queryFn: () => unwrap(api.GET("/api/v1/me/brief")),
  });
  if (read.isError && !read.data) return <Failed error={read.error} />;
  if (!read.data) return <TileSkeleton kind="brief" />;
  const { brief, last } = read.data;
  const day = (at: string) =>
    format.dateTime(new Date(at), {
      weekday: "long",
      day: "numeric",
      month: "long",
      hour: "numeric",
      minute: "2-digit",
    });
  const next = brief?.on && brief.next_at ? t("nextBrief.next", { when: day(brief.next_at) }) : null;
  if (!last)
    return brief ? (
      <Note>{next ?? t("nextBrief.pausedHint")}</Note>
    ) : (
      <View style={styles.rows}>
        <Note>{t("brief.none")}</Note>
        <Note>{t("phone.brief")}</Note>
      </View>
    );
  return (
    <View style={styles.rows}>
      <Note>{day(last.at)}</Note>
      {/* What lives in it is read through the request it is the answer of (ADR-0138). */}
      <AnswerValues id={last.run_id} ask={() => undefined} asking={false} written over>
        <Markdown source={last.text} />
      </AnswerValues>
      {next && <Note>{next}</Note>}
    </View>
  );
}

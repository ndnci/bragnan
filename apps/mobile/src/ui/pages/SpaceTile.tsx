/** What a shared space says to Bragnan (ADR-0305), as on the web; the message box is on the screen of the conversation. */
import { View } from "react-native";
import { useRouter } from "expo-router";
import { useFormatter, useTranslations } from "use-intl";
import type { TileConfig } from "@bragnan/client/pages";
import { useShared, useThread, useThreads } from "@/spaces";
import { AnswerValues } from "../answer/context";
import { Actions, Button, Label, Note } from "../kit";
import { Markdown } from "../Markdown";
import { Pick } from "../Pick";
import { useTheme } from "../theme";
import { Text } from "../Text";
import type { Part } from "./fields";
import { Failed, Line, LINES, styles } from "./parts";
import { TileSkeleton } from "./Waiting";

export function SpaceTile({ config }: { config: TileConfig }) {
  const t = useTranslations("shared.pages.space");
  const shared = useShared();
  if (!shared) return <TileSkeleton kind="space" />;
  const space = shared.spaces.find((w) => w.id === config.space_id);
  if (!shared.talks) return <Note>{t("off")}</Note>;
  if (!space) return <Note>{t("notIn")}</Note>;
  return config.thread_id ? (
    <InThread id={config.thread_id} />
  ) : (
    <InSpace space={space.id} writes={space.role !== "viewer"} />
  );
}

/** The last conversations of a space. */
export function InSpace({ space, writes }: { space: string; writes: boolean }) {
  const t = useTranslations("shared.pages");
  const theme = useTheme();
  const format = useFormatter();
  const router = useRouter();
  const threads = useThreads(space);
  if (threads.isError && !threads.data) return <Failed error={threads.error} />;
  if (!threads.data) return <TileSkeleton kind="space" />;
  return (
    <View style={styles.rows}>
      {threads.data.length === 0 && <Note>{t("space.emptyRead")}</Note>}
      {threads.data.slice(0, LINES).map((x) => (
        <Line
          key={x.id}
          icon={x.automatic ? "bolt" : "chat"}
          tone={x.unread ? theme.accent : theme.muted}
          name={x.title}
          about={`${x.people.join(", ")} · ${format.relativeTime(new Date(x.updated_at), Date.now())}`}
          onPress={() => router.push({ pathname: "/thread/[id]", params: { id: x.id } })}
        />
      ))}
      {writes && (
        <Actions>
          <Button
            small
            kind="light"
            icon="pencil"
            label={t("phone.write")}
            onPress={() => router.push({ pathname: "/spaces", params: { space } })}
          />
        </Actions>
      )}
    </View>
  );
}

/** The last thing somebody asked in one, and the answer. */
function InThread({ id }: { id: string }) {
  const t = useTranslations("shared.pages");
  const ts = useTranslations("shared.spaces");
  const theme = useTheme();
  const format = useFormatter();
  const router = useRouter();
  const read = useThread(id);
  if (read.isError && !read.data) return <Failed error={read.error} />;
  const page = read.data?.pages[0];
  if (!page) return <TileSkeleton kind="space" />;
  const last = page.said.at(-1);
  return (
    <View style={styles.rows}>
      <Text style={[styles.name, styles.strong, { color: theme.text }]}>{page.thread.title}</Text>
      {last && (
        <>
          <Note>
            {`${last.automation ?? (last.mine ? ts("you") : last.who)} · ${format.relativeTime(new Date(last.asked_at), Date.now())}`}
          </Note>
          {last.asked.trim() !== "" && <Text style={[styles.name, { color: theme.text }]}>{last.asked}</Text>}
          {last.answer && (
            <AnswerValues id={last.run_id} ask={() => undefined} asking={false} written over>
              <Markdown source={last.answer} />
            </AnswerValues>
          )}
        </>
      )}
      <Actions>
        <Button
          small
          kind="light"
          icon="chat"
          label={t("phone.talk")}
          onPress={() => router.push({ pathname: "/thread/[id]", params: { id } })}
        />
      </Actions>
    </View>
  );
}

const ALL = "all";

/** Which space, then all its conversations or always the same one. */
export function SpaceFields({ config, onChange }: Part) {
  const t = useTranslations("shared.pages.space");
  const ts = useTranslations("shared.spaces");
  const shared = useShared();
  const threads = useThreads(config.space_id).data;
  return (
    <>
      <View style={styles.rows}>
        <Label>{t("which")}</Label>
        {shared?.spaces.length === 0 ? (
          <Note>{ts("none.title")}</Note>
        ) : (
          <Pick
            label={t("which")}
            options={(shared?.spaces ?? []).map((w) => ({ value: w.id, label: w.name }))}
            chosen={config.space_id ? [config.space_id] : []}
            onChange={([space_id]) => onChange(space_id ? { space_id } : {})}
          />
        )}
        <Note>{t("whichAbout")}</Note>
      </View>
      {config.space_id && (
        <View style={styles.rows}>
          <Label>{t("shown")}</Label>
          <Pick
            label={t("shown")}
            options={[
              { value: ALL, label: t("all") },
              ...(threads ?? []).map((x) => ({ value: x.id, label: x.title, note: x.people.join(", ") })),
            ]}
            chosen={[config.thread_id ?? ALL]}
            onChange={([one]) =>
              onChange({ space_id: config.space_id, ...(one && one !== ALL && { thread_id: one }) })
            }
          />
        </View>
      )}
    </>
  );
}

/** A terminal of the server, for who administers it (ADR-0263): the same as Administration, Terminal on the web. */
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { installerOf, type TerminalEnd } from "@bragnan/client/serverTerminal";
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";
import { AboveKeyboard, Actions, Button, Card, Field, Note, Notice, Screen, Title } from "@/ui/kit";
import { SkeletonRows } from "@/ui/Skeleton";
import { TerminalPage } from "@/ui/TerminalPage";
import { Text } from "@/ui/Text";
import { useTheme } from "@/ui/theme";

type About = Schemas["ServerTerminal"];

const DIGITS = 6;

/** The one this app opened: it goes on for a moment without a screen, so that coming back finds it again. */
let opened: string | null = null;

export default function Terminal() {
  const t = useTranslations("shared.serverTerminal");
  const api = useApi();
  const failure = useFailure();
  const { instance } = useApp();
  const [found] = useState(opened);
  const [id, setId] = useState(opened);
  const [ended, setEnded] = useState<TerminalEnd>();
  const about = useQuery({
    queryKey: ["server-terminal", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/admin/terminal")),
  });
  const now = (next: string | null, why?: TerminalEnd) => {
    opened = next;
    setId(next);
    setEnded(why);
  };

  if (id)
    return (
      <AboveKeyboard>
        <Screen scroll={false}>
          <TerminalPage key={id} id={id} back={found === id} onEnd={(why) => now(null, why)} />
        </Screen>
      </AboveKeyboard>
    );
  return (
    <Screen>
      <Note>{t("intro")}</Note>
      {about.isLoading && <SkeletonRows />}
      {about.error && <Notice tone="danger">{failure(about.error)}</Notice>}
      {about.data?.state === "ready" && <WithCode about={about.data} ended={ended} onOpen={now} />}
      {about.data && about.data.state !== "ready" && (
        <NotHere state={about.data.state} busy={about.isFetching} onAgain={() => void about.refetch()} />
      )}
    </Screen>
  );
}

function NotHere({
  state,
  busy,
  onAgain,
}: {
  state: Exclude<About["state"], "ready">;
  busy: boolean;
  onAgain: () => void;
}) {
  const t = useTranslations("shared.serverTerminal");
  const theme = useTheme();
  const api = useApi();
  const { instance } = useApp();
  const server = useQuery({
    queryKey: ["server", instance?.id],
    queryFn: () => unwrap(api.GET("/api/v1/admin/server")),
  });
  const script = installerOf(server.data?.status);
  const command = {
    not_allowed: `${script} terminal on`,
    no_manager: "./install.sh install --manager",
    silent: `${script} status`,
    off: null,
    rootless: null,
  }[state];
  const line = command && (
    <Text selectable style={{ color: theme.text, fontFamily: "monospace", fontSize: 14 }}>
      {command}
    </Text>
  );
  if (state !== "not_allowed")
    return (
      <>
        <Notice>{t(state)}</Notice>
        {line}
      </>
    );
  return (
    <Card>
      <Title>{t("allow.title")}</Title>
      <Note>{t("allow.why")}</Note>
      <Note>{t("allow.run")}</Note>
      {line}
      <Note>{t("allow.scan")}</Note>
      <Actions end>
        <Button small icon="refresh" label={t("allow.again")} busy={busy} onPress={onAgain} />
      </Actions>
    </Card>
  );
}

function WithCode({
  about,
  ended,
  onOpen,
}: {
  about: About;
  ended?: TerminalEnd;
  onOpen: (id: string) => void;
}) {
  const t = useTranslations("shared.serverTerminal");
  const api = useApi();
  const failure = useFailure();
  const qc = useQueryClient();
  const [code, setCode] = useState("");
  const open = useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/terminal", { body: { code, cols: 40, rows: 24 } })),
    onSuccess: ({ id }) => onOpen(id),
    onError: () => {
      setCode("");
      void qc.invalidateQueries({ queryKey: ["server-terminal"] });
    },
  });
  const said = (e: unknown) => {
    if (!(e instanceof ApiError)) return failure(e);
    if (e.fields.some((f) => f.field === "code")) return t("wrong");
    if (e.status === 429) return t("waitLater");
    return e.fields.some((f) => f.code === "too_many") ? t("tooMany") : failure(e);
  };
  const waits = about.wait > 0;
  return (
    <Card>
      {ended && (
        <Notice tone={ended === "left" || ended === "closed" ? "ok" : "warn"}>{t(`ended.${ended}`)}</Notice>
      )}
      <Field
        label={t("code")}
        value={code}
        onChangeText={(v) => setCode(v.replace(/\D/g, "").slice(0, DIGITS))}
        keyboardType="number-pad"
        autoComplete="one-time-code"
        textContentType="oneTimeCode"
        maxLength={DIGITS}
      />
      <Note>{t("codeAbout")}</Note>
      {waits ? (
        <Notice tone="danger">{t("wait", { minutes: Math.ceil(about.wait / 60) })}</Notice>
      ) : (
        open.error && <Notice tone="danger">{said(open.error)}</Notice>
      )}
      <Actions end>
        <Button
          small
          label={t(ended ? "again" : "open")}
          busy={open.isPending}
          disabled={code.length !== DIGITS || waits}
          onPress={() => open.mutate()}
        />
      </Actions>
      <Note>{t("rules")}</Note>
    </Card>
  );
}

/**
 * Actions waiting for the person, those asked at the same time together: allow them, allow everything
 * of the same kind for longer (not for critical ones), or refuse (ADR-0117).
 */
import { useState, type ReactNode } from "react";
import { ScrollView, StyleSheet, View } from "react-native";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import {
  acceptable,
  whatIsAsked,
  longerAbout,
  whyAsked,
  type Shown,
  type AskedService,
} from "@bragnan/client/asked";
import type { ServerAsks } from "@bragnan/client/question";
import { unwrap } from "@bragnan/sdk";
import type { Accepting } from "@/accepting";
import { useApi } from "@/state";
import { useTheme } from "./theme";
import { MONO } from "./fonts";
import { AnswerMenu } from "./AnswerMenu";
import { Actions, Badge, Button, Card, Heading, LinkText, Note, Notice } from "./kit";
import { PhoneQuestion } from "./PhoneQuestion";
import { ServerQuestion } from "./ServerQuestion";
import { useToolName } from "./toolName";
import { Text } from "@/ui/Text";

export interface ApprovalLike {
  id: string;
  tool?: string | null;
  title: string;
  summary: string;
  /** What to show, one thing after the other; empty when `summary` says everything. */
  shown: Shown[];
  risk: string;
  canRemember: boolean;
  /** The connected service it goes to: everything of it can be allowed for longer. */
  service: AskedService | null;
  /** The name of the automation that asks, and will again at each run (ADR-0268). */
  automation: string | null;
  /** What a connected service asks, instead of an approval. */
  question: ServerAsks | null;
  /** `outside_content` or `unknown_address`: what the request read could be steering it. */
  reason: string | null;
  /** What it would send, what does not fit, or what a check says (`secret`, `second_opinion`, `own_check`). */
  reasonDetail: string | null;
  status: string;
}

/** What an action does: each thing under its name, what is code as code; or its sentence. */
function What({ asked: a }: { asked: ApprovalLike }) {
  const t = useTranslations("shared.approval.fields");
  const ts = useTranslations("shared.approval");
  const theme = useTheme();
  if (a.shown.length === 0) {
    const what = whatIsAsked(a.title, a.summary);
    return what ? <Note>{what}</Note> : null;
  }
  return (
    <View style={styles.what}>
      {a.shown.map((s, i) => {
        const name = t.has(s.name) ? t(s.name) : s.name.replaceAll("_", " ");
        if (s.name === "note") return <Note key={i}>{s.text}</Note>;
        if (!s.code)
          return (
            <Note key={i}>
              {a.shown.length > 1 && `${ts("named", { name })} `}
              <Text selectable style={{ color: theme.text }}>
                {s.text}
              </Text>
            </Note>
          );
        return (
          <View key={i} style={styles.what}>
            <Note>{name}</Note>
            <ScrollView
              nestedScrollEnabled
              style={[styles.code, { borderColor: theme.line, backgroundColor: theme.bg }]}
            >
              <Text selectable style={[styles.mono, { color: theme.text }]}>
                {s.text}
              </Text>
            </ScrollView>
          </View>
        );
      })}
    </View>
  );
}

const LONGER = [
  { value: "request", icon: "untilDone" },
  { value: "hour", icon: "clock" },
  { value: "automation", icon: "repeat" },
  { value: "automations", icon: "automations" },
  { value: "always", icon: "always" },
] as const;

/** Where an answer counts when an automation asks: its runs, or those of every automation. */
const inRuns = (value: string) => value === "automation" || value === "automations";

type Longer = (typeof LONGER)[number]["value"];
/** What a longer answer covers: this action, everything of its connected service (ADR-0225), or everything. */
type Covers = "action" | "service" | "everything";
type Way = "conversation" | "once" | Longer | `${Exclude<Covers, "action">}.${Longer}`;

type Asked = {
  asked: readonly [ApprovalLike, ...ApprovalLike[]];
  /** Leads to the field, where what is written answers instead of the buttons. */
  onWords?: () => void;
  /** The conversation on screen: everything can be accepted in it from here (ADR-0283). */
  accepting?: Accepting | null;
  /** Its request stands still until this is answered. */
  waits?: boolean;
};

/** What waits for the person: an action to allow, a question of a connected service, or one for this phone. */
export function ApprovalCard({ asked, onWords, accepting, waits }: Asked) {
  const t = useTranslations("shared.approval");
  const [a] = asked;
  const words = onWords && a.status === "pending" && <LinkText label={t("inWords")} onPress={onWords} />;
  return (
    <>
      {a.question?.phone ? (
        <PhoneQuestion id={a.id} asks={a.question.phone} status={a.status}>
          {words}
        </PhoneQuestion>
      ) : a.question ? (
        <ServerQuestion id={a.id} asks={a.question} status={a.status}>
          {words}
        </ServerQuestion>
      ) : (
        <ActionCard asked={asked} accepting={accepting} waits={waits}>
          {words}
        </ActionCard>
      )}
      {words && <Note>{t("inWordsAbout")}</Note>}
    </>
  );
}

function ActionCard({
  asked,
  accepting,
  waits,
  children,
}: Omit<Asked, "onWords"> & { children?: ReactNode }) {
  const t = useTranslations("shared.approval");
  const tl = useTranslations("shared.approval.longer");
  const ta = useTranslations("approval");
  const te = useTranslations("shared.acceptAll");
  const theme = useTheme();
  const tc = useTranslations("common");
  const toolName = useToolName();
  const api = useApi();
  const qc = useQueryClient();
  const [busy, setBusy] = useState<"yes" | "no" | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [error, setError] = useState(false);
  const [oneByOne, setOneByOne] = useState(false);
  const [a] = asked;
  if (oneByOne)
    return (
      <>
        {asked.map((one) => (
          <ActionCard key={one.id} asked={[one]} accepting={accepting} waits={waits} />
        ))}
        <LinkText label={t("together", { count: asked.length })} onPress={() => setOneByOne(false)} />
      </>
    );
  const several = asked.length > 1;
  const why = whyAsked(a.reason, a.reasonDetail);
  const about = longerAbout(a.reason);
  const decide = async (approve: boolean, remember: "once" | Longer = "once", covers: Covers = "action") => {
    setBusy(approve ? "yes" : "no");
    setError(false);
    try {
      const r = await unwrap(
        api.POST("/api/v1/approvals/{id}/decide", {
          params: { path: { id: a.id } },
          body: {
            approve,
            remember,
            all: several,
            service: covers === "service",
            everything: covers === "everything",
          },
        }),
      );
      setStatus(r.status);
      void qc.invalidateQueries({ queryKey: ["inbox"] });
    } catch {
      setError(true);
    } finally {
      setBusy(null);
    }
  };
  const now = a.status === "pending" ? (status ?? a.status) : a.status;
  const action = toolName(a.tool, a.title);
  /** A critical action of a connected service can be allowed for longer (ADR-0225); one of Bragnan cannot. */
  const everyTime = a.risk === "critical" && !a.canRemember;
  const service = about === "sameAction" ? a.service : null;
  const ways = LONGER.filter(({ value }) => a.automation || !inRuns(value));
  // Not under a card that would wait all the same, nor in a conversation where it is on already.
  const acceptsAll =
    !!accepting && !accepting.on && !accepting.shared && !a.automation && acceptable(a.reason);
  const where = (value: string) =>
    value === "automations"
      ? tl("automationsAbout")
      : value === "automation" && a.automation
        ? tl("automationAbout", { name: a.automation })
        : undefined;
  return (
    <Card>
      <Heading
        icon="shield"
        tone="warn"
        end={
          (a.risk === "low" || a.risk === "sensitive" || a.risk === "critical") && (
            <Badge tone={a.risk === "critical" ? "danger" : "warn"}>{t(`risk.${a.risk}`)}</Badge>
          )
        }
      >
        {several ? t("titleSeveral", { action, count: asked.length }) : t("title", { action })}
      </Heading>
      {asked.map((one) => (
        <What key={one.id} asked={one} />
      ))}
      {why &&
        (why.care ? (
          <Notice>{t(why.text, { why: a.reasonDetail ?? "" })}</Notice>
        ) : (
          <Note>{t(why.text)}</Note>
        ))}
      {/* Not beside a yes that holds for the whole request, which says how long, nor where everything can be accepted. */}
      {everyTime && !accepting?.on && !acceptsAll && !a.shown.some((s) => s.name === "for_minutes") && (
        <Note>{t("everyTime")}</Note>
      )}
      {accepting?.on && waits && now === "pending" && <Note>{te("still")}</Note>}
      {error && <Notice tone="danger">{tc("error")}</Notice>}
      {now === "pending" && a.automation && a.canRemember && (
        <>
          <Note>{t("from", { name: a.automation })}</Note>
          <Button
            kind="light"
            small
            icon="repeat"
            label={t("everyRun")}
            accessibilityHint={t("everyRunAbout", { action })}
            disabled={!!busy}
            onPress={() => void decide(true, "automation")}
          />
          <Button
            kind="light"
            small
            icon="automations"
            label={t("everyAutomation")}
            accessibilityHint={t("everyAutomationAbout", { action })}
            disabled={!!busy}
            onPress={() => void decide(true, "automations")}
          />
        </>
      )}
      {now === "pending" ? (
        <Actions
          end
          start={
            (several || children) && (
              <>
                {several && (
                  <LinkText label={t("oneByOne")} disabled={!!busy} onPress={() => setOneByOne(true)} />
                )}
                {children}
              </>
            )
          }
        >
          <Button
            kind="neutral"
            small
            label={t("deny")}
            busy={busy === "no"}
            disabled={!!busy}
            onPress={() => void decide(false)}
          />
          {a.canRemember || acceptsAll ? (
            <AnswerMenu<Way>
              label={t("approve")}
              title={action}
              arrow={tl("label")}
              busy={busy === "yes"}
              onPress={() => void decide(true)}
              onPick={(way) => {
                if (way === "conversation") return accepting?.set(true);
                const [covers, remember] = way.split(".") as [Covers, Longer | undefined];
                if (remember) void decide(true, remember, covers);
                else void decide(true, way as "once" | Longer);
              }}
              groups={[
                {
                  answers: [
                    {
                      value: "once",
                      icon: "check",
                      name: tl(several ? "these" : "once"),
                      about: tl("onceAbout"),
                    },
                  ],
                },
                ...(a.canRemember
                  ? [
                      {
                        title: tl(about, { action }),
                        about: about === "noDoubt" ? tl("noDoubtAbout") : undefined,
                        answers: ways.map(({ value, icon }) => ({
                          value,
                          icon,
                          name: tl(value),
                          about: value === "always" ? tl("alwaysAbout") : where(value),
                        })),
                      },
                    ]
                  : []),
                ...(service
                  ? [
                      {
                        title: tl("everything", { service: service.name }),
                        about: tl("everythingAbout", { service: service.name }),
                        answers: ways
                          .filter(({ value }) => !inRuns(value) || service.always)
                          .map(({ value, icon }) => ({
                            value: `service.${value}` as const,
                            icon,
                            name: tl(value),
                            about:
                              value === "always"
                                ? tl(service.always ? "everythingAlways" : "everythingDestroys", {
                                    service: service.name,
                                  })
                                : where(value),
                            disabled: value === "always" && !service.always,
                          })),
                      },
                    ]
                  : []),
                // Never for good from here: that is the autonomy of the instance.
                ...(a.canRemember
                  ? [
                      {
                        title: tl("whatever"),
                        about: tl("whateverAbout"),
                        answers: ways
                          .filter(({ value }) => value === "request" || value === "hour")
                          .map(({ value, icon }) => ({
                            value: `everything.${value}` as const,
                            icon,
                            name: tl(value),
                          })),
                      },
                    ]
                  : []),
                // The same as the switch of the message box.
                ...(acceptsAll
                  ? [
                      {
                        title: te("title"),
                        about: te("about"),
                        answers: [
                          {
                            value: "conversation" as const,
                            icon: "acceptAll" as const,
                            name: te("conversation"),
                          },
                        ],
                      },
                    ]
                  : []),
              ]}
            />
          ) : (
            <Button
              small
              label={t("approve")}
              busy={busy === "yes"}
              disabled={!!busy}
              onPress={() => void decide(true)}
            />
          )}
        </Actions>
      ) : (
        <Note tone={now === "approved" ? "ok" : undefined}>
          {ta(`status.${["approved", "denied", "expired"].includes(now) ? now : "pending"}`)}
        </Note>
      )}
    </Card>
  );
}

const styles = StyleSheet.create({
  what: { gap: 4 },
  code: { maxHeight: 220, borderWidth: StyleSheet.hairlineWidth, borderRadius: 10, padding: 10 },
  mono: { fontFamily: MONO, fontSize: 12, lineHeight: 17 },
});

"use client";

import {
  draftOf,
  isComplete,
  problemOf,
  replyOf,
  siteOfPage,
  type Draft,
  type QuestionField,
  type ServerAsks,
  type Written,
} from "@bragnan/client/question";
import { Button, NumberInput, Switch, TextInput } from "@mantine/core";
import { IconExternalLink, IconMessageQuestion } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState, type ReactNode } from "react";
import { useDecideApproval } from "@/lib/api";
import { useFades } from "@/lib/fades";
import { DateField, DateTimeField } from "../DateField";
import { MultiSelect, Select } from "../Select";
import { useNotify } from "../panels/ui";

/** One field, as the service described it. `wrong`: say what is missing. */
export function QuestionInput({
  field: f,
  value,
  wrong,
  onChange,
}: {
  field: QuestionField;
  value: Written;
  wrong: boolean;
  onChange: (value: Written) => void;
}) {
  const t = useTranslations("run.question");
  const problem = wrong ? problemOf(f, value) : null;
  const common = {
    label: f.title,
    description: f.description ?? undefined,
    required: f.required,
    error: problem && t(`problem.${problem}`),
    size: "xs" as const,
  };
  const data = f.choices.map((c) => ({ value: c.value, label: c.title }));
  const text = typeof value === "string" ? value : "";
  switch (f.kind) {
    case "switch":
      return (
        <Switch
          label={f.title}
          description={f.description ?? undefined}
          size="xs"
          checked={value === true}
          onChange={(e) => onChange(e.currentTarget.checked)}
        />
      );
    case "choice":
      return (
        <Select
          {...common}
          data={data}
          placeholder={t("choose")}
          value={text || null}
          clearable={!f.required}
          onChange={onChange}
        />
      );
    case "choices":
      return (
        <MultiSelect
          {...common}
          data={data}
          placeholder={t("choose")}
          maxValues={f.max ?? undefined}
          value={Array.isArray(value) ? value : []}
          onChange={onChange}
        />
      );
    case "number":
    case "integer":
      return (
        <NumberInput
          {...common}
          allowDecimal={f.kind === "number"}
          min={f.min ?? undefined}
          max={f.max ?? undefined}
          clampBehavior="none"
          value={typeof value === "number" ? value : ""}
          onChange={(v) => onChange(typeof v === "number" ? v : null)}
        />
      );
    case "date":
      return <DateField {...common} value={text} clearable={!f.required} near onChange={onChange} />;
    case "date_time": {
      const [date = "", time = ""] = text.split("T");
      return (
        <DateTimeField
          {...common}
          date={date}
          time={time}
          clearable={!f.required}
          near
          onChange={(d, at) => onChange(d && `${d}T${at}`)}
        />
      );
    }
    default:
      return (
        <TextInput
          {...common}
          type={f.kind === "text" ? "text" : f.kind}
          value={text}
          onChange={(e) => onChange(e.currentTarget.value)}
        />
      );
  }
}

/**
 * What was written and not sent yet, by question. The card is made anew when a phone is turned or a window made
 * narrower, and nobody fills a form twice for that. In memory only: it goes when the page does.
 */
const drafts = new Map<string, Draft>();

/**
 * A connected service asks the person something in the middle of an action (ADR-0164): who asks, in its own
 * words, the fields it wants, or the page it wants opened. Not answering stops the action.
 */
export function ServerQuestion({
  id,
  asks,
  children,
}: {
  id: string;
  asks: ServerAsks;
  children?: ReactNode;
}) {
  const t = useTranslations("run.question");
  const notify = useNotify();
  const decide = useDecideApproval();
  const label = useId();
  const fades = useFades<HTMLDivElement>();
  const [draft, setDraft] = useState(() => drafts.get(id) ?? draftOf(asks));
  const write = (question: string, field: string, value: Written) => {
    const before = drafts.get(id) ?? draft;
    const written = { ...before, [question]: { ...before[question], [field]: value } };
    drafts.set(id, written);
    setDraft(written);
  };
  const answered = { onSuccess: () => void drafts.delete(id), onError: notify.error };
  const [tried, setTried] = useState(false);
  const pages = asks.questions.every((q) => q.url);
  const send = () => {
    setTried(true);
    if (!isComplete(asks, draft)) return;
    decide.mutate({ id, approve: true, reply: replyOf(asks, draft) }, answered);
  };
  return (
    <form
      noValidate
      aria-labelledby={label}
      className="flex flex-col gap-2.5 text-start"
      data-testid="server-question"
      onSubmit={(e) => {
        e.preventDefault();
        send();
      }}
    >
      <div className="flex items-center gap-2">
        <IconMessageQuestion size={18} className="shrink-0 text-accent" aria-hidden="true" />
        <p id={label} className="m-0 flex-1 text-sm font-medium">
          {t("title", { server: asks.server })}
        </p>
      </div>
      <div
        // Scrolls when it is long: with the keyboard too.
        tabIndex={0}
        role="group"
        aria-label={t("what")}
        ref={fades}
        className="fades flex max-h-[320px] flex-col gap-3 overflow-y-auto pb-0.5"
      >
        {asks.questions.map((q) => (
          <div key={q.key} className="flex flex-col gap-2">
            <p className="m-0 whitespace-pre-line text-sm [overflow-wrap:anywhere]">{q.message}</p>
            {q.url && (
              <>
                {/* The whole address, so that nobody goes somewhere they did not read. */}
                <p className="m-0 text-[11px] text-muted [overflow-wrap:anywhere]">{q.url}</p>
                <Button
                  component="a"
                  href={q.url}
                  target="_blank"
                  rel="noopener noreferrer"
                  size="compact-sm"
                  variant="light"
                  className="self-start"
                  leftSection={<IconExternalLink size={16} />}
                >
                  {t("open", { site: siteOfPage(q.url) })}
                </Button>
                <p className="m-0 text-[11px] text-muted">{t("pageHint")}</p>
              </>
            )}
            {q.fields.map((f) => (
              <QuestionInput
                key={f.name}
                field={f}
                value={draft[q.key]?.[f.name] ?? null}
                wrong={tried}
                onChange={(v) => write(q.key, f.name, v)}
              />
            ))}
          </div>
        ))}
      </div>
      <p className="m-0 text-[11px] text-muted">{t("who", { server: asks.server })}</p>
      <div className="flex flex-wrap items-center gap-2">
        {children}
        <span className="flex-1" />
        <Button
          size="compact-sm"
          radius="xl"
          variant="default"
          disabled={decide.isPending}
          onClick={() => decide.mutate({ id, approve: false }, answered)}
        >
          {t("decline")}
        </Button>
        <Button type="submit" size="compact-sm" radius="xl" loading={decide.isPending}>
          {t(pages ? "continue" : "send")}
        </Button>
      </div>
    </form>
  );
}

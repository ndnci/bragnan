"use client";

import {
  ActionIcon,
  Button,
  Checkbox,
  Input,
  NumberInput,
  Progress,
  Radio,
  Rating,
  Slider,
  Switch,
  Textarea,
  TextInput,
  Tooltip,
  UnstyledButton,
} from "@mantine/core";
import type {
  ApiCall,
  ChecklistView,
  ChoicesView,
  ControlInput,
  ControlsView,
  FormField,
  FormView,
  QuizView,
} from "@bragnan/client/views";
import { niceStep } from "@bragnan/client/chart";
import { namedValues } from "@bragnan/client/live";
import {
  advisedFirst,
  answersAsMessage,
  askedBy,
  fieldOptions,
  type FormValue,
  givenFor,
  IN_VIEW,
  lacking,
} from "@bragnan/client/views";
import { IconCheck, IconRestore, IconSend, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { MultiSelect, Select } from "../../Select";
import { DisabledReason, SubmitButton } from "../../Explain";
import { Came, useSend } from "../useSend";
import { Frame, Line, Prose, useAnswer, useWrite } from "./parts";

/** Values people change: every formula of the answer follows, at once and here. */
export function Controls({ title, inputs }: ControlsView) {
  const t = useTranslations("views");
  const { scope, set, given } = useAnswer();
  const own = inputs.filter((i) => !(i.name in given));
  const start = () => own.forEach((input) => set(input.name, Number(input.value)));
  // Before anything is drawn: formulas have their values from the first picture.
  // eslint-disable-next-line react-hooks/exhaustive-deps -- once, with the values it was written with
  useLayoutEffect(start, []);
  const moved = own.some((i) => scope[i.name] !== undefined && scope[i.name] !== Number(i.value));
  return (
    <Frame
      title={title ?? t("tryValues")}
      actions={
        moved && (
          <Tooltip label={t("reset")}>
            <ActionIcon variant="subtle" color="gray" aria-label={t("reset")} onClick={start}>
              <IconRestore size={16} aria-hidden="true" />
            </ActionIcon>
          </Tooltip>
        )
      }
    >
      <div className="flex flex-col gap-4">
        {inputs.map((input) => (
          <Control
            key={input.name}
            input={input}
            value={scope[input.name] ?? Number(input.value)}
            onChange={(value) => set(input.name, value)}
          />
        ))}
      </div>
    </Frame>
  );
}

function Control({
  input,
  value,
  onChange,
}: {
  input: ControlInput;
  value: number;
  onChange: (value: number) => void;
}) {
  const write = useWrite();
  const { label, unit, min = 0, step } = input;
  const max = Math.max(input.max ?? Math.max(100, Number(input.value) * 2), min);
  switch (input.type) {
    case "switch":
      return (
        <Switch label={label} checked={value !== 0} onChange={(e) => onChange(+e.currentTarget.checked)} />
      );
    case "select":
      return (
        <Select
          label={label}
          value={String(value)}
          allowDeselect={false}
          onChange={(v) => v !== null && onChange(Number(v))}
          data={(input.options ?? []).map((o) => ({ value: String(o.value), label: o.label }))}
        />
      );
    case "number":
      return (
        <NumberInput
          label={label}
          value={value}
          min={input.min}
          max={input.max}
          step={step}
          suffix={unit ? ` ${unit}` : undefined}
          onChange={(v) => typeof v === "number" && onChange(v)}
        />
      );
    case "slider":
      return (
        <div>
          <div className="mb-1 flex items-baseline justify-between gap-3 text-sm">
            <span className="font-medium">{label}</span>
            <output className="font-semibold text-accent tabular-nums">{write(value, { unit })}</output>
          </div>
          <Slider
            value={value}
            onChange={onChange}
            min={min}
            max={max}
            step={step ?? niceStep(max - min)}
            label={(v) => write(v, { unit })}
            thumbLabel={label}
            color="accent"
          />
        </div>
      );
  }
}

/**
 * Questions; what is answered leaves as the next message, in words the person can read again, or goes
 * to an API they connected, by the button they press (ADR-0138).
 */
export function Form({ title, text, submit, actions, fields }: FormView) {
  const t = useTranslations("views");
  const tc = useTranslations("common");
  const { ask, asking } = useAnswer();
  const api = useSend();
  const [values, setValues] = useState<Record<number, FormValue>>({});
  const [sent, setSent] = useState(false);
  /** Changes with each new start: the fields forget what was typed. */
  const [round, setRound] = useState(0);
  const missing = lacking(fields, values);
  const said = { yes: t("yes"), no: t("no") };
  const tell = () => {
    setSent(true);
    ask?.(answersAsMessage(title, givenFor(fields, values), said));
  };
  const buttons = actions ?? [{ label: submit ?? t("send"), call: undefined }];
  const off = (call: ApiCall | undefined) => {
    if (sent) return t("sent");
    if (!call) return ask ? undefined : t("readOnly");
    return api.off ? t(api.off === "readOnly" ? api.off : `live.${api.off}`) : undefined;
  };
  const gone = sent && !!api.outcome;
  const press = async (i: number) => {
    const { label, call } = buttons[i]!;
    if (missing || sent || off(call) || api.sending) return;
    if (!call) return asking ? undefined : tell();
    if (await api.send({ label, api: call.api, action: i, values: namedValues(fields, values) }))
      setSent(true);
  };
  return (
    <Frame title={title}>
      <form
        className="flex flex-col gap-4"
        onSubmit={(e) => {
          e.preventDefault();
          void press(0);
        }}
      >
        {text && <Prose>{text}</Prose>}
        {/* Once sent: the button under it says so. */}
        <fieldset disabled={sent} data-reason-shown className="m-0 flex min-w-0 flex-col gap-4 border-0 p-0">
          {fields.map((field, i) => (
            <Field
              key={`${round}-${i}`}
              field={field}
              value={values[i]}
              onChange={(value) => {
                api.forget();
                setValues((v) => ({ ...v, [i]: value }));
              }}
            />
          ))}
        </fieldset>
        <Came outcome={api.outcome} />
        <div className="flex flex-wrap items-center gap-3">
          {/* Sent to an API, the button has nothing more to say than the line above it. */}
          {!gone &&
            buttons.map(({ label, call }, i) => {
              const loading = call ? api.sending : asking && sent;
              if (i === 0)
                return (
                  <SubmitButton
                    key={i}
                    size="sm"
                    loading={loading}
                    disabled={missing || !!off(call)}
                    reason={off(call)}
                    leftSection={
                      sent ? (
                        <IconCheck size={15} aria-hidden="true" />
                      ) : (
                        <IconSend size={15} aria-hidden="true" />
                      )
                    }
                  >
                    {sent ? t("sentShort") : label}
                  </SubmitButton>
                );
              const reason = off(call) ?? (missing ? tc("fillRequired") : null);
              return (
                <DisabledReason key={i} reason={reason}>
                  <Button
                    size="sm"
                    variant="default"
                    loading={loading}
                    disabled={reason !== null}
                    onClick={() => void press(i)}
                  >
                    {label}
                  </Button>
                </DisabledReason>
              );
            })}
          {gone && (
            <Button
              size="sm"
              variant="default"
              leftSection={<IconRestore size={15} aria-hidden="true" />}
              onClick={() => {
                api.forget();
                setValues({});
                setSent(false);
                setRound(round + 1);
              }}
            >
              {t("live.again")}
            </Button>
          )}
        </div>
      </form>
    </Frame>
  );
}

/** Beside what the assistant advises. */
function Advised() {
  const t = useTranslations("views");
  // Whole on the next line when there is no room beside the answer: the space before it is then not drawn.
  return (
    <>
      {" "}
      <span className="inline-block text-xs font-semibold whitespace-nowrap text-accent">
        {t("recommended")}
      </span>
    </>
  );
}

/**
 * The options of a question, all in view: radio buttons, or boxes when several can be chosen. "Another
 * answer" is one's own words.
 */
function InView({
  field,
  value,
  onChange,
}: {
  field: FormField;
  value: FormValue | undefined;
  onChange: (value: FormValue) => void;
}) {
  const t = useTranslations("views");
  const options = fieldOptions(field);
  const many = field.type === "many";
  const known = (v: string) => options.some((o) => o.label === v);
  const picked = Array.isArray(value) ? value : typeof value === "string" && value ? [value] : [];
  const [own, setOwn] = useState<string | null>(null);
  const give = (from: readonly string[], words: string | null) => {
    const all = [...from.filter(known), ...(words?.trim() ? [words.trim()] : [])];
    onChange(many ? all : (all[0] ?? ""));
  };
  const Box = many ? Checkbox : Radio;
  return (
    <Input.Wrapper label={field.label} description={field.hint} required={field.required} labelElement="div">
      <div role={many ? "group" : "radiogroup"} aria-label={field.label} className="mt-2 flex flex-col gap-2">
        {options.map(({ label, recommended }) => {
          const on = picked.includes(label);
          return (
            <Box
              key={label}
              checked={on && (many || own === null)}
              onChange={() => {
                if (many) give(on ? picked.filter((p) => p !== label) : [...picked, label], own);
                else {
                  setOwn(null);
                  give([label], null);
                }
              }}
              label={
                <>
                  <Line>{label}</Line>
                  {recommended && <Advised />}
                </>
              }
            />
          );
        })}
        {field.other && (
          <Box
            checked={own !== null}
            onChange={() => {
              const words = many && own !== null ? null : (own ?? "");
              setOwn(words);
              give(many ? picked : [], words);
            }}
            label={t("other")}
          />
        )}
        {own !== null && (
          <TextInput
            aria-label={t("otherAnswer")}
            placeholder={t("otherAnswer")}
            autoFocus
            maxLength={500}
            value={own}
            onChange={(e) => {
              setOwn(e.currentTarget.value);
              give(many ? picked : [], e.currentTarget.value);
            }}
          />
        )}
      </div>
    </Input.Wrapper>
  );
}

function Field({
  field,
  value,
  autoFocus,
  onChange,
}: {
  field: FormField;
  value: FormValue | undefined;
  /** The person just pressed the answer that asks for it: they write at once. */
  autoFocus?: boolean;
  onChange: (value: FormValue) => void;
}) {
  const t = useTranslations("views");
  const common = { label: field.label, description: field.hint, required: field.required };
  const options = fieldOptions(field).map((o) => ({
    value: o.label,
    label: o.label,
    hint: o.recommended ? t("recommended") : undefined,
  }));
  const text = typeof value === "string" ? value : "";
  // A few are quicker to read in view than in a list to open; a long list is searched.
  if ((field.type === "radio" || field.type === "many") && options.length <= IN_VIEW)
    return <InView field={field} value={value} onChange={onChange} />;
  switch (field.type) {
    case "long":
      return (
        <Textarea
          {...common}
          autoFocus={autoFocus}
          autosize
          minRows={2}
          maxRows={8}
          value={text}
          onChange={(e) => onChange(e.currentTarget.value)}
        />
      );
    case "number":
      return (
        <NumberInput
          {...common}
          value={typeof value === "number" ? value : ""}
          onChange={(v) => onChange(v === "" ? "" : Number(v))}
        />
      );
    case "select":
    case "radio":
      return (
        <Select
          {...common}
          data={options}
          creatable={field.other}
          value={text || null}
          onChange={(v) => onChange(v ?? "")}
          placeholder={t("choose")}
        />
      );
    case "many":
      return (
        <MultiSelect
          {...common}
          data={options}
          creatable={field.other}
          value={Array.isArray(value) ? value : []}
          onChange={onChange}
          placeholder={t("choose")}
        />
      );
    case "switch":
      return (
        <Switch
          label={field.label}
          description={field.hint}
          checked={value === true}
          onChange={(e) => onChange(e.currentTarget.checked)}
        />
      );
    case "rating":
      return (
        <Input.Wrapper {...common} labelElement="div">
          <Rating
            mt={4}
            size="lg"
            value={typeof value === "number" ? value : 0}
            onChange={onChange}
            getSymbolLabel={(n) => `${field.label}: ${n}/5`}
          />
        </Input.Wrapper>
      );
    default:
      return (
        <TextInput
          {...common}
          autoFocus={autoFocus}
          type={field.type === "date" ? "date" : "text"}
          value={text}
          onChange={(e) => onChange(e.currentTarget.value)}
        />
      );
  }
}

/** One question with answers to press. */
export function Choices({ question, many = false, options, other = false }: ChoicesView) {
  const t = useTranslations("views");
  const tc = useTranslations("common");
  const { ask, asking } = useAnswer();
  const [picked, setPicked] = useState<readonly string[]>([]);
  /** What the pressed answers need, and what was given for it. */
  const [values, setValues] = useState<Record<number, FormValue>>({});
  /** An answer in the person's own words; null while it is not asked for. */
  const [own, setOwn] = useState<string | null>(null);
  const all = [...picked, ...(own?.trim() ? [own.trim()] : [])];
  const [sent, setSent] = useState(false);
  const fields = askedBy(options, picked);
  const missing = lacking(fields, values);
  /** What opens under the answers is brought into view, down to its button. */
  const opened = useRef<HTMLDivElement>(null);
  const opens = fields.length > 0;
  useEffect(() => {
    if (opens) opened.current?.scrollIntoView({ block: "nearest" });
  }, [opens, picked]);
  const send = (labels: readonly string[]) => {
    if (!ask || asking || sent || labels.length === 0 || missing) return;
    setSent(true);
    ask(answersAsMessage(labels.join(", "), givenFor(fields, values), { yes: t("yes"), no: t("no") }));
  };
  /** An answer that needs something waits for it; the others leave at once. */
  const press = (label: string, needs: boolean) => {
    if (!ask || sent) return;
    const on = picked.includes(label);
    if (many || needs) {
      setValues({});
      if (!many) setOwn(null);
      setPicked(on ? picked.filter((p) => p !== label) : [...(many ? picked : []), label]);
    } else if (!asking) {
      setSent(true);
      setOwn(null);
      setPicked([label]);
      ask(label);
    }
  };
  return (
    <Frame title={question}>
      <div role="group" aria-label={question} className="view-choices">
        {advisedFirst(options).map(({ label, about, recommended, asks }, i) => {
          const on = picked.includes(label);
          return (
            <UnstyledButton
              key={i}
              aria-pressed={on}
              data-on={on || undefined}
              data-off={(sent && !on) || !ask || undefined}
              aria-disabled={sent || !ask || undefined}
              aria-expanded={asks ? on : undefined}
              onClick={() => press(label, !!asks)}
            >
              {many && <span className="markdown-box" data-on={on || undefined} aria-hidden="true" />}
              <span className="min-w-0">
                <span className="block text-sm font-medium">
                  <Line>{label}</Line>
                  {recommended && <Advised />}
                </span>
                {about && (
                  <span className="block text-xs text-muted">
                    <Line>{about}</Line>
                  </span>
                )}
              </span>
            </UnstyledButton>
          );
        })}
        {other && (
          <UnstyledButton
            aria-pressed={own !== null}
            data-on={own !== null || undefined}
            data-off={(sent && own === null) || !ask || undefined}
            aria-disabled={sent || !ask || undefined}
            onClick={() => {
              if (!ask || sent) return;
              if (!many) setPicked([]);
              setOwn(own === null ? "" : null);
            }}
          >
            {many && <span className="markdown-box" data-on={own !== null || undefined} aria-hidden="true" />}
            <span className="block text-sm font-medium">{t("other")}</span>
          </UnstyledButton>
        )}
      </div>
      <div ref={opened} className="scroll-mb-16">
        {opens && (
          <fieldset
            key={picked.join("\n")}
            disabled={sent}
            data-reason-shown
            className="m-0 mt-3 flex min-w-0 flex-col gap-4 border-0 p-0"
            onKeyDown={(e) => {
              if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
              if (!(e.target instanceof HTMLInputElement) || e.target.role === "combobox") return;
              e.preventDefault();
              send(all);
            }}
          >
            {fields.map((field, i) => (
              <Field
                key={i}
                field={field}
                autoFocus={i === 0}
                value={values[i]}
                onChange={(value) => setValues((v) => ({ ...v, [i]: value }))}
              />
            ))}
          </fieldset>
        )}
        {own !== null && (
          <TextInput
            className="mt-3"
            aria-label={t("otherAnswer")}
            placeholder={t("otherAnswer")}
            autoFocus
            maxLength={500}
            disabled={sent}
            data-reason-shown
            value={own}
            onChange={(e) => setOwn(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
              e.preventDefault();
              send(all);
            }}
          />
        )}
        {(many || own !== null || opens) && (
          <DisabledReason
            className="mt-3 inline-flex"
            reason={
              sent
                ? t("sent")
                : !ask
                  ? t("readOnly")
                  : all.length === 0
                    ? t(many ? "chooseOne" : "writeOne")
                    : missing
                      ? tc("fillRequired")
                      : null
            }
          >
            <Button
              size="sm"
              disabled={sent || !ask || all.length === 0 || missing}
              onClick={() => send(all)}
            >
              {sent ? t("sentShort") : t("send")}
            </Button>
          </DisabledReason>
        )}
      </div>
    </Frame>
  );
}

/** Questions to learn with: an answer is checked as soon as it is given. */
export function Quiz({ title, questions }: QuizView) {
  const t = useTranslations("views");
  const [given, setGiven] = useState<Record<number, number>>({});
  const right = questions.filter((q, i) => given[i] === q.answer).length;
  const answered = Object.keys(given).length;
  return (
    <Frame
      title={title ?? t("quiz")}
      actions={
        answered > 0 && (
          <>
            <span className="text-xs text-muted tabular-nums" aria-live="polite">
              {t("score", { right, total: questions.length })}
            </span>
            <Tooltip label={t("again")}>
              <ActionIcon variant="subtle" color="gray" aria-label={t("again")} onClick={() => setGiven({})}>
                <IconRestore size={16} aria-hidden="true" />
              </ActionIcon>
            </Tooltip>
          </>
        )
      }
    >
      <ol className="view-quiz">
        {questions.map((q, i) => {
          const done = given[i] !== undefined;
          return (
            <li key={i}>
              <p className="m-0 mb-2 text-sm font-medium">
                <Line>{q.question}</Line>
              </p>
              <div className="view-choices" role="group" aria-label={q.question}>
                {q.options.map((option, o) => {
                  const state = !done
                    ? undefined
                    : o === q.answer
                      ? "right"
                      : o === given[i]
                        ? "wrong"
                        : "other";
                  return (
                    <UnstyledButton
                      key={o}
                      aria-pressed={given[i] === o}
                      data-state={state}
                      onClick={() => !done && setGiven((g) => ({ ...g, [i]: o }))}
                    >
                      <span className="min-w-0 flex-1 text-sm">
                        <Line>{option}</Line>
                      </span>
                      {state === "right" && (
                        <IconCheck size={16} color="var(--ok)" role="img" aria-label={t("right")} />
                      )}
                      {state === "wrong" && (
                        <IconX size={16} color="var(--danger)" role="img" aria-label={t("wrong")} />
                      )}
                    </UnstyledButton>
                  );
                })}
              </div>
              {done && q.why && (
                <div className="mt-2">
                  <Prose muted>{q.why}</Prose>
                </div>
              )}
            </li>
          );
        })}
      </ol>
    </Frame>
  );
}

/** Things to tick; what is ticked stays so in this browser. */
export function Checklist({ title, items }: ChecklistView) {
  const t = useTranslations("views");
  const { id } = useAnswer();
  const key = `bragnan-ticked:${id}:${title ?? items[0]?.text ?? ""}`;
  const [done, setDone] = useState(() => items.map((i) => i.done === true));
  useEffect(() => {
    if (!id) return;
    try {
      const kept = JSON.parse(localStorage.getItem(key) ?? "null") as unknown;
      // eslint-disable-next-line react-hooks/set-state-in-effect -- kept by this browser, read once here
      if (Array.isArray(kept) && kept.length === items.length) setDone(kept.map(Boolean));
    } catch {
      // Nothing kept, or no storage: the list starts as it was written.
    }
  }, [id, key, items.length]);
  const tick = (at: number, on: boolean) => {
    const next = done.map((d, i) => (i === at ? on : d));
    setDone(next);
    try {
      if (id) localStorage.setItem(key, JSON.stringify(next));
    } catch {
      // No storage here: it stays ticked as long as the page is open.
    }
  };
  const count = done.filter(Boolean).length;
  return (
    <Frame
      title={title ?? t("checklist")}
      actions={
        <span className="text-xs text-muted tabular-nums">
          {t("score", { right: count, total: items.length })}
        </span>
      }
    >
      <Progress
        value={(count / items.length) * 100}
        size={4}
        radius="xl"
        mb="sm"
        aria-label={t("score", { right: count, total: items.length })}
      />
      <div className="flex flex-col gap-2">
        {items.map((item, i) => (
          <Checkbox
            key={i}
            checked={done[i] ?? false}
            onChange={(e) => tick(i, e.currentTarget.checked)}
            label={<Line>{item.text}</Line>}
            styles={{ label: done[i] ? { color: "var(--muted)", textDecoration: "line-through" } : {} }}
          />
        ))}
      </div>
    </Frame>
  );
}

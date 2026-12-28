import { useLayoutEffect, useState, type ReactNode } from "react";
import { Pressable, StyleSheet, Switch, View } from "react-native";
import Slider from "@react-native-community/slider";
import { useTranslations } from "use-intl";
import { mix, niceStep } from "@bragnan/client/chart";
import { namedValues } from "@bragnan/client/live";
import {
  advisedFirst,
  answersAsMessage,
  askedBy,
  type ChecklistView,
  type ChoicesView,
  type ControlInput,
  type ControlsView,
  fieldOptions,
  type FormField,
  type FormValue,
  type FormView,
  givenFor,
  IN_VIEW,
  lacking,
  type QuizView,
} from "@bragnan/client/views";
import { Button } from "../kit";
import { Pick, PickDate } from "../Pick";
import { useTheme } from "../theme";
import { useAnswer, useWrite } from "./context";
import { Bar } from "./figures";
import { Came, useSend } from "./live";
import { Act, Frame, Line, Prose, Small } from "./parts";
import { Text, TextInput } from "@/ui/Text";

/** Values people change: every formula of the answer follows, at once and here. */
export function Controls({ title, inputs }: ControlsView) {
  const t = useTranslations("views");
  const { scope, set } = useAnswer();
  // The slider of the phone keeps its own place: going back to the first values makes new ones.
  const [round, setRound] = useState(0);
  const start = () => inputs.forEach((input) => set(input.name, Number(input.value)));
  // Before anything is drawn: formulas have their values from the first picture.
  // eslint-disable-next-line react-hooks/exhaustive-deps -- once, with the values it was written with
  useLayoutEffect(start, []);
  const moved = inputs.some((i) => scope[i.name] !== undefined && scope[i.name] !== Number(i.value));
  return (
    <Frame
      title={title ?? t("tryValues")}
      actions={
        moved && (
          <Act
            label={t("reset")}
            onPress={() => {
              start();
              setRound(round + 1);
            }}
          />
        )
      }
    >
      {inputs.map((input) => (
        <Control
          key={`${input.name} ${round}`}
          input={input}
          value={scope[input.name] ?? Number(input.value)}
          onChange={(value) => set(input.name, value)}
        />
      ))}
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
  const theme = useTheme();
  const write = useWrite();
  const { label, unit, min = 0, step } = input;
  const max = Math.max(input.max ?? Math.max(100, Number(input.value) * 2), min);
  const [typed, setTyped] = useState(String(value));
  switch (input.type) {
    case "switch":
      return <Toggle label={label} on={value !== 0} onChange={(on) => onChange(+on)} />;
    case "select":
      return (
        <Asked label={label}>
          <Pick
            label={label}
            options={(input.options ?? []).map((o) => ({ value: String(o.value), label: o.label }))}
            chosen={[String(value)]}
            onChange={([v]) => onChange(Number(v))}
          />
        </Asked>
      );
    case "number":
      return (
        <Asked label={unit ? `${label} (${unit})` : label}>
          <Typed
            label={label}
            value={typed}
            keyboardType="numeric"
            onChange={(text) => {
              setTyped(text);
              const n = Number(text.replace(",", "."));
              if (text.trim() && Number.isFinite(n))
                onChange(Math.min(input.max ?? Infinity, Math.max(input.min ?? -Infinity, n)));
            }}
          />
        </Asked>
      );
    case "slider":
      return (
        <View>
          <View style={styles.between}>
            <Text style={[styles.label, { color: theme.text }]}>{label}</Text>
            <Text style={[styles.label, { color: theme.accent }]}>{write(value, { unit })}</Text>
          </View>
          <Slider
            accessibilityLabel={label}
            accessibilityValue={{ text: write(value, { unit }) }}
            style={styles.slider}
            value={Number(input.value)}
            minimumValue={min}
            maximumValue={max}
            step={step ?? niceStep(max - min)}
            onValueChange={onChange}
            minimumTrackTintColor={theme.accent}
            maximumTrackTintColor={theme.line}
            thumbTintColor={theme.accent}
          />
        </View>
      );
  }
}

function Toggle({
  label,
  hint,
  on,
  disabled,
  onChange,
}: {
  label: string;
  hint?: string;
  on: boolean;
  disabled?: boolean;
  onChange: (on: boolean) => void;
}) {
  const theme = useTheme();
  return (
    <View style={styles.between}>
      <View style={styles.grow}>
        <Text style={[styles.label, { color: theme.text }]}>{label}</Text>
        {hint && <Small>{hint}</Small>}
      </View>
      <Switch
        accessibilityLabel={label}
        value={on}
        disabled={disabled}
        onValueChange={onChange}
        trackColor={{ true: theme.accent, false: theme.line }}
      />
    </View>
  );
}

/** A question over what answers it. */
function Asked({
  label,
  hint,
  required,
  children,
}: {
  label: string;
  hint?: string;
  required?: boolean;
  children: ReactNode;
}) {
  const theme = useTheme();
  return (
    <View style={styles.asked}>
      <Text style={[styles.label, { color: theme.text }]}>
        {label}
        {required && <Text style={{ color: theme.danger }}> *</Text>}
      </Text>
      {hint && <Small>{hint}</Small>}
      {children}
    </View>
  );
}

function Typed({
  label,
  value,
  long = false,
  keyboardType,
  onChange,
}: {
  label: string;
  value: string;
  long?: boolean;
  keyboardType?: "numeric";
  onChange: (text: string) => void;
}) {
  const theme = useTheme();
  return (
    <TextInput
      accessibilityLabel={label}
      value={value}
      onChangeText={onChange}
      multiline={long}
      keyboardType={keyboardType}
      style={[styles.input, long && styles.long, { color: theme.text, borderColor: theme.line }]}
    />
  );
}

/** Questions; what is answered leaves as the next message, in words the person can read again. */
export function Form({ title, text, submit, actions, fields }: FormView) {
  const t = useTranslations("views");
  const { ask, asking } = useAnswer();
  const api = useSend();
  const [values, setValues] = useState<Record<number, FormValue>>({});
  const [sent, setSent] = useState(false);
  /** Changes with each new start: the fields forget what was typed. */
  const [round, setRound] = useState(0);
  const missing = lacking(fields, values);
  const buttons = actions ?? [{ label: submit ?? t("send"), call: undefined }];
  const send = async (i: number) => {
    const { label, call } = buttons[i]!;
    if (call) {
      if (await api.send({ label, api: call.api, action: i, values: namedValues(fields, values) }))
        setSent(true);
      return;
    }
    setSent(true);
    ask(answersAsMessage(title, givenFor(fields, values), { yes: t("yes"), no: t("no") }));
  };
  return (
    <Frame title={title}>
      {text && <Prose>{text}</Prose>}
      <View style={[styles.fields, sent && styles.pale]} pointerEvents={sent ? "none" : "auto"}>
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
      </View>
      <Came outcome={api.outcome} />
      {!sent ? (
        buttons.map(({ label, call }, i) => (
          <Button
            key={i}
            label={label}
            kind={i ? "plain" : "primary"}
            busy={!!call && api.sending}
            disabled={missing || (call ? api.off : asking)}
            onPress={() => void send(i)}
          />
        ))
      ) : api.outcome ? (
        <Button
          kind="plain"
          label={t("live.again")}
          onPress={() => {
            api.forget();
            setValues({});
            setSent(false);
            setRound(round + 1);
          }}
        />
      ) : (
        <Small>{t("sent")}</Small>
      )}
    </Frame>
  );
}

/** What the assistant advises says so. */
function Advised() {
  const t = useTranslations("views");
  const theme = useTheme();
  return <Text style={[styles.label, { color: theme.accent }]}>{t("recommended")}</Text>;
}

/** The options of a question, all in view or in a list to open, and one's own words when they are welcome. */
function Options({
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
  const picked = (Array.isArray(value) ? value : typeof value === "string" && value ? [value] : []).filter(
    known,
  );
  const [own, setOwn] = useState<string | null>(null);
  const give = (from: readonly string[], words: string | null) => {
    setOwn(words);
    const all = [...from, ...(words?.trim() ? [words.trim()] : [])];
    onChange(many ? all : (all[0] ?? ""));
  };
  return (
    <>
      {field.type !== "select" && options.length <= IN_VIEW ? (
        options.map(({ label, recommended }) => {
          const on = picked.includes(label);
          return (
            <Choice
              key={label}
              on={on}
              many={many}
              onPress={() =>
                many
                  ? give(on ? picked.filter((p) => p !== label) : [...picked, label], own)
                  : give([label], null)
              }
            >
              <Line style={styles.strong}>{label}</Line>
              {recommended && <Advised />}
            </Choice>
          );
        })
      ) : (
        <Pick
          many={many}
          label={field.label}
          options={options.map((o) => ({
            value: o.label,
            label: o.recommended ? `${o.label} (${t("recommended")})` : o.label,
          }))}
          chosen={picked}
          onChange={(v) => (many ? give(v, own) : give(v, null))}
        />
      )}
      {field.other && (
        <Choice
          on={own !== null}
          many={many}
          onPress={() => give(many ? picked : [], own === null ? "" : many ? null : own)}
        >
          <Line style={styles.strong}>{t("other")}</Line>
        </Choice>
      )}
      {own !== null && (
        <Typed label={t("otherAnswer")} value={own} onChange={(words) => give(many ? picked : [], words)} />
      )}
    </>
  );
}

function Field({
  field,
  value,
  onChange,
}: {
  field: FormField;
  value: FormValue | undefined;
  onChange: (value: FormValue) => void;
}) {
  const theme = useTheme();
  const { label, hint, required } = field;
  const text = typeof value === "string" ? value : "";
  if (field.type === "switch")
    return <Toggle label={label} hint={hint} on={value === true} onChange={onChange} />;
  return (
    <Asked label={label} hint={hint} required={required}>
      {field.type === "select" || field.type === "radio" || field.type === "many" ? (
        <Options field={field} value={value} onChange={onChange} />
      ) : field.type === "date" ? (
        <PickDate label={label} value={text} onChange={onChange} />
      ) : field.type === "rating" ? (
        <View style={styles.stars} accessibilityRole="radiogroup">
          {[1, 2, 3, 4, 5].map((n) => {
            const on = typeof value === "number" && n <= value;
            return (
              <Pressable
                key={n}
                accessibilityRole="radio"
                accessibilityLabel={`${label}: ${n}/5`}
                accessibilityState={{ checked: value === n }}
                onPress={() => onChange(n)}
                style={styles.star}
              >
                <Text style={[styles.starText, { color: on ? theme.warn : theme.muted }]}>
                  {on ? "★" : "☆"}
                </Text>
              </Pressable>
            );
          })}
        </View>
      ) : (
        <Typed
          label={label}
          long={field.type === "long"}
          keyboardType={field.type === "number" ? "numeric" : undefined}
          value={text}
          onChange={onChange}
        />
      )}
    </Asked>
  );
}

/** One question with answers to press. */
export function Choices({ question, many = false, options, other = false }: ChoicesView) {
  const t = useTranslations("views");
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
  const send = (labels: readonly string[]) => {
    if (asking || sent || labels.length === 0 || missing) return;
    setSent(true);
    ask(answersAsMessage(labels.join(", "), givenFor(fields, values), { yes: t("yes"), no: t("no") }));
  };
  /** An answer that needs something waits for it; the others leave at once. */
  const press = (label: string, needs: boolean) => {
    if (sent) return;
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
      {advisedFirst(options).map(({ label, about, recommended, asks }, i) => {
        const on = picked.includes(label);
        return (
          <Choice key={i} on={on} many={many} pale={sent && !on} onPress={() => press(label, !!asks)}>
            <Line style={styles.strong}>{label}</Line>
            {recommended && <Advised />}
            {about && <Small>{about}</Small>}
          </Choice>
        );
      })}
      {other && (
        <Choice
          on={own !== null}
          many={many}
          pale={sent && own === null}
          onPress={() => {
            if (sent) return;
            if (!many) setPicked([]);
            setOwn(own === null ? "" : null);
          }}
        >
          <Line style={styles.strong}>{t("other")}</Line>
        </Choice>
      )}
      {fields.length > 0 && !sent && (
        <View key={picked.join("\n")} style={styles.fields}>
          {fields.map((field, i) => (
            <Field
              key={i}
              field={field}
              value={values[i]}
              onChange={(value) => setValues((v) => ({ ...v, [i]: value }))}
            />
          ))}
        </View>
      )}
      {own !== null && !sent && <Typed label={t("otherAnswer")} value={own} onChange={setOwn} />}
      {sent ? (
        <Small>{t("sent")}</Small>
      ) : (
        (many || own !== null || fields.length > 0) && (
          <>
            {all.length === 0 && <Small>{t(many ? "chooseOne" : "writeOne")}</Small>}
            <Button
              label={t("send")}
              disabled={all.length === 0 || missing || asking}
              onPress={() => send(all)}
            />
          </>
        )
      )}
    </Frame>
  );
}

function Choice({
  on,
  many = false,
  pale = false,
  ink,
  sign,
  said,
  onPress,
  children,
}: {
  on: boolean;
  many?: boolean;
  pale?: boolean;
  /** Another colour than the accent, with the sign and the word that say the same. */
  ink?: string;
  sign?: string;
  said?: string;
  onPress: () => void;
  children: ReactNode;
}) {
  const theme = useTheme();
  const color = ink ?? (on ? theme.accent : undefined);
  const mark = sign ?? (many ? (on ? "☑" : "☐") : on ? "✓" : "");
  return (
    <Pressable
      accessibilityRole={many ? "checkbox" : "button"}
      accessibilityState={many ? { checked: on } : { selected: on }}
      onPress={onPress}
      style={[
        styles.choice,
        { borderColor: color ?? theme.line },
        color && { backgroundColor: mix(color, theme.surface, 0.1) },
        pale && styles.pale,
      ]}
    >
      <View style={styles.grow}>{children}</View>
      {mark !== "" && (
        <Text accessibilityLabel={said} style={[styles.strong, { color: color ?? theme.muted }]}>
          {mark}
        </Text>
      )}
    </Pressable>
  );
}

/** Questions to learn with: an answer is checked as soon as it is given. */
export function Quiz({ title, questions }: QuizView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const [given, setGiven] = useState<Record<number, number>>({});
  const right = questions.filter((q, i) => given[i] === q.answer).length;
  const answered = Object.keys(given).length > 0;
  return (
    <Frame
      title={title ?? t("quiz")}
      actions={
        answered && (
          <>
            <Text accessibilityLiveRegion="polite" style={{ color: theme.muted }}>
              {t("score", { right, total: questions.length })}
            </Text>
            <Act label={t("again")} onPress={() => setGiven({})} />
          </>
        )
      }
    >
      {questions.map((q, i) => {
        const done = given[i] !== undefined;
        return (
          <View key={i} style={styles.asked}>
            <Line style={styles.strong}>{`${i + 1}. ${q.question}`}</Line>
            {q.options.map((option, o) => {
              const good = done && o === q.answer;
              const bad = done && o === given[i] && !good;
              return (
                <Choice
                  key={o}
                  on={given[i] === o}
                  pale={done && !good && !bad}
                  ink={good ? theme.ok : bad ? theme.danger : undefined}
                  sign={good ? "✓" : bad ? "✗" : undefined}
                  said={good ? t("right") : bad ? t("wrong") : undefined}
                  onPress={() => !done && setGiven((g) => ({ ...g, [i]: o }))}
                >
                  <Line>{option}</Line>
                </Choice>
              );
            })}
            {done && q.why && <Prose muted>{q.why}</Prose>}
          </View>
        );
      })}
    </Frame>
  );
}

/** Things to tick, as long as the conversation is open here. */
export function Checklist({ title, items }: ChecklistView) {
  const t = useTranslations("views");
  const theme = useTheme();
  const [done, setDone] = useState(() => items.map((i) => i.done === true));
  const count = done.filter(Boolean).length;
  return (
    <Frame
      title={title ?? t("checklist")}
      actions={<Small>{t("score", { right: count, total: items.length })}</Small>}
    >
      <Bar part={count / items.length} color={theme.accent} />
      {items.map((item, i) => (
        <Pressable
          key={i}
          accessibilityRole="checkbox"
          accessibilityState={{ checked: done[i] }}
          onPress={() => setDone(done.map((d, n) => (n === i ? !d : d)))}
          style={styles.tick}
        >
          <Text style={[styles.box, { color: done[i] ? theme.accent : theme.muted }]}>
            {done[i] ? "☑" : "☐"}
          </Text>
          <Line style={[styles.grow, done[i] && [styles.struck, { color: theme.muted }]]}>{item.text}</Line>
        </Pressable>
      ))}
    </Frame>
  );
}

const styles = StyleSheet.create({
  strong: { fontSize: 15, fontWeight: "600" },
  label: { fontSize: 15, fontWeight: "500", flexShrink: 1 },
  grow: { flex: 1 },
  between: { flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: 12 },
  slider: { width: "100%", height: 40 },
  asked: { gap: 6 },
  input: { minHeight: 44, borderWidth: 1, borderRadius: 12, paddingHorizontal: 12, fontSize: 16 },
  long: { minHeight: 88, paddingVertical: 10, textAlignVertical: "top" },
  fields: { gap: 16 },
  pale: { opacity: 0.5 },
  stars: { flexDirection: "row" },
  star: { minWidth: 44, minHeight: 44, alignItems: "center", justifyContent: "center" },
  starText: { fontSize: 28 },
  choice: {
    minHeight: 46,
    flexDirection: "row",
    alignItems: "center",
    gap: 10,
    borderWidth: 1,
    borderRadius: 12,
    paddingHorizontal: 12,
    paddingVertical: 8,
  },
  tick: { minHeight: 40, flexDirection: "row", alignItems: "center", gap: 10 },
  box: { fontSize: 20 },
  struck: { textDecorationLine: "line-through" },
});

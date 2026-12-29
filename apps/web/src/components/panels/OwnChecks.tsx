"use client";

import { ActionIcon, Button, Switch, Textarea, TextInput, Tooltip } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconHandStop,
  IconInfoCircle,
  IconPencil,
  IconPlayerPlay,
  IconPlus,
  IconShieldCheck,
  IconTrash,
  IconWand,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { FormActions, FormModal } from "@/components/FormModal";
import { MultiSelect, Select } from "@/components/Select";
import {
  useAddOwnCheck,
  useChangeOwnCheck,
  useDeleteOwnCheck,
  useEnableOwnCheck,
  useOwnChecks,
  useTools,
  useTryOwnCheck,
  type OwnCheck,
} from "@/lib/api";
import { argsOf, CHECK_EXAMPLES, type CheckExample } from "@/lib/checks";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useToolOptions, useToolTitle } from "@/lib/tools";
import { GuideLink, WordBadge, Explained } from "../Explain";
import { Card, ListSkeleton, useNotify } from "./ui";

type Open = { check?: OwnCheck; example?: CheckExample };

/** My Bragnan → Permissions: the person's own checks (ADR-0212). */
export const MyChecks = () => <Checks instance={false} />;
/** Administration → Instance: those of everyone. */
export const SharedChecks = () => <Checks instance />;

/** Nothing where they are off for all: Administration, Features turns them on. */
function Checks({ instance }: { instance: boolean }) {
  const tips = useTranslations("tips");
  const t = useTranslations("ownChecks");
  const tc = useTranslations();
  const { data, isLoading, error, refetch } = useOwnChecks();
  const draftRequest = useUi((s) => s.draftRequest);
  const [open, setOpen] = useState<Open | null>(null);
  if (isLoading) return <ListSkeleton rows={2} />;
  if (data && !data.on) return null;
  const mine = data?.checks.filter((c) => c.instance === instance) ?? [];
  const given = instance ? [] : (data?.checks.filter((c) => c.instance && c.enabled) ?? []);
  const title = t(instance ? "sharedTitle" : "title");
  return (
    <>
      <Card
        id={instance ? "shared-checks" : "own-checks"}
        title={title}
        intro={instance ? `${t("intro")} ${t("sharedIntro")}` : t("intro")}
        actions={
          mine.length > 0 && (
            <Button size="xs" leftSection={<IconPlus size={14} />} onClick={() => setOpen({})}>
              {t("add")}
            </Button>
          )
        }
      >
        {error ? (
          <Alert color="red" variant="light">
            <div className="flex flex-wrap items-center gap-3">
              {errorMessage(error, tc)}
              <Button size="xs" variant="default" onClick={() => refetch()}>
                {tc("common.retry")}
              </Button>
            </div>
          </Alert>
        ) : mine.length === 0 ? (
          <Start onPick={(example) => setOpen({ example })} />
        ) : (
          <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={title}>
            {mine.map((c) => (
              <Row key={c.id} check={c} onEdit={() => setOpen({ check: c })} />
            ))}
          </ul>
        )}
        {given.length > 0 && <Given checks={given} />}
        <div className="flex flex-wrap items-center gap-3">
          <Explained info={tips("checks.ask")}>
            <Button
              size="xs"
              variant="default"
              leftSection={<IconWand size={14} aria-hidden="true" />}
              onClick={() => draftRequest(t("askRequest"))}
            >
              {t("ask")}
            </Button>
          </Explained>
          <GuideLink page="docs/guide/checks" />
        </div>
      </Card>
      <FormModal
        opened={open !== null}
        onClose={() => setOpen(null)}
        size="xl"
        title={open?.check ? t("editOf", { name: open.check.name }) : t("add")}
      >
        {open && (
          <CheckForm
            check={open.check}
            example={open.example}
            instance={instance}
            onDone={() => setOpen(null)}
          />
        )}
      </FormModal>
    </>
  );
}

/** Nothing yet: the ready ones, each one press away. */
function Start({ onPick }: { onPick: (example?: CheckExample) => void }) {
  const t = useTranslations("ownChecks");
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-sm font-medium">{t("start")}</p>
      <ul className="m-0 grid list-none gap-3 p-0 sm:grid-cols-2" aria-label={t("start")}>
        {CHECK_EXAMPLES.map((e) => (
          <li key={e.id} className="flex">
            <button
              type="button"
              className="flex w-full cursor-pointer flex-col gap-1 rounded-xl border border-line bg-surface p-3 text-start text-ink hover:border-accent"
              onClick={() => onPick(e)}
            >
              <span className="text-[13px] font-medium">{t(`examples.${e.id}.name`)}</span>
              <span className="text-xs text-muted">{t(`examples.${e.id}.about`)}</span>
            </button>
          </li>
        ))}
      </ul>
      <Button size="xs" variant="default" className="self-start" onClick={() => onPick()}>
        {t("blank")}
      </Button>
    </div>
  );
}

/** What it looks at and when, in one line. */
function useSays() {
  const t = useTranslations("ownChecks");
  const tools = useTools();
  const title = useToolTitle();
  return (c: OwnCheck) => {
    const names = c.tools.map((n) => title(n, tools.data?.tools.find((x) => x.name === n)?.title ?? n));
    const when = c.has_before && c.has_after ? "both" : c.has_after ? "after" : "before";
    return `${t(`runs.${when}`)} · ${names.length > 0 ? names.join(", ") : t("everyAction")}`;
  };
}

function Row({ check: c, onEdit }: { check: OwnCheck; onEdit: () => void }) {
  const t = useTranslations("ownChecks");
  const tc = useTranslations("common");
  const says = useSays();
  const notify = useNotify();
  const enable = useEnableOwnCheck();
  const remove = useDeleteOwnCheck();
  const problem = c.enabled ? c.problem : null;
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3" data-testid="own-check">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="m-0 text-sm font-medium [overflow-wrap:anywhere]">{c.name}</p>
          <p className="m-0 mt-0.5 text-xs text-muted">{says(c)}</p>
        </div>
        <WordBadge size="sm" variant="light" color={problem ? "red" : c.enabled ? "teal" : "gray"}>
          {t(problem ? "state.problem" : c.enabled ? "state.on" : "state.off")}
        </WordBadge>
      </div>
      {problem && (
        <Alert color="red" variant="light" title={t(`problem.${problem as "time" | "memory" | "error"}`)}>
          {t("problem.then")}
          {c.problem_said && <code className="mt-1 block text-xs">{c.problem_said}</code>}
        </Alert>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Switch
          size="sm"
          checked={c.enabled}
          disabled={enable.isPending}
          label={t("use")}
          aria-label={t("useOf", { name: c.name })}
          onChange={(e) =>
            enable.mutate({ id: c.id, enabled: e.currentTarget.checked }, { onError: notify.error })
          }
        />
        <span className="ms-auto flex gap-1">
          <Tooltip label={t("editOf", { name: c.name })}>
            <ActionIcon
              variant="subtle"
              color="gray"
              aria-label={t("editOf", { name: c.name })}
              onClick={onEdit}
            >
              <IconPencil size={16} />
            </ActionIcon>
          </Tooltip>
          <Tooltip label={t("removeOf", { name: c.name })}>
            <ActionIcon
              variant="subtle"
              color="red"
              aria-label={t("removeOf", { name: c.name })}
              loading={remove.isPending}
              onClick={async () => {
                const asked = {
                  title: t("removeOf", { name: c.name }),
                  message: t("removeSure"),
                  confirmLabel: tc("delete"),
                  danger: true,
                };
                if (await confirmAction(asked)) remove.mutate(c.id, { onError: notify.error });
              }}
            >
              <IconTrash size={16} />
            </ActionIcon>
          </Tooltip>
        </span>
      </div>
    </li>
  );
}

/** Those of the instance, for people who do not change them: their names and what they look at. */
function Given({ checks }: { checks: readonly OwnCheck[] }) {
  const t = useTranslations("ownChecks");
  const says = useSays();
  return (
    <div>
      <p className="m-0 text-sm font-medium">{t("given")}</p>
      <p className="m-0 mt-0.5 text-xs text-muted">{t("givenIntro")}</p>
      <ul className="m-0 mt-2 list-none divide-y divide-line p-0" aria-label={t("given")}>
        {checks.map((c) => (
          <li key={c.id} className="py-2">
            <p className="m-0 text-sm [overflow-wrap:anywhere]">{c.name}</p>
            <p className="m-0 text-xs text-muted">{says(c)}</p>
          </li>
        ))}
      </ul>
    </div>
  );
}

function CheckForm({
  check,
  example: from,
  instance,
  onDone,
}: {
  check?: OwnCheck;
  example?: CheckExample;
  instance: boolean;
  onDone: () => void;
}) {
  const t = useTranslations("ownChecks");
  const tc = useTranslations();
  const notify = useNotify();
  const add = useAddOwnCheck();
  const change = useChangeOwnCheck();
  const saving = check ? change : add;
  const list = useTools().data?.tools ?? [];
  const [example, setExample] = useState<string | null>(from?.id ?? null);
  const [name, setName] = useState(check?.name ?? (from ? t(`examples.${from.id}.name`) : ""));
  const [tools, setTools] = useState<string[]>([...(check?.tools ?? from?.tools ?? [])]);
  const [code, setCode] = useState(check?.code ?? from?.code ?? "");
  const options = useToolOptions(list, tools);
  const errors = fieldErrors(saving.error, tc);
  const chosen = CHECK_EXAMPLES.find((e) => e.id === example);

  const start = (id: string | null) => {
    setExample(id);
    const e = CHECK_EXAMPLES.find((x) => x.id === id);
    if (!e) return;
    setName(t(`examples.${e.id}.name`));
    setTools([...e.tools]);
    setCode(e.code);
  };
  const save = (event: React.FormEvent) => {
    event.preventDefault();
    const body = { name, code, tools, enabled: check?.enabled ?? true, instance };
    const done = {
      onSuccess: () => {
        notify.saved();
        onDone();
      },
      onError: (e: unknown) => {
        if (Object.keys(fieldErrors(e, tc)).length === 0) notify.error(e);
      },
    };
    if (check) change.mutate({ id: check.id, body }, done);
    else add.mutate(body, done);
  };

  return (
    <form className="flex flex-col gap-4" onSubmit={save}>
      {!check && (
        <Select
          label={t("from")}
          placeholder={t("blank")}
          clearable
          data={CHECK_EXAMPLES.map((e) => ({
            value: e.id,
            label: t(`examples.${e.id}.name`),
            hint: t(`examples.${e.id}.about`),
          }))}
          value={example}
          onChange={start}
        />
      )}
      <TextInput
        label={t("name")}
        description={t("nameHint")}
        required
        maxLength={80}
        value={name}
        error={errors.name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <MultiSelect
        label={t("tools")}
        description={t("toolsHint")}
        placeholder={tools.length === 0 ? t("everyAction") : undefined}
        data={options}
        value={tools}
        error={errors.tools}
        onChange={setTools}
      />
      <Textarea
        label={t("program")}
        description={t("programHint")}
        required
        autosize
        minRows={8}
        maxRows={20}
        maxLength={20_000}
        spellCheck={false}
        dir="ltr"
        classNames={{ input: "font-mono text-[13px]" }}
        placeholder={'function before(action) {\n  if (action.tool === "mail_send") return ask();\n}'}
        value={code}
        error={errors.code}
        onChange={(e) => setCode(e.currentTarget.value)}
      />
      <Trial key={example ?? "none"} code={code} tools={tools} example={chosen} options={options} />
      <FormActions onCancel={onDone}>
        <Button type="submit" loading={saving.isPending}>
          {tc("common.save")}
        </Button>
      </FormActions>
    </form>
  );
}

/** The program on an action that is only imagined. */
function Trial({
  code,
  tools,
  example,
  options,
}: {
  code: string;
  tools: readonly string[];
  example?: CheckExample;
  options: ReturnType<typeof useToolOptions>;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("ownChecks.trial");
  const tc = useTranslations();
  const trial = useTryOwnCheck();
  const [tool, setTool] = useState<string | null>(example?.trial.tool ?? tools[0] ?? null);
  const [args, setArgs] = useState(example ? JSON.stringify(example.trial.args, null, 2) : "{}");
  const [result, setResult] = useState(example?.trial.result ?? "");
  const read = argsOf(args);
  const after = /\bafter\b/.test(code);
  return (
    <fieldset className="m-0 flex flex-col gap-3 rounded-xl border border-line p-3">
      <legend className="px-1 text-sm font-medium">{t("title")}</legend>
      <p className="m-0 text-xs text-muted">{t("about")}</p>
      <Select label={t("tool")} data={options} value={tool} onChange={setTool} />
      <Textarea
        label={t("args")}
        description={t("argsHint")}
        autosize
        minRows={2}
        maxRows={8}
        spellCheck={false}
        dir="ltr"
        classNames={{ input: "font-mono text-[13px]" }}
        value={args}
        error={read ? undefined : t("argsWrong")}
        onChange={(e) => setArgs(e.currentTarget.value)}
      />
      {after && (
        <Textarea
          label={t("result")}
          autosize
          minRows={2}
          maxRows={8}
          maxLength={16_000}
          value={result}
          onChange={(e) => setResult(e.currentTarget.value)}
        />
      )}
      <Explained info={tips("checks.try")}>
        <Button
          className="self-start"
          size="xs"
          variant="default"
          leftSection={<IconPlayerPlay size={14} aria-hidden="true" />}
          disabled={!tool || !read || !code.trim()}
          data-reason-shown
          loading={trial.isPending}
          onClick={() =>
            tool && read && trial.mutate({ code, tool, args: read as Record<string, never>, result })
          }
        >
          {t("run")}
        </Button>
      </Explained>
      <div aria-live="polite" data-testid="check-tried">
        {trial.error ? (
          <Alert color="red" variant="light">
            {errorMessage(trial.error, tc)}
          </Alert>
        ) : (
          trial.data && <Outcome tried={trial.data} />
        )}
      </div>
    </fieldset>
  );
}

const LOOK = {
  pass: { color: "teal", icon: IconShieldCheck },
  ask: { color: "yellow", icon: IconInfoCircle },
  refuse: { color: "red", icon: IconHandStop },
} as const;

function Outcome({ tried }: { tried: NonNullable<ReturnType<typeof useTryOwnCheck>["data"]> }) {
  const t = useTranslations("ownChecks.trial");
  const verdict = tried.verdict as keyof typeof LOOK | null | undefined;
  const look = verdict && LOOK[verdict];
  return (
    <div className="flex flex-col gap-2">
      {tried.problem ? (
        <Alert color="red" variant="light" title={t("fails")}>
          <code className="block text-xs [overflow-wrap:anywhere]">{tried.problem.said}</code>
        </Alert>
      ) : (
        look && (
          <Alert
            color={look.color}
            variant="light"
            title={t(verdict)}
            icon={<look.icon size={18} aria-hidden="true" />}
          >
            {tried.why}
          </Alert>
        )
      )}
      {!tried.problem && tried.has_after && (
        <div>
          <p className="m-0 text-xs text-muted">{t("changed")}</p>
          <pre className="m-0 mt-1 whitespace-pre-wrap rounded-lg bg-surface p-2 text-xs [overflow-wrap:anywhere]">
            {tried.result || t("empty")}
          </pre>
        </div>
      )}
      {tried.logs.length > 0 && (
        <div>
          <p className="m-0 text-xs text-muted">{t("logs")}</p>
          <pre className="m-0 mt-1 whitespace-pre-wrap rounded-lg bg-surface p-2 text-xs [overflow-wrap:anywhere]">
            {tried.logs.join("\n")}
          </pre>
        </div>
      )}
    </div>
  );
}

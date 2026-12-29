"use client";

import { Button, CopyButton, NumberInput, Pagination, Progress, Textarea, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconArrowLeft,
  IconCheck,
  IconCopy,
  IconDownload,
  IconPencil,
  IconPlayerStop,
  IconPlus,
  IconSearch,
  IconSend,
} from "@tabler/icons-react";
import { useFormatter, useTranslations } from "next-intl";
import { type ReactNode, useState } from "react";
import { confirmAction } from "@/components/Confirm";
import { DisabledReason, InfoBadge, SubmitButton, Explained } from "@/components/Explain";
import { FormActions, FormModal } from "@/components/FormModal";
import { Select } from "@/components/Select";
import { useCan } from "@/lib/access";
import {
  type TeachingDetail,
  type TeachingExample,
  type TeachingService,
  useAddTeachingExample,
  useChangeTeachingExample,
  useDeleteTeaching,
  useRenameTeaching,
  useSendTeaching,
  useStopTeaching,
  useTeaching,
  useTeachings,
  useWriteMoreExamples,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { asLines, dollars, EXAMPLES, isBusy, LIMIT_USD, searched, TEXT_LENGTH } from "@/lib/teaching";
import { useSure } from "@/lib/useSure";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";
import { DeleteCard, RenameCard } from "./OneCards";
import { TeachingState } from "./Teachings";

const PER_PAGE = 10;

/** One small model taught a task: its examples to read, where they are sent, and the result. */
export function TeachingDetails({ id, onBack }: { id: string; onBack: () => void }) {
  const t = useTranslations("training");
  const tc = useTranslations();
  const one = useTeaching(id);
  return (
    <div className="flex flex-col gap-4">
      <Button
        variant="subtle"
        size="compact-sm"
        className="self-start"
        leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
        onClick={onBack}
      >
        {t("all")}
      </Button>
      {one.isPending ? (
        <PanelSkeleton />
      ) : one.isError ? (
        <Alert color="red">{errorMessage(one.error, tc)}</Alert>
      ) : (
        <Details key={id} teaching={one.data} onDeleted={onBack} />
      )}
    </div>
  );
}

function useDollars() {
  const format = useFormatter();
  return (micros: number) => format.number(dollars(micros), { style: "currency", currency: "USD" });
}

function Details({ teaching: x, onDeleted }: { teaching: TeachingDetail; onDeleted: () => void }) {
  const t = useTranslations("teaching");
  const notify = useNotify();
  const money = useDollars();
  const sure = useSure();
  const stop = useStopTeaching();
  const rename = useRenameTeaching();
  const remove = useDeleteTeaching();
  const busy = isBusy(x);
  return (
    <>
      <Card
        id="teaching-one"
        title={x.name}
        actions={
          <>
            <TeachingState teaching={x} />
            {busy && (
              <Button
                size="compact-sm"
                variant="default"
                loading={stop.isPending}
                leftSection={<IconPlayerStop size={14} aria-hidden="true" />}
                onClick={() =>
                  void sure("training", { name: x.name }, () => stop.mutate(x.id, { onError: notify.error }))
                }
              >
                {t("stop")}
              </Button>
            )}
          </>
        }
      >
        <div>
          <p className="m-0 text-xs font-medium">{t("task")}</p>
          <p className="m-0 mt-1 whitespace-pre-wrap text-sm [overflow-wrap:anywhere]">{x.task}</p>
        </div>
        {busy && (
          <div role="status">
            <Progress
              animated
              value={
                x.status === "writing"
                  ? Math.max(4, (100 * x.examples) / x.wanted)
                  : Math.max(4, x.progress ?? 100)
              }
              aria-hidden="true"
            />
            <p className="m-0 mt-2 text-xs text-muted">
              {x.status === "writing"
                ? t("written", { done: x.examples, count: x.wanted })
                : t(`statusInfo.${x.status}`)}{" "}
              {t("leave")}
            </p>
          </div>
        )}
        {x.error && (
          <Alert color={x.status === "failed" ? "red" : "yellow"} title={t(`status.${x.status}`)}>
            <div className="flex flex-col gap-1 text-xs">
              <span>{t.has(`reasons.${x.error}`) ? t(`reasons.${x.error}`) : t("reasons.refused")}</span>
              {x.error_detail && (
                <span className="text-muted [overflow-wrap:anywhere]">
                  {t("said", { words: x.error_detail })}
                </span>
              )}
            </div>
          </Alert>
        )}
        {x.price_micros != null && (
          <p className="m-0 text-xs text-muted">
            {t("price", { price: money(x.price_micros) })}{" "}
            {x.limit_micros != null && t("yourLimit", { limit: money(x.limit_micros) })}
          </p>
        )}
      </Card>

      {x.status === "ready" && x.model && <Result teaching={x} model={x.model} />}
      <Examples teaching={x} />
      {!busy && x.status !== "ready" && x.examples > 0 && <Sending teaching={x} />}
      <RenameCard
        id="teaching-rename"
        name={x.name}
        loading={rename.isPending}
        onRename={(name, then) => rename.mutate({ id: x.id, name }, then)}
      />
      <DeleteCard
        id="teaching-delete"
        title={t("delete.title")}
        intro={t("delete.intro")}
        confirm={t("delete.confirm", { name: x.name })}
        label={t("delete.do")}
        reason={busy ? t("delete.wait") : null}
        loading={remove.isPending}
        onDelete={(then) => remove.mutate(x.id, { ...then, onSuccess: onDeleted })}
      />
    </>
  );
}

/** What was made, and how to use it. */
function Result({ teaching: x, model }: { teaching: TeachingDetail; model: string }) {
  const t = useTranslations("teaching");
  return (
    <Card id="teaching-result" title={t("result.title")} intro={t(`result.${x.service ?? "together"}`)}>
      <Copied label={t("result.model")} text={model} />
      <Copied label={t("result.instructions")} text={x.task} />
      <p className="m-0 text-xs text-muted">{t("result.instructionsHelp")}</p>
    </Card>
  );
}

function Copied({ label, text }: { label: string; text: string }) {
  const tc = useTranslations("common");
  return (
    <div>
      <p className="m-0 text-xs font-medium">{label}</p>
      <div className="mt-1 flex items-start gap-2 rounded-xl border border-line px-3 py-2">
        <code className="min-w-0 flex-1 whitespace-pre-wrap text-xs [overflow-wrap:anywhere]">{text}</code>
        <CopyButton value={text}>
          {({ copied, copy }) => (
            <Button
              size="compact-xs"
              variant="default"
              aria-label={`${copied ? tc("copied") : tc("copy")}: ${label}`}
              leftSection={
                copied ? (
                  <IconCheck size={13} aria-hidden="true" />
                ) : (
                  <IconCopy size={13} aria-hidden="true" />
                )
              }
              onClick={copy}
            >
              {copied ? tc("copied") : tc("copy")}
            </Button>
          )}
        </CopyButton>
      </div>
    </div>
  );
}

function Examples({ teaching: x }: { teaching: TeachingDetail }) {
  const tips = useTranslations("tips");
  const t = useTranslations("teaching");
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(1);
  const [editing, setEditing] = useState<TeachingExample | "new" | null>(null);
  const [more, setMore] = useState(false);
  const busy = isBusy(x);
  const found = searched(x.list, search);
  const pages = Math.max(1, Math.ceil(found.length / PER_PAGE));
  const at = Math.min(page, pages);
  const shown = found.slice((at - 1) * PER_PAGE, at * PER_PAGE);
  const full = x.examples >= EXAMPLES.max;
  const off = busy ? t("examples.wait") : full ? t("examples.full") : null;

  const download = () => {
    const url = URL.createObjectURL(new Blob([asLines(x.task, x.list)], { type: "application/jsonl" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = `${x.name.replace(/[/\\]/g, "-")}.jsonl`;
    a.click();
    URL.revokeObjectURL(url);
  };

  return (
    <Card
      id="teaching-examples"
      title={t("examples.title")}
      intro={t("examples.intro")}
      actions={
        <>
          {x.status !== "ready" && (
            <>
              <DisabledReason reason={off}>
                <Button
                  size="compact-sm"
                  variant="default"
                  disabled={off !== null}
                  leftSection={<IconPlus size={14} aria-hidden="true" />}
                  onClick={() => setEditing("new")}
                >
                  {t("examples.add")}
                </Button>
              </DisabledReason>
              <DisabledReason info={tips("example.more")} reason={off}>
                <Button
                  size="compact-sm"
                  variant="default"
                  disabled={off !== null}
                  leftSection={<IconPencil size={14} aria-hidden="true" />}
                  onClick={() => setMore(true)}
                >
                  {t("examples.more")}
                </Button>
              </DisabledReason>
            </>
          )}
          {x.kept > 0 && (
            <Button
              size="compact-sm"
              variant="default"
              leftSection={<IconDownload size={14} aria-hidden="true" />}
              onClick={download}
            >
              {t("examples.download")}
            </Button>
          )}
        </>
      }
    >
      {x.teacher && (
        <p className="m-0 text-xs text-muted">
          {t("teacher", { model: x.teacher })} {t("teacherTerms")}
        </p>
      )}
      {x.list.length > PER_PAGE && (
        <TextInput
          aria-label={t("examples.search")}
          placeholder={t("examples.search")}
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          value={search}
          onChange={(e) => {
            setSearch(e.currentTarget.value);
            setPage(1);
          }}
        />
      )}
      {shown.length === 0 ? (
        <Empty>{search.trim() ? t("examples.notFound") : t("examples.none")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("examples.title")}>
          {shown.map((e) => (
            <Row
              key={e.id}
              teaching={x}
              example={e}
              fixed={busy || x.status === "ready"}
              onEdit={() => setEditing(e)}
            />
          ))}
        </ul>
      )}
      {pages > 1 && (
        <Pagination size="sm" total={pages} value={at} onChange={setPage} aria-label={t("examples.pages")} />
      )}
      <FormModal
        opened={editing !== null}
        onClose={() => setEditing(null)}
        title={editing === "new" ? t("examples.add") : t("examples.edit")}
      >
        {editing !== null && (
          <ExampleForm
            teaching={x}
            example={editing === "new" ? null : editing}
            onClose={() => setEditing(null)}
          />
        )}
      </FormModal>
      <FormModal opened={more} onClose={() => setMore(false)} title={t("examples.more")}>
        {more && <MoreForm teaching={x} onClose={() => setMore(false)} />}
      </FormModal>
    </Card>
  );
}

function Said({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <p className="m-0 text-xs text-muted">{label}</p>
      <p className="m-0 whitespace-pre-wrap text-sm [overflow-wrap:anywhere]">{children}</p>
    </div>
  );
}

function Row({
  teaching: x,
  example: e,
  fixed,
  onEdit,
}: {
  teaching: TeachingDetail;
  example: TeachingExample;
  fixed: boolean;
  onEdit: () => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("teaching");
  const notify = useNotify();
  const change = useChangeTeachingExample();
  return (
    <li
      className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2"
      style={e.kept ? undefined : { opacity: 0.65 }}
    >
      <Said label={t("examples.question")}>{e.question}</Said>
      <Said label={t("examples.answer")}>{e.answer}</Said>
      <div className="flex flex-wrap items-center gap-2">
        {!e.kept && (
          <InfoBadge color="gray" variant="light" info={t("examples.leftOutInfo")}>
            {t("examples.leftOut")}
          </InfoBadge>
        )}
        {e.source === "person" && (
          <InfoBadge color="gray" variant="light" info={t("examples.yoursInfo")}>
            {t("examples.yours")}
          </InfoBadge>
        )}
        {!fixed && (
          <>
            <Button size="compact-xs" variant="default" onClick={onEdit}>
              {t("examples.correct")}
            </Button>
            <Explained info={tips(e.kept ? "example.leaveOut" : "example.takeBack")}>
              <Button
                size="compact-xs"
                variant="default"
                loading={change.isPending}
                onClick={() =>
                  change.mutate({ id: x.id, example: e.id, kept: !e.kept }, { onError: notify.error })
                }
              >
                {e.kept ? t("examples.leaveOut") : t("examples.takeBack")}
              </Button>
            </Explained>
          </>
        )}
      </div>
    </li>
  );
}

function ExampleForm({
  teaching: x,
  example,
  onClose,
}: {
  teaching: TeachingDetail;
  example: TeachingExample | null;
  onClose: () => void;
}) {
  const t = useTranslations("teaching");
  const tc = useTranslations();
  const add = useAddTeachingExample();
  const change = useChangeTeachingExample();
  const [question, setQuestion] = useState(example?.question ?? "");
  const [answer, setAnswer] = useState(example?.answer ?? "");
  const error = add.error ?? change.error;
  const fields = error ? fieldErrors(error, tc) : {};
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        const texts = { id: x.id, question: question.trim(), answer: answer.trim() };
        if (example) change.mutate({ ...texts, example: example.id }, { onSuccess: onClose });
        else add.mutate(texts, { onSuccess: onClose });
      }}
    >
      <Textarea
        required
        autosize
        minRows={3}
        maxRows={12}
        maxLength={TEXT_LENGTH}
        label={t("examples.question")}
        description={t("examples.questionHelp")}
        value={question}
        error={fields.question ? t("examples.taken") : undefined}
        onChange={(e) => setQuestion(e.currentTarget.value)}
      />
      <Textarea
        required
        autosize
        minRows={4}
        maxRows={16}
        maxLength={TEXT_LENGTH}
        label={t("examples.answer")}
        description={t("examples.answerHelp")}
        value={answer}
        onChange={(e) => setAnswer(e.currentTarget.value)}
      />
      {error && !fields.question && <Alert color="red">{errorMessage(error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton
          loading={add.isPending || change.isPending}
          disabled={!question.trim() || !answer.trim()}
          reason={t("examples.needsBoth")}
        >
          {tc("common.save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function MoreForm({ teaching: x, onClose }: { teaching: TeachingDetail; onClose: () => void }) {
  const t = useTranslations("teaching");
  const tc = useTranslations();
  const write = useWriteMoreExamples();
  const room = EXAMPLES.max - x.examples;
  const [count, setCount] = useState<number | string>(Math.min(20, room));
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        write.mutate({ id: x.id, examples: Number(count) }, { onSuccess: onClose });
      }}
    >
      <NumberInput
        label={t("examples.moreCount")}
        description={t("examples.moreHelp")}
        min={1}
        max={room}
        allowDecimal={false}
        value={count}
        onChange={setCount}
      />
      {write.isError && <Alert color="red">{errorMessage(write.error, tc)}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton loading={write.isPending} disabled={!Number(count)} reason={t("examples.needsCount")}>
          {t("examples.moreDo")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Where the examples go: nothing leaves before this form is sent and confirmed. */
function Sending({ teaching: x }: { teaching: TeachingDetail }) {
  const t = useTranslations("teaching");
  const all = useTeachings();
  const services = all.data?.services ?? [];
  if (all.isPending) return null;
  return (
    <Card id="teaching-send" title={t("send.title")} intro={t("send.intro")}>
      {services.length === 0 ? (
        <Empty>{t("send.none")}</Empty>
      ) : (
        <SendForm teaching={x} services={services} />
      )}
    </Card>
  );
}

function SendForm({ teaching: x, services }: { teaching: TeachingDetail; services: TeachingService[] }) {
  const t = useTranslations("teaching");
  const tc = useTranslations();
  const money = useDollars();
  const allowed = useCan("own_models");
  const send = useSendTeaching();
  const [chosen, setService] = useState<string | null>(x.service ?? null);
  const service = services.find((s) => s.id === chosen) ?? services[0]!;
  const [given, setBase] = useState<string | null>(x.base_model ?? null);
  const base =
    given && (service.any_base || service.bases.some((b) => b.id === given))
      ? given
      : (service.bases[0]?.id ?? null);
  const [limit, setLimit] = useState<number | string>(
    x.limit_micros != null ? dollars(x.limit_micros) : LIMIT_USD.usual,
  );
  const billed = service.left_micros != null;
  const missing = !allowed
    ? tc("errors.forbidden")
    : x.kept < EXAMPLES.min
      ? t("send.needsExamples", { count: x.kept })
      : !base
        ? t("send.needsBase")
        : billed && !(Number(limit) >= LIMIT_USD.min)
          ? t("send.needsLimit")
          : null;
  const name = t(`services.${service.id}.name`);

  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={async (e) => {
        e.preventDefault();
        if (!base) return;
        const sure = await confirmAction({
          message: billed
            ? t("send.confirmBilled", {
                count: x.kept,
                service: name,
                limit: money(Number(limit) * 1_000_000),
              })
            : t("send.confirm", { count: x.kept, service: name }),
          confirmLabel: t("send.do"),
        });
        if (sure)
          send.mutate({
            id: x.id,
            service: service.id,
            base_model: base,
            limit_usd: billed ? Number(limit) : null,
          });
      }}
    >
      <Select
        required
        allowDeselect={false}
        label={t("send.service")}
        description={t(`services.${service.id}.about`)}
        data={services.map((s) => ({ value: s.id, label: t(`services.${s.id}.name`) }))}
        value={service.id}
        onChange={setService}
      />
      <Select
        required
        allowDeselect={false}
        creatable={service.any_base}
        label={t("send.base")}
        description={service.any_base ? t("send.baseAny") : t("send.baseHelp")}
        data={service.bases.map((b) => ({ value: b.id, label: b.name, hint: b.id }))}
        value={base}
        onChange={setBase}
      />
      {billed && (
        <NumberInput
          required
          label={t("send.limit")}
          description={t("send.limitHelp", { left: money(service.left_micros ?? 0) })}
          min={LIMIT_USD.min}
          max={LIMIT_USD.max}
          allowDecimal={false}
          prefix="$"
          value={limit}
          onChange={setLimit}
        />
      )}
      <Alert color="yellow" title={t("send.untriedTitle")}>
        <span className="text-xs">{t("send.untried")}</span>
      </Alert>
      {send.isError && (
        <Alert color="red">
          {Object.values(fieldErrors(send.error, tc))[0] ?? errorMessage(send.error, tc)}
        </Alert>
      )}
      <div className="self-start">
        <SubmitButton
          loading={send.isPending}
          disabled={missing !== null}
          reason={missing ?? undefined}
          leftSection={<IconSend size={14} aria-hidden="true" />}
        >
          {t("send.do")}
        </SubmitButton>
      </div>
    </form>
  );
}

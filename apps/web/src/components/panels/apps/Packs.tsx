"use client";

import { Accordion, Button, Checkbox, FileButton, Switch, TextInput, Textarea } from "@mantine/core";
import { Alert } from "@/components/Alert";
import {
  IconArrowLeft,
  IconBriefcase,
  IconBulb,
  IconCode,
  IconHome,
  IconPackage,
  IconPencil,
  IconPlug,
  IconPlus,
  IconQuote,
  IconRepeat,
  IconSchool,
  IconTargetArrow,
  IconUpload,
  type Icon,
} from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { useState, type ReactNode } from "react";
import { opens } from "@/lib/access";
import {
  useAddPack,
  useMakePack,
  useMe,
  usePackParts,
  usePacks,
  useReadPack,
  useRemovePack,
  type PackFile,
  type PackItem,
  type PackView,
} from "@/lib/api";
import { confirmAction } from "@/lib/confirm";
import { errorMessage, fieldErrors } from "@/lib/errors";
import type { Option } from "@/lib/options";
import { useSkillText } from "@/lib/skills";
import { usePanelRoute, useUi } from "@/lib/store";
import { DisabledReason, InfoBadge, SubmitButton, Explained } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { MultiSelect } from "../../Select";
import { describeTrigger } from "../automations/describe";
import { Card, Empty, PanelSkeleton, useNotify } from "../ui";

/** The packs that come with Bragnan, each with its sign. */
const ICONS: Record<string, Icon> = {
  everyday: IconHome,
  freelancer: IconBriefcase,
  "job-search": IconTargetArrow,
  student: IconSchool,
  creator: IconPencil,
  developer: IconCode,
};

const KINDS = ["skill", "automation", "connection", "instruction"] as const;
type Kind = (typeof KINDS)[number];
const KIND_ICONS: Record<Kind, Icon> = {
  skill: IconBulb,
  automation: IconRepeat,
  connection: IconPlug,
  instruction: IconQuote,
};

/** A file read on this computer, with what the server found in it. */
type Read = { file: PackFile; view: PackView };

/** Skills → Packs (ADR-0211): skills, automations, connections and instructions that go together. */
export function Packs({ views }: { views: ReactNode }) {
  const tips = useTranslations("tips");
  const t = useTranslations("packs");
  const tc = useTranslations();
  const { entry } = usePanelRoute("skills");
  const go = useUi((s) => s.go);
  const role = useMe().data?.role;
  const openSettings = useUi((s) => s.openSettings);
  const list = usePacks();
  const read = useReadPack();
  const [file, setFile] = useState<Read | null>(null);
  const [making, setMaking] = useState(false);
  const [wrong, setWrong] = useState<string | null>(null);
  const open = (id?: string) => go({ panel: "skills", view: "packs", entry: id });

  if (list.error) return <Alert color="red">{errorMessage(list.error, tc)}</Alert>;
  if (!list.data) return <PanelSkeleton rows={3} />;
  const off = !list.data.on;

  const choose = async (chosen: File | null) => {
    if (!chosen) return;
    setWrong(null);
    let body: PackFile;
    try {
      body = JSON.parse(await chosen.text()) as PackFile;
    } catch {
      setWrong(tc("errors.fields.not_a_pack"));
      return;
    }
    read.mutate(body, {
      onSuccess: (view) => setFile({ file: body, view }),
      onError: (e) => setWrong(Object.values(fieldErrors(e, tc))[0] ?? errorMessage(e, tc)),
    });
  };

  if (file)
    return (
      <PackPage
        key="file"
        pack={file.view}
        file={file.file}
        onBack={() => setFile(null)}
        onAdded={(view) => {
          setFile(null);
          open(view.id ?? undefined);
        }}
      />
    );
  const current = list.data.packs.find((p) => p.id === entry);
  if (entry && current)
    return <PackPage key={current.id} pack={current} off={off} onBack={() => open()} onAdded={() => {}} />;

  return (
    <div className="flex flex-col gap-4">
      {views}
      {off && (
        <Alert color="yellow">
          <div className="flex flex-col items-start gap-2">
            {t(opens(role, "features") ? "off" : "offForYou")}
            {opens(role, "features") && (
              <Button size="xs" variant="default" onClick={() => openSettings("features")}>
                {t("turnOn")}
              </Button>
            )}
          </div>
        </Alert>
      )}
      <Card
        id="packs"
        title={t("title")}
        intro={t("intro")}
        actions={
          <>
            <FileButton accept=".json,application/json" onChange={(f) => void choose(f)}>
              {(props) => (
                <DisabledReason info={tips("pack.fromFile")} reason={off ? t("offShort") : null}>
                  <Button
                    {...props}
                    variant="default"
                    size="compact-sm"
                    disabled={off}
                    loading={read.isPending}
                    leftSection={<IconUpload size={14} aria-hidden="true" />}
                  >
                    {t("fromFile")}
                  </Button>
                </DisabledReason>
              )}
            </FileButton>
            <DisabledReason reason={off ? t("offShort") : null}>
              <Button
                size="compact-sm"
                disabled={off}
                leftSection={<IconPlus size={14} aria-hidden="true" />}
                onClick={() => setMaking(true)}
              >
                {t("make.open")}
              </Button>
            </DisabledReason>
          </>
        }
      >
        {wrong && (
          <Alert
            color="red"
            withCloseButton
            closeButtonLabel={tc("common.close")}
            onClose={() => setWrong(null)}
          >
            {wrong}
          </Alert>
        )}
        {!list.data.packs.length ? (
          <Empty>{t("empty")}</Empty>
        ) : (
          <ul
            className="m-0 grid list-none grid-cols-1 gap-3 p-0 sm:grid-cols-2 lg:grid-cols-3"
            aria-label={t("title")}
          >
            {list.data.packs.map((p) => (
              <PackCard key={p.id} pack={p} onOpen={() => open(p.id ?? undefined)} />
            ))}
          </ul>
        )}
      </Card>
      <FormModal opened={making} onClose={() => setMaking(false)} title={t("make.title")} size="lg">
        <MakePack onClose={() => setMaking(false)} />
      </FormModal>
    </div>
  );
}

function PackIcon({ pack, size = 44 }: { pack: PackView; size?: number }) {
  const Sign = (pack.source === "bragnan" && ICONS[pack.id ?? ""]) || IconPackage;
  return (
    <span
      className="grid shrink-0 place-items-center rounded-xl border border-line bg-surface text-accent"
      style={{ width: size, height: size }}
    >
      <Sign size={size * 0.5} stroke={1.5} aria-hidden="true" />
    </span>
  );
}

function AddedBadge({ pack }: { pack: PackView }) {
  const t = useTranslations("packs");
  if (!pack.added_id) return null;
  return (
    <InfoBadge info={t("addedInfo")} size="xs" variant="light" color="green">
      {t("added")}
    </InfoBadge>
  );
}

function PackCard({ pack, onOpen }: { pack: PackView; onOpen: () => void }) {
  const t = useTranslations("packs");
  const counts = KINDS.map((kind) => ({
    kind,
    count: pack.items.filter((i) => i.kind === kind).length,
  })).filter((c) => c.count > 0);
  return (
    <li className="flex min-w-0" data-testid="pack">
      <button
        type="button"
        onClick={onOpen}
        className="flex w-full min-w-0 cursor-pointer flex-col gap-3 rounded-2xl border border-line bg-bg p-4 text-start text-inherit transition-colors hover:border-accent/50"
      >
        <span className="flex w-full items-start gap-3">
          <PackIcon pack={pack} />
          <span className="min-w-0 flex-1 self-center break-words text-[15px] font-semibold">
            {pack.name}
          </span>
          <AddedBadge pack={pack} />
        </span>
        <span className="text-sm text-muted">{pack.about}</span>
        <span className="mt-auto flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted">
          {counts.map(({ kind, count }) => {
            const Sign = KIND_ICONS[kind];
            return (
              <span key={kind} className="flex items-center gap-1">
                <Sign size={14} aria-hidden="true" />
                {t(`count.${kind}`, { count })}
              </span>
            );
          })}
        </span>
      </button>
    </li>
  );
}

/** Everything a pack holds, what to take of it, and what became of it. */
function PackPage({
  pack,
  file,
  off = false,
  onBack,
  onAdded,
}: {
  pack: PackView;
  /** Not added yet: what the person chose on their computer. */
  file?: PackFile;
  off?: boolean;
  onBack: () => void;
  onAdded: (pack: PackView) => void;
}) {
  const tips = useTranslations("tips");
  const t = useTranslations("packs");
  const notify = useNotify();
  const ask = useUi((s) => s.draftRequest);
  const add = useAddPack();
  const remove = useRemovePack();
  // What was left out of a pack that is here already was left out on purpose.
  const [chosen, setChosen] = useState<string[]>(
    pack.added_id ? [] : pack.items.filter((i) => i.usual).map((i) => i.key),
  );
  const [start, setStart] = useState(false);
  const left = pack.items.filter((i) => i.state === "new");
  const taken = left.filter((i) => chosen.includes(i.key));
  const ours = pack.source === "bragnan";

  const submit = () =>
    add.mutate(
      {
        ...(file ? { file } : { pack: pack.id }),
        items: taken.map((i) => i.key),
        start: start && ours,
      },
      {
        onSuccess: (view) => {
          setChosen([]);
          notify.saved(t("isAdded", { name: view.name }));
          onAdded(view);
        },
        onError: notify.error,
      },
    );

  const takeAway = async () => {
    if (!pack.added_id) return;
    if (
      !(await confirmAction({ message: t("removeConfirm", { name: pack.name }), confirmLabel: t("remove") }))
    )
      return;
    remove.mutate(pack.added_id, {
      onSuccess: (r) => {
        notify.saved(
          r.kept.length ? t("removedKept", { count: r.removed, kept: r.kept.join(", ") }) : t("removed"),
        );
        onBack();
      },
      onError: notify.error,
    });
  };

  return (
    <div className="flex flex-col gap-4">
      <div>
        <Button
          variant="subtle"
          size="compact-sm"
          leftSection={<IconArrowLeft size={14} aria-hidden="true" />}
          onClick={onBack}
        >
          {t("back")}
        </Button>
      </div>
      <div className="flex items-start gap-3">
        <PackIcon pack={pack} size={56} />
        <div className="min-w-0 flex-1">
          <h3 className="m-0 break-words text-lg font-semibold">{pack.name}</h3>
          <p className="m-0 mt-1 text-sm text-muted">{pack.about}</p>
          {!ours && (
            <p className="m-0 mt-1 text-xs text-muted">
              {pack.author
                ? t("madeBy", { author: pack.author, version: pack.version })
                : t("madeByNobody", { version: pack.version })}
            </p>
          )}
        </div>
        <AddedBadge pack={pack} />
      </div>
      {!ours && left.length > 0 && (
        <Alert color="yellow" title={t("strangerTitle")}>
          {t("stranger")}
        </Alert>
      )}
      {pack.added_id && !file && (
        <Alert color="green" title={t("nextTitle")}>
          <div className="flex flex-col items-start gap-2">
            {t("next")}
            <Explained info={tips("pack.ask")}>
              <Button size="xs" onClick={() => ask(t("firstMessage", { name: pack.name }))}>
                {t("nextAsk")}
              </Button>
            </Explained>
          </div>
        </Alert>
      )}
      <Checkbox.Group value={chosen} onChange={setChosen} aria-label={t("what")}>
        <div className="flex flex-col gap-4">
          {KINDS.map((kind) => {
            const items = pack.items.filter((i) => i.kind === kind);
            if (!items.length) return null;
            return (
              <Card
                key={kind}
                id={`pack-${kind}`}
                title={t(`kinds.${kind}.title`)}
                intro={t(ours ? `kinds.${kind}.intro` : `kinds.${kind}.introFile`)}
              >
                <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t(`kinds.${kind}.title`)}>
                  {items.map((i) => (
                    <PackRow key={i.key} item={i} off={off} />
                  ))}
                </ul>
                {kind === "automation" && ours && taken.some((i) => i.kind === "automation") && (
                  <Switch
                    color="accent"
                    checked={start}
                    label={t("start")}
                    description={t("startHint")}
                    onChange={(e) => setStart(e.currentTarget.checked)}
                  />
                )}
              </Card>
            );
          })}
        </div>
      </Checkbox.Group>
      <div className="flex flex-wrap justify-end gap-2">
        {pack.added_id && !file && (
          <Explained info={tips("pack.remove")}>
            <Button variant="default" color="red" loading={remove.isPending} onClick={() => void takeAway()}>
              {t("remove")}
            </Button>
          </Explained>
        )}
        {left.length > 0 && (
          <DisabledReason reason={off ? t("offShort") : taken.length ? null : t("chooseFirst")}>
            <Button disabled={off || !taken.length} loading={add.isPending} onClick={submit}>
              {t("add", { count: taken.length })}
            </Button>
          </DisabledReason>
        )}
      </div>
    </div>
  );
}

const STATES = { there: "gray", role: "yellow", unknown: "yellow" } as const;

function PackRow({ item: i, off }: { item: PackItem; off: boolean }) {
  const t = useTranslations("packs");
  const ta = useTranslations("automations");
  const text = useSkillText();
  const connect = useUi((s) => s.connectServer);
  const skill = i.shipped
    ? text({
        name: i.name,
        description: i.about,
        shipped: { name: i.name, edited: false, update: false, retired: false },
      })
    : null;
  const name = skill?.title ?? i.name;
  const about = skill?.description ?? i.about;
  const when =
    i.automation &&
    describeTrigger(
      {
        trigger: i.automation.trigger,
        schedule: i.automation.schedule ?? null,
        schedule_kind: i.automation.schedule_kind ?? null,
        event_kind: i.automation.event_kind ?? null,
        event_filter: (i.automation.event_filter ?? {}) as Record<string, never>,
        follows: null,
      },
      ta as Parameters<typeof describeTrigger>[1],
    );
  const words = (
    <span className="flex min-w-0 flex-col gap-1">
      {name && <span className="break-words text-sm font-medium">{name}</span>}
      {when && <span className="text-xs text-accent">{when}</span>}
      {about && (
        <span className={`whitespace-pre-line break-words ${name ? "text-xs text-muted" : "text-sm"}`}>
          {about}
        </span>
      )}
      {i.address && <span className="break-all font-mono text-xs text-muted">{i.address}</span>}
    </span>
  );
  return (
    <li className="flex flex-col gap-2 rounded-xl border border-line bg-surface px-3 py-3">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          {i.state === "new" ? (
            // Why is said at the top of the page, and on the button that adds.
            <Checkbox value={i.key} label={words} disabled={off} data-reason-shown />
          ) : (
            words
          )}
        </div>
        {i.state in STATES && (
          <InfoBadge
            info={t(i.brought ? "states.broughtInfo" : `states.${i.state as keyof typeof STATES}Info`)}
            size="xs"
            variant="light"
            color={i.brought ? "green" : STATES[i.state as keyof typeof STATES]}
          >
            {t(i.brought ? "states.brought" : `states.${i.state as keyof typeof STATES}`)}
          </InfoBadge>
        )}
      </div>
      {i.state === "by_hand" && i.address && (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="min-w-0 flex-[1_1_220px] text-xs text-muted">{t("byHand")}</span>
          <Button
            size="compact-sm"
            variant="default"
            aria-label={`${t("connect")} · ${i.name}`}
            onClick={() => connect({ name: i.name, url: i.address! })}
          >
            {t("connect")}
          </Button>
        </div>
      )}
      {i.text && (
        <Accordion variant="contained">
          <Accordion.Item value="text">
            <Accordion.Control>
              <span className="text-xs">{t("wholeSkill")}</span>
            </Accordion.Control>
            <Accordion.Panel>
              <pre className="m-0 whitespace-pre-wrap break-words font-mono text-xs">{i.text}</pre>
              {!!i.files?.length && (
                <p className="m-0 mt-2 text-xs text-muted">{t("files", { files: i.files.join(", ") })}</p>
              )}
            </Accordion.Panel>
          </Accordion.Item>
        </Accordion>
      )}
    </li>
  );
}

/** A pack made from what the person has: a file they keep, and give to whom they like. */
function MakePack({ onClose }: { onClose: () => void }) {
  const t = useTranslations("packs.make");
  const tk = useTranslations("packs.kinds");
  const tc = useTranslations();
  const text = useSkillText();
  const notify = useNotify();
  const parts = usePackParts();
  const make = useMakePack();
  const [name, setName] = useState("");
  const [about, setAbout] = useState("");
  const [author, setAuthor] = useState("");
  const [items, setItems] = useState<string[]>([]);
  const errs = fieldErrors(make.error, tc);
  const what = errs.items ?? errs.skills ?? errs.automations ?? errs.connections ?? errs.instructions;

  if (parts.error) return <Alert color="red">{errorMessage(parts.error, tc)}</Alert>;
  if (!parts.data) return <PanelSkeleton rows={3} />;
  const data = KINDS.map((kind) => {
    const Sign = KIND_ICONS[kind];
    return {
      group: tk(`${kind}.title`),
      items: parts.data
        .filter((p) => p.kind === kind)
        .map((p): Option => {
          const said = p.shipped
            ? text({
                name: p.shipped,
                description: p.about,
                shipped: { name: p.shipped, edited: false, update: false, retired: false },
              })
            : { title: p.name || p.about, description: p.name ? p.about : "" };
          return {
            value: p.key,
            label: said.title,
            hint: p.refused ? t(`refused.${p.refused}`) : said.description,
            disabled: !!p.refused,
            icon: <Sign size={16} aria-hidden="true" />,
          };
        }),
    };
  }).filter((g) => g.items.length > 0);

  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        make.mutate(
          { name, about, author, version: "", items },
          {
            onSuccess: (pack) => {
              save(pack);
              notify.saved(t("made"));
              onClose();
            },
            onError: (err) => {
              if (!(err instanceof ApiError) || !err.fields.length) notify.error(err);
            },
          },
        );
      }}
    >
      <p className="m-0 text-sm text-muted">{t("intro")}</p>
      <TextInput
        label={t("name")}
        required
        maxLength={80}
        value={name}
        error={errs.name}
        onChange={(e) => setName(e.currentTarget.value)}
      />
      <Textarea
        label={t("about")}
        description={t("aboutHint")}
        autosize
        minRows={2}
        maxLength={600}
        value={about}
        error={errs.about}
        onChange={(e) => setAbout(e.currentTarget.value)}
      />
      <TextInput
        label={t("author")}
        description={t("authorHint")}
        maxLength={80}
        value={author}
        error={errs.author}
        onChange={(e) => setAuthor(e.currentTarget.value)}
      />
      <MultiSelect
        label={t("items")}
        description={t("itemsHint")}
        placeholder={t("itemsPick")}
        required
        data={data}
        value={items}
        error={what}
        onChange={setItems}
        nothingFoundMessage={t("nothing")}
      />
      <Alert color="blue">{t("readFirst")}</Alert>
      <FormActions onCancel={onClose}>
        <SubmitButton disabled={!name.trim() || !items.length} loading={make.isPending}>
          {t("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function save(pack: PackFile): void {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(
    new Blob([`${JSON.stringify(pack, null, 2)}\n`], { type: "application/json" }),
  );
  link.download = `${pack.id}.json`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
}

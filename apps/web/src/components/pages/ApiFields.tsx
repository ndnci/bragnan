"use client";

import { Button, Loader, TextInput } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconPlugConnected, IconWorldDownload } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { isAsking } from "@bragnan/client/asking";
import { inUnits, withOwn } from "@bragnan/client/live";
import { partsOf, READ_EVERY, trailOf, type ValueKind } from "@bragnan/client/values";
import { useApiConnections, useApiOperations } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { useUi } from "@/lib/store";
import { useTryValue } from "@/lib/values";
import { DisabledReason } from "../Explain";
import { Notice } from "../Notice";
import { Select } from "../Select";
import { ApiProblem } from "./Reading";

/** What is read in an API (`Source::Api`, ADR-0289). */
export interface ApiSource {
  connection_id?: string;
  path?: string;
  pointer?: string;
  every?: number;
}

const HOUR = 60;
/** A list needs a value for what is the whole answer, whose pointer is empty. */
const WHOLE = "whole";

/** The addresses an API documents, to start from. Nothing for one that documents none: its address is typed. */
function Documented({ api, onPick }: { api: string; onPick: (path: string) => void }) {
  const t = useTranslations("pages.data.api");
  const [search, setSearch] = useState("");
  const [q] = useDebouncedValue(search.trim(), 250);
  const found = useApiOperations(api, q, "GET");
  const { data } = found;
  const paths = new Map((data?.operations ?? []).flatMap((o) => (o.path ? [[o.path, o.summary]] : [])));
  if (!search && !q && paths.size === 0) return null;
  return (
    <Select
      label={t("documented")}
      description={t("documentedAbout")}
      placeholder={t("documentedChoose")}
      nothingFoundMessage={t("documentedNone")}
      value={null}
      data={[...paths].map(([path, summary]) => ({ value: path, label: path, hint: summary }))}
      searchValue={search}
      onSearchChange={setSearch}
      searching={search.trim() !== q || isAsking(found)}
      onChange={(path) => path && onPick(path)}
    />
  );
}

/** Which API, which address, and which part of what it answers: chosen in the answer itself, once it was tried. */
export function ApiFields({
  source,
  kind,
  choices,
  errors,
  onChange,
}: {
  source: ApiSource;
  kind: ValueKind;
  choices: readonly string[];
  errors: Record<string, string>;
  onChange: (source: ApiSource) => void;
}) {
  const t = useTranslations("pages.data.api");
  const tl = useTranslations("views.live");
  const tips = useTranslations("tips.pages");
  const tc = useTranslations();
  const openSettings = useUi((s) => s.openSettings);
  const connections = useApiConnections();
  // Only those that answer to an address: GraphQL has none.
  const usable = (connections.data ?? []).filter((c) => c.setup && c.setup.kind !== "graphql");
  const chosen = usable.find((c) => c.id === source.connection_id);
  const tried = useTryValue();
  const path = source.path?.trim() ?? "";
  const { answer, problem } = tried.data ?? {};
  const parts = answer === undefined || answer === null ? null : partsOf(answer, kind, choices);
  const say = (trail: readonly string[]) => (trail.length > 0 ? trail.join(" › ") : t("whole"));
  // The one that was chosen before stays in the list, whether or not the address was tried again.
  const listed = (parts ?? []).map((p) => ({
    value: p.pointer || WHOLE,
    label: say(p.trail),
    hint: String(p.value),
  }));
  const kept = source.pointer === undefined ? null : source.pointer || WHOLE;
  if (kept !== null && !listed.some((p) => p.value === kept))
    listed.unshift({ value: kept, label: say(trailOf(source.pointer ?? "")), hint: "" });
  const move = (next: ApiSource) => {
    tried.reset();
    onChange(next);
  };
  const lacks = !chosen ? t("whichChoose") : !path.startsWith("/") ? t("pathAbout") : null;
  return (
    <>
      <Select
        label={t("which")}
        placeholder={t("whichChoose")}
        nothingFoundMessage={connections.isPending ? <Loader size="xs" /> : t("none")}
        required
        allowDeselect={false}
        value={source.connection_id ?? null}
        error={errors.connection_id}
        data={usable.map((c) => ({
          value: c.id,
          label: c.name,
          hint: c.setup?.base_url,
          disabled: !c.enabled,
        }))}
        actions={[
          {
            label: t("connect"),
            icon: <IconPlugConnected size={16} aria-hidden="true" />,
            run: () => openSettings("apis"),
          },
        ]}
        onChange={(connection_id) => move({ every: source.every, connection_id: connection_id ?? undefined })}
      />
      {chosen && <Documented key={chosen.id} api={chosen.id} onPick={(p) => move({ ...source, path: p })} />}
      <TextInput
        label={t("path")}
        description={t("pathAbout")}
        required
        dir="ltr"
        maxLength={2000}
        value={source.path ?? ""}
        error={errors.path}
        onChange={(e) => move({ ...source, path: e.currentTarget.value })}
      />
      <DisabledReason reason={lacks} info={tips("dataTry")} className="self-start">
        <Button
          variant="light"
          disabled={lacks !== null}
          loading={tried.isPending}
          leftSection={<IconWorldDownload size={16} aria-hidden="true" />}
          onClick={() => chosen && tried.mutate({ connection_id: chosen.id, path })}
        >
          {t("try")}
        </Button>
      </DisabledReason>
      {tried.isError && <Notice role="alert">{errorMessage(tried.error, tc)}</Notice>}
      {problem && (
        <Notice role="alert">
          <ApiProblem code={problem} api={chosen?.name} />
        </Notice>
      )}
      {parts?.length === 0 && (
        <Notice tone="warn" role="status">
          {t("partNone")}
        </Notice>
      )}
      {listed.length > 0 && (
        <Select
          label={t("part")}
          description={t("partAbout")}
          placeholder={t("partChoose")}
          required
          allowDeselect={false}
          value={kept}
          error={errors.pointer}
          data={listed}
          onChange={(p) => p !== null && onChange({ ...source, pointer: p === WHOLE ? "" : p })}
        />
      )}
      <Select
        label={t("every")}
        description={t("everyAbout")}
        allowDeselect={false}
        value={String(source.every ?? HOUR)}
        error={errors.every}
        data={withOwn(READ_EVERY, source.every ?? HOUR).map((minutes) => {
          const { unit, n } = inUnits(minutes * 60);
          return { value: String(minutes), label: tl(unit, { n }) };
        })}
        onChange={(minutes) => minutes && onChange({ ...source, every: Number(minutes) })}
      />
    </>
  );
}

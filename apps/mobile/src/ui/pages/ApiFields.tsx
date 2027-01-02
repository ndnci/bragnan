/** Data that is read in an API (ADR-0289): which one, which address, which part of what it answers, and how fresh it is. */
import { StyleSheet, View } from "react-native";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useTranslations } from "use-intl";
import { useState } from "react";
import { isAsking } from "@bragnan/client/asking";
import { inUnits, withOwn } from "@bragnan/client/live";
import { fold } from "@bragnan/client/table";
import { partsOf, READ_EVERY, trailOf, type ValueKind } from "@bragnan/client/values";
import { unwrap } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useReadValue, useTryValue, type PageValue } from "@/values";
import { Button, Field, Label, Note, Notice } from "../kit";
import { Pick, PickFound } from "../Pick";
import { Refused } from "./data";

export interface ApiSource {
  connection_id?: string;
  path?: string;
  pointer?: string;
  every?: number;
}

const HOUR = 60;
/** A list needs a value for what is the whole answer, whose pointer is empty. */
const WHOLE = "whole";

export function useConnections(enabled = true) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["apis", instance?.id],
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/apis")),
  });
}

/** The addresses an API documents, to start from. Nothing for one that documents none: its address is typed. */
function Documented({ connection, onPick }: { connection: string; onPick: (path: string) => void }) {
  const t = useTranslations("shared.pages.data.api");
  const api = useApi();
  const { instance } = useApp();
  const [q, setQ] = useState("");
  const found = useQuery({
    queryKey: ["apis", instance?.id, connection, "operations", q],
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/apis/{id}/operations", {
          params: { path: { id: connection }, query: { method: "GET", ...(q && { q }) } },
        }),
      ),
    placeholderData: (previous) => previous,
  });
  const { data } = found;
  const paths = new Map((data?.operations ?? []).flatMap((o) => (o.path ? [[o.path, o.summary]] : [])));
  if (!q && paths.size === 0) return null;
  return (
    <View style={styles.field}>
      <Label>{t("documented")}</Label>
      <PickFound
        label={t("documented")}
        value=""
        nothing={t("documentedNone")}
        searching={isAsking(found)}
        options={[...paths].map(([path, summary]) => ({ value: path, label: path, note: summary }))}
        onSearch={setQ}
        onPick={onPick}
      />
      <Note>{t("documentedAbout")}</Note>
    </View>
  );
}

export function ApiFields({
  source,
  kind,
  choices,
  onChange,
}: {
  source: ApiSource;
  kind: ValueKind;
  choices: readonly string[];
  onChange: (source: ApiSource) => void;
}) {
  const t = useTranslations("shared.pages.data.api");
  const tl = useTranslations("views.live");
  const connections = useConnections();
  const [search, setSearch] = useState("");
  // Only those that answer to an address: GraphQL has none.
  const usable = (connections.data ?? []).filter((c) => c.setup && c.setup.kind !== "graphql");
  const chosen = usable.find((c) => c.id === source.connection_id);
  const tried = useTryValue();
  const path = source.path?.trim() ?? "";
  const { answer, problem } = tried.data ?? {};
  const parts = answer === undefined || answer === null ? null : partsOf(answer, kind, choices);
  const say = (trail: readonly string[]) => (trail.length > 0 ? trail.join(" › ") : t("whole"));
  const kept = source.pointer === undefined ? null : source.pointer || WHOLE;
  const listed = (parts ?? []).map((p) => ({
    value: p.pointer || WHOLE,
    label: say(p.trail),
    note: String(p.value),
  }));
  const words = fold(search);
  const move = (next: ApiSource) => {
    tried.reset();
    onChange(next);
  };
  return (
    <>
      <View style={styles.field}>
        <Label>{t("which")}</Label>
        <Pick
          label={t("which")}
          options={usable.map((c) => ({ value: c.id, label: c.name, note: c.setup?.base_url }))}
          chosen={source.connection_id ? [source.connection_id] : []}
          onChange={([connection_id]) => move({ every: source.every, connection_id })}
        />
        {connections.data && usable.length === 0 && <Note>{t("none")}</Note>}
      </View>
      {chosen && (
        <Documented key={chosen.id} connection={chosen.id} onPick={(p) => move({ ...source, path: p })} />
      )}
      <View style={styles.field}>
        <Field
          label={t("path")}
          value={source.path ?? ""}
          maxLength={2000}
          autoCapitalize="none"
          autoCorrect={false}
          onChangeText={(said) => move({ ...source, path: said })}
        />
        <Note>{t("pathAbout")}</Note>
        <Button
          kind="light"
          label={t("try")}
          disabled={!chosen || !path.startsWith("/")}
          busy={tried.isPending}
          onPress={() => chosen && tried.mutate({ connection_id: chosen.id, path })}
        />
        <Refused error={tried.error} />
        {problem && (
          <Notice>
            <ApiProblem code={problem} api={chosen?.name} />
          </Notice>
        )}
        {parts?.length === 0 && <Notice>{t("partNone")}</Notice>}
      </View>
      {(listed.length > 0 || kept !== null) && (
        <View style={styles.field}>
          <Label>{t("part")}</Label>
          <PickFound
            label={t("part")}
            value={kept === null ? "" : say(trailOf(source.pointer ?? ""))}
            nothing={t("partNone")}
            options={listed.filter((p) => fold(`${p.label} ${p.note}`).includes(words))}
            onSearch={setSearch}
            onPick={(p) => onChange({ ...source, pointer: p === WHOLE ? "" : p })}
          />
          <Note>{t("partAbout")}</Note>
        </View>
      )}
      <View style={styles.field}>
        <Label>{t("every")}</Label>
        <Pick
          label={t("every")}
          options={withOwn(READ_EVERY, source.every ?? HOUR).map((minutes) => {
            const { unit, n } = inUnits(minutes * 60);
            return { value: String(minutes), label: tl(unit, { n }) };
          })}
          chosen={[String(source.every ?? HOUR)]}
          onChange={([minutes]) => minutes && onChange({ ...source, every: Number(minutes) })}
        />
        <Note>{t("everyAbout")}</Note>
      </View>
    </>
  );
}

type LiveProblem = Parameters<ReturnType<typeof useTranslations<"views.live">>>[0] & `problems.${string}`;

/** Why nothing was read, in words. */
export function useApiProblem() {
  const t = useTranslations("shared.pages.data.api");
  const tl = useTranslations("views.live");
  return (code: string, api?: string): string => {
    const name = api ?? t("yourApi");
    if (code === "ask") return t("ask");
    if (code === "nothing_there") return t("nothingThere", { api: name });
    const key = `problems.${code}` as LiveProblem;
    return tl.has(key) ? tl(key, { api: name }) : t("old");
  };
}

const ApiProblem = ({ code, api }: { code: string; api?: string }) => useApiProblem()(code, api);

/** How fresh it is, and why it is not when it could not be read; its owner can ask for it at once. */
export function ReadingOf({ value, always }: { value: PageValue; always?: boolean }) {
  const t = useTranslations("shared.pages.data.api");
  const format = useFormatter();
  const own = value.access === "own";
  const source = value.source as { from: string; connection_id?: string } | null | undefined;
  const connections = useConnections(own && source?.from === "api").data;
  const read = useReadValue();
  const { reading } = value;
  if (!reading) return null;
  const { read_at, problem } = reading;
  const when = read_at
    ? t("read", { when: format.relativeTime(new Date(read_at), Date.now()) })
    : problem
      ? null
      : t("never");
  return (
    <View style={styles.field}>
      {problem && (
        <Notice>
          {own ? (
            <ApiProblem code={problem} api={connections?.find((c) => c.id === source?.connection_id)?.name} />
          ) : (
            t("old")
          )}
          {own && !reading.next_at && problem !== "ask" ? ` ${t("stopped")}` : ""}
        </Notice>
      )}
      {when && <Note>{when}</Note>}
      {own && (always || problem) && (
        <Button
          small
          kind="light"
          label={t("now")}
          busy={read.isPending}
          onPress={() => read.mutate({ id: value.id, pressed: true })}
        />
      )}
      <Refused error={read.error} />
    </View>
  );
}

const styles = StyleSheet.create({ field: { gap: 6 } });

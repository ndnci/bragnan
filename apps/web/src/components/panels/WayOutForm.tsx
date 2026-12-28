"use client";

import {
  Anchor,
  Button,
  Checkbox,
  FileButton,
  PasswordInput,
  SegmentedControl,
  Switch,
  Textarea,
  TextInput,
} from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconExternalLink, IconFileImport } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { FormActions } from "@/components/FormModal";
import { Select } from "@/components/Select";
import { useAddWayOut, useUpdateWayOut, type WayOut } from "@/lib/api";
import { fieldErrors } from "@/lib/errors";
import type { OptionGroup } from "@/lib/options";
import {
  namesSites,
  readProxy,
  ruleOf,
  rulesOf,
  serviceOf,
  waysOutDaily,
  waysOutFirst,
  waysOutServices,
  waysOutUses,
  type WayOutService,
} from "@bragnan/client/waysOut";
import { useNotify } from "./ui";
import { CostBadge, TunnelsMissing, usable, useServiceName, WayMark } from "./WaysOutSettings";

const RULES = ["refused", "sites", "always"] as const;
/** The largest file the server takes. */
const MAX_FILE = 8 * 1024;

/** Adds a way out, or changes one; it is checked once it is saved. */
export function WayOutForm({
  way,
  service: first,
  instance,
  tunnels,
  onCancel,
  onSaved,
}: {
  way?: WayOut;
  service?: string;
  instance: boolean;
  tunnels: boolean;
  onCancel: () => void;
  onSaved: (way: WayOut) => void;
}) {
  const t = useTranslations("waysOut");
  const tc = useTranslations();
  const notify = useNotify();
  const nameOf = useServiceName();
  const add = useAddWayOut();
  const update = useUpdateWayOut();
  const [service, setService] = useState<string | null>(way?.service ?? first ?? null);
  const [label, setLabel] = useState(way?.label ?? "");
  const [picked, setKind] = useState<WayOut["kind"] | null>(way?.kind ?? null);
  const [host, setHost] = useState(way?.host ?? "");
  const [port, setPort] = useState(way?.port ? String(way.port) : "");
  const [username, setUsername] = useState(way?.username ?? "");
  const [secret, setSecret] = useState("");
  const [uses, setUses] = useState<WayOut["uses"]>(way?.uses ?? waysOutFirst);
  const [rule, setRule] = useState<WayOut["rule"]>(way?.rule ?? "refused");
  const [own, setOwn] = useState<WayOut["own_rules"]>(way?.own_rules ?? {});
  const [perUse, setPerUse] = useState(!!way && Object.keys(way.own_rules).length > 0);
  const [onFailure, setOnFailure] = useState<WayOut["on_failure"]>(way?.on_failure ?? "stop");
  const [sites, setSites] = useState(way?.sites.join("\n") ?? "");
  const s = service ? serviceOf(service) : undefined;
  const kind = s ? (picked && s.kinds.includes(picked) ? picked : s.kinds[0]!) : null;
  const proxy = kind === "http" || kind === "socks5";
  const errs = fieldErrors(add.error ?? update.error, tc);
  const busy = add.isPending || update.isPending;
  const chosen = { uses, rule, own_rules: perUse ? own : {} };
  // What follows the choice made for all, and does not say that a site refused it.
  const follows = (u: WayOut["uses"][number]) =>
    uses.includes(u) && rule === "refused" && !chosen.own_rules[u];

  const option = (x: WayOutService) => ({
    value: x.id,
    label: nameOf(x),
    icon: <WayMark service={x.id} size={16} />,
    badge: <CostBadge cost={x.cost} plain />,
    keywords: x.kinds.join(" "),
    disabled: !usable(x, tunnels),
    hint: usable(x, tunnels)
      ? x.own || x.id === "other_vpn"
        ? t(`services.${x.id as "home_tailscale"}.about`)
        : undefined
      : t("needsTunnels"),
  });
  const data: OptionGroup[] = [
    { group: t("own"), items: waysOutServices.filter((x) => x.own).map(option) },
    { group: t("vpns"), items: waysOutServices.filter((x) => !x.own).map(option) },
  ];

  /** A whole address is taken apart into the fields. */
  const typeHost = (text: string) => {
    const read = readProxy(text);
    if (!read) return setHost(text);
    setHost(read.host);
    setPort(read.port);
    if (read.kind && s?.kinds.includes(read.kind)) setKind(read.kind);
    if (read.username) setUsername(read.username);
    if (read.password) setSecret(read.password);
  };
  const readFile = async (file: File | null) => {
    if (!file) return;
    // Longer, it is another file: the server says so beside the field.
    setSecret((await file.slice(0, MAX_FILE + 1).text()).trim());
  };

  const submit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!s || !kind) return;
    const what = {
      label: label.trim() || nameOf(s),
      ...(proxy ? { host: host.trim(), port: Number(port) || 0, username: username.trim() } : {}),
      ...(secret ? { secret } : {}),
      ...chosen,
      on_failure: onFailure,
      sites: sites.split(/[\n,;]+/).flatMap((x) => x.trim() || []),
    };
    const done = {
      onSuccess: onSaved,
      onError: (err: unknown) => {
        if (Object.keys(fieldErrors(err, tc)).length === 0) notify.error(err);
      },
    };
    if (way) update.mutate({ id: way.id, body: what }, done);
    else add.mutate({ ...what, instance, service: s.id, kind }, done);
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-4" noValidate>
      {!tunnels && !way && <TunnelsMissing />}
      {!way && (
        <Select
          label={t("service")}
          placeholder={t("chooseService")}
          data={data}
          value={service}
          onChange={(v) => {
            setService(v);
            add.reset();
          }}
          allowDeselect={false}
          error={errs.service}
        />
      )}
      {s && kind && (
        <>
          {!way && <Steps service={s} proxy={proxy} />}
          {proxy ? (
            <>
              {s.kinds.length > 1 && (
                <div className="flex flex-col gap-1">
                  <span className="text-sm font-medium" id="way-out-kind">
                    {t("kind")}
                  </span>
                  <SegmentedControl
                    aria-labelledby="way-out-kind"
                    className="self-start"
                    value={kind}
                    disabled={!!way}
                    data-reason-shown
                    onChange={(v) => setKind(v as WayOut["kind"])}
                    data={s.kinds.map((k) => ({ value: k, label: k === "http" ? "HTTP" : "SOCKS5" }))}
                  />
                </div>
              )}
              <div className="grid gap-3 sm:grid-cols-[1fr_110px]">
                <TextInput
                  label={t("host")}
                  description={t("hostHint")}
                  dir="ltr"
                  autoCapitalize="none"
                  spellCheck={false}
                  value={host}
                  onChange={(e) => typeHost(e.currentTarget.value)}
                  error={errs.host}
                  required
                />
                <TextInput
                  label={t("port")}
                  className="sm:self-end"
                  inputMode="numeric"
                  dir="ltr"
                  value={port}
                  onChange={(e) => setPort(e.currentTarget.value.replace(/\D/g, "").slice(0, 5))}
                  error={errs.port}
                  required
                />
              </div>
              <div className="grid gap-3 sm:grid-cols-2">
                <TextInput
                  label={t("username")}
                  autoComplete="off"
                  autoCapitalize="none"
                  spellCheck={false}
                  value={username}
                  onChange={(e) => setUsername(e.currentTarget.value)}
                  error={errs.username}
                />
                <PasswordInput
                  label={t("password")}
                  autoComplete="new-password"
                  placeholder={way?.has_secret ? t("kept") : undefined}
                  value={secret}
                  onChange={(e) => setSecret(e.currentTarget.value)}
                  error={errs.secret}
                />
              </div>
            </>
          ) : kind === "wireguard" ? (
            <div className="flex flex-col gap-2">
              <Textarea
                label={t("file")}
                description={t("fileHint")}
                placeholder={way?.has_secret ? t("kept") : "[Interface]\nPrivateKey = …"}
                dir="ltr"
                autosize
                minRows={4}
                maxRows={10}
                spellCheck={false}
                autoComplete="off"
                styles={{ input: { fontFamily: "var(--font-mono, monospace)", fontSize: 12 } }}
                value={secret}
                onChange={(e) => setSecret(e.currentTarget.value)}
                error={errs.secret}
                required={!way}
              />
              <FileButton onChange={(f) => void readFile(f)}>
                {(props) => (
                  <Button
                    {...props}
                    size="xs"
                    variant="default"
                    className="self-start"
                    leftSection={<IconFileImport size={14} aria-hidden="true" />}
                  >
                    {t("fileChoose")}
                  </Button>
                )}
              </FileButton>
            </div>
          ) : (
            <PasswordInput
              label={t("key")}
              description={t("keyHint")}
              placeholder={way?.has_secret ? t("kept") : "tskey-auth-…"}
              dir="ltr"
              autoComplete="off"
              value={secret}
              onChange={(e) => setSecret(e.currentTarget.value)}
              error={errs.secret}
              required={!way}
            />
          )}
          <Checkbox.Group
            label={t("uses")}
            value={uses}
            onChange={(v) => setUses(v as WayOut["uses"])}
            error={errs.uses}
          >
            <div className="mt-2 grid gap-3 sm:grid-cols-2">
              {waysOutUses.map((u) => (
                <div key={u} className="flex flex-col gap-2">
                  <Checkbox value={u} label={t(`use.${u}`)} description={t(`useHint.${u}`)} />
                  {perUse && uses.includes(u) && (
                    <Select
                      aria-label={t("whenOf", { name: t(`use.${u}`) })}
                      className="ps-8"
                      size="xs"
                      data={[
                        {
                          value: "",
                          label: t("sameRule"),
                          hint: t(`rules.${ruleOf({ rule, own_rules: {} }, u)}`),
                        },
                        ...rulesOf(u).map((r) => ({ value: r, label: t(`rules.${r}`) })),
                      ]}
                      value={own[u] ?? ""}
                      onChange={(v) => {
                        const { [u]: _, ...others } = own;
                        setOwn(v ? { ...others, [u]: v as WayOut["rule"] } : others);
                      }}
                      allowDeselect={false}
                    />
                  )}
                </div>
              ))}
            </div>
          </Checkbox.Group>
          <Select
            label={t("rule")}
            description={t(`ruleHint.${rule}`)}
            data={RULES.map((r) => ({ value: r, label: t(`rules.${r}`), hint: t(`ruleHint.${r}`) }))}
            value={rule}
            onChange={(v) => v && setRule(v as WayOut["rule"])}
            allowDeselect={false}
          />
          {follows("code") && <p className="m-0 -mt-2 text-xs text-muted">{t("codeRefused")}</p>}
          {waysOutDaily.some(follows) && <p className="m-0 -mt-2 text-xs text-muted">{t("dailyRefused")}</p>}
          <Switch label={t("perUse")} checked={perUse} onChange={(e) => setPerUse(e.currentTarget.checked)} />
          {namesSites(chosen) && (
            <Textarea
              label={t("sites")}
              description={t("sitesHint")}
              placeholder="example.com"
              dir="ltr"
              autosize
              minRows={2}
              maxRows={8}
              spellCheck={false}
              value={sites}
              onChange={(e) => setSites(e.currentTarget.value)}
              error={errs.sites}
              required
            />
          )}
          <Select
            label={t("onFailure")}
            description={t(`onFailureHint.${onFailure}`)}
            data={(["stop", "server"] as const).map((f) => ({
              value: f,
              label: t(`onFailures.${f}`),
              hint: t(`onFailureHint.${f}`),
            }))}
            value={onFailure}
            onChange={(v) => v && setOnFailure(v as WayOut["on_failure"])}
            allowDeselect={false}
          />
          {onFailure === "stop" && waysOutDaily.some((u) => uses.includes(u)) && (
            <Alert color="yellow" variant="light" role="note" p="xs">
              {t("keepGoing", { choice: t("onFailures.server") })}
            </Alert>
          )}
          <TextInput
            label={t("label")}
            description={t("labelHint")}
            placeholder={nameOf(s)}
            maxLength={80}
            value={label}
            onChange={(e) => setLabel(e.currentTarget.value)}
            error={errs.label}
          />
          <p className="m-0 text-xs text-muted">{t("note")}</p>
        </>
      )}
      <FormActions onCancel={onCancel}>
        {s && (
          <Button type="submit" loading={busy}>
            {t("saveCheck")}
          </Button>
        )}
      </FormActions>
    </form>
  );
}

/** What to do on the other side first, and the official page about it. */
function Steps({ service: s, proxy }: { service: WayOutService; proxy: boolean }) {
  const t = useTranslations("waysOut");
  const steps =
    s.id === "home_tailscale"
      ? (["one", "two", "three", "four"] as const).map((n) => t(`services.home_tailscale.${n}`))
      : s.id === "home_router" || s.id === "home_pi"
        ? (["one", "two", "three"] as const).map((n) =>
            t(`services.${s.id as "home_router" | "home_pi"}.${n}`),
          )
        : [];
  return (
    <div className="flex flex-col gap-2 rounded-xl border border-line bg-surface px-3 py-3 text-[13px]">
      {steps.length > 0 ? (
        <ol className="m-0 flex list-decimal flex-col gap-1.5 ps-5">
          {steps.map((text) => (
            <li key={text}>{text}</li>
          ))}
        </ol>
      ) : (
        <p className="m-0">
          {s.id === "own_proxy" ? t("services.own_proxy.about") : t(proxy ? "vpnLogin" : "vpnFile")}
        </p>
      )}
      {!s.own && (
        <Alert color="yellow" variant="light" role="note" p="xs">
          {t("vpnWarning")}
        </Alert>
      )}
      {s.guides.length > 0 && (
        <p className="m-0 flex flex-wrap gap-x-4 gap-y-1">
          {s.guides.map((g) => (
            <Anchor
              key={g.url}
              href={g.url}
              target="_blank"
              rel="noreferrer"
              size="xs"
              className="inline-flex items-center gap-1"
            >
              {g.name ? t("guideOf", { name: g.name }) : t("guide")}
              <IconExternalLink size={12} aria-hidden="true" />
            </Anchor>
          ))}
        </p>
      )}
    </div>
  );
}

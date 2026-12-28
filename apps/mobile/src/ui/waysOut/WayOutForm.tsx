/** Adds a way out, or changes one; it is checked once it is saved. */
import { useState } from "react";
import { Linking, View } from "react-native";
import { useMutation } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import {
  namesSites,
  needsTunnel,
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
import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { forget, pickFiles, textOf } from "@/attach";
import { useApi } from "@/state";
import { useFailure } from "../failure";
import { Button, Card, Field, Label, Note, Notice, Row, Toggle } from "../kit";
import { Pick } from "../Pick";

type WayOut = Schemas["WayOut"];

const RULES = ["refused", "sites", "always"] as const;
/** The words of a field that is wrong, as the web says them. */
const WRONG = [
  "required",
  "invalid",
  "length",
  "too_many",
  "wireguard_file",
  "wireguard_route",
  "wireguard_endpoint",
  "again",
] as const;
const typed = { autoCapitalize: "none", autoCorrect: false, spellCheck: false } as const;

export function WayOutForm({
  way,
  tunnels,
  onCancel,
  onSaved,
}: {
  way?: WayOut;
  tunnels: boolean;
  onCancel: () => void;
  onSaved: (way: WayOut) => void;
}) {
  const t = useTranslations("shared.waysOut");
  const tc = useTranslations("common");
  const api = useApi();
  const failure = useFailure();
  const [service, setService] = useState(way?.service);
  const [label, setLabel] = useState(way?.label ?? "");
  const [picked, setKind] = useState(way?.kind);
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
  const kind = s ? (picked && s.kinds.includes(picked) ? picked : s.kinds[0]!) : undefined;
  const proxy = kind === "http" || kind === "socks5";
  const chosen = { uses, rule, own_rules: perUse ? own : {} };
  // What follows the choice made for all, and does not say that a site refused it.
  const follows = (u: WayOut["uses"][number]) =>
    uses.includes(u) && rule === "refused" && !chosen.own_rules[u];

  const nameOf = (x: WayOutService) => x.name ?? t(`services.${x.id as "home_tailscale"}.name`);
  const about = (x: WayOutService) => {
    const off = !tunnels && x.kinds.every(needsTunnel);
    const line = off
      ? t("needsTunnels")
      : x.own || x.id === "other_vpn"
        ? t(`services.${x.id as "home_tailscale"}.about`)
        : null;
    return [x.cost && t(x.cost), line].filter(Boolean).join(" · ");
  };

  const save = useMutation({
    mutationFn: () => {
      if (!s || !kind) throw new Error("nothing chosen");
      const what = {
        label: label.trim() || nameOf(s),
        ...(proxy ? { host: host.trim(), port: Number(port) || 0, username: username.trim() } : {}),
        ...(secret ? { secret } : {}),
        ...chosen,
        on_failure: onFailure,
        sites: sites.split(/[\s,;]+/).filter(Boolean),
      };
      return way
        ? unwrap(api.PATCH("/api/v1/ways-out/{id}", { params: { path: { id: way.id } }, body: what }))
        : unwrap(api.POST("/api/v1/ways-out", { body: { ...what, instance: false, service: s.id, kind } }));
    },
    onSuccess: onSaved,
  });
  const fields = save.error instanceof ApiError ? save.error.fields : [];
  /** What is wrong with a field, under it. */
  const wrong = (field: string) => {
    const f = fields.find((x) => x.field === field);
    if (!f) return null;
    const code = WRONG.find((w) => w === f.code) ?? "invalid";
    return <Notice tone="danger">{t(`fields.${code}`)}</Notice>;
  };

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
  const chooseFile = async () => {
    const files = await pickFiles();
    try {
      if (files[0]) setSecret((await textOf(files[0])).trim());
    } finally {
      forget(files);
    }
  };

  const steps =
    s?.id === "home_tailscale"
      ? (["one", "two", "three", "four"] as const).map((n) => t(`services.home_tailscale.${n}`))
      : s?.id === "home_router" || s?.id === "home_pi"
        ? (["one", "two", "three"] as const).map((n) => t(`services.${s.id as "home_router"}.${n}`))
        : [];

  return (
    <>
      {!tunnels && !way && (
        <Notice>
          {t("tunnelsMissing")} {t("tunnelsAsk")}
        </Notice>
      )}
      {!way && (
        <Pick
          label={t("service")}
          chosen={service ? [service] : []}
          onChange={([v]) => setService(v)}
          options={waysOutServices.map((x) => ({
            value: x.id,
            label: nameOf(x),
            note: about(x),
            disabled: !tunnels && x.kinds.every(needsTunnel),
          }))}
        />
      )}
      {s && kind && (
        <>
          {!way && (
            <Card>
              {steps.length > 0 ? (
                steps.map((text, i) => <Note key={text}>{`${i + 1}. ${text}`}</Note>)
              ) : (
                <Note>
                  {s.id === "own_proxy" ? t("services.own_proxy.about") : t(proxy ? "vpnLogin" : "vpnFile")}
                </Note>
              )}
              {!s.own && <Notice>{t("vpnWarning")}</Notice>}
              {s.guides.map((g) => (
                <Button
                  key={g.url}
                  small
                  kind="plain"
                  label={g.name ?? t("guide")}
                  onPress={() => void Linking.openURL(g.url).catch(() => undefined)}
                />
              ))}
            </Card>
          )}
          {proxy ? (
            <>
              {s.kinds.length > 1 && !way && (
                <Pick
                  label={t("kind")}
                  chosen={[kind]}
                  onChange={([v]) => setKind(v as WayOut["kind"])}
                  options={s.kinds.map((k) => ({ value: k, label: k === "http" ? "HTTP" : "SOCKS5" }))}
                />
              )}
              <Field label={t("host")} value={host} onChangeText={typeHost} {...typed} />
              {wrong("host") ?? <Note>{t("hostHint")}</Note>}
              <Field
                label={t("port")}
                value={port}
                onChangeText={(v) => setPort(v.replace(/\D/g, "").slice(0, 5))}
                keyboardType="number-pad"
              />
              {wrong("port")}
              <Field label={t("username")} value={username} onChangeText={setUsername} {...typed} />
              {wrong("username")}
              <Field
                label={t("password")}
                value={secret}
                onChangeText={setSecret}
                placeholder={way?.has_secret ? t("kept") : undefined}
                secureTextEntry
                {...typed}
              />
              {wrong("secret")}
            </>
          ) : kind === "wireguard" ? (
            <>
              <Button kind="plain" label={t("fileChoose")} onPress={() => void chooseFile()} />
              <Field
                label={t("file")}
                value={secret}
                onChangeText={setSecret}
                placeholder={way?.has_secret ? t("kept") : "[Interface]"}
                multiline
                {...typed}
              />
              {wrong("secret") ?? <Note>{t("fileHint")}</Note>}
            </>
          ) : (
            <>
              <Field
                label={t("key")}
                value={secret}
                onChangeText={setSecret}
                placeholder={way?.has_secret ? t("kept") : "tskey-auth-…"}
                secureTextEntry
                {...typed}
              />
              {wrong("secret") ?? <Note>{t("keyHint")}</Note>}
            </>
          )}
          <Label>{t("uses")}</Label>
          {waysOutUses.map((u) => (
            <View key={u} style={{ gap: 6 }}>
              <Row>
                <View style={{ flex: 1, gap: 2 }}>
                  <Label>{t(`use.${u}`)}</Label>
                  <Note>{t(`useHint.${u}`)}</Note>
                </View>
                <Toggle
                  label={t(`use.${u}`)}
                  value={uses.includes(u)}
                  onChange={(on) => setUses(on ? [...uses, u] : uses.filter((x) => x !== u))}
                />
              </Row>
              {perUse && uses.includes(u) && (
                <Pick
                  label={t("whenOf", { name: t(`use.${u}`) })}
                  chosen={[own[u] ?? ""]}
                  onChange={([v]) => {
                    const { [u]: _, ...others } = own;
                    setOwn(v ? { ...others, [u]: v as WayOut["rule"] } : others);
                  }}
                  options={[
                    {
                      value: "",
                      label: t("sameRule"),
                      note: t(`rules.${ruleOf({ rule, own_rules: {} }, u)}`),
                    },
                    ...rulesOf(u).map((r) => ({ value: r, label: t(`rules.${r}`) })),
                  ]}
                />
              )}
            </View>
          ))}
          {wrong("uses")}
          <Pick
            label={t("rule")}
            chosen={[rule]}
            onChange={([v]) => setRule(v as WayOut["rule"])}
            options={RULES.map((r) => ({ value: r, label: t(`rules.${r}`), note: t(`ruleHint.${r}`) }))}
          />
          {follows("code") && <Note>{t("codeRefused")}</Note>}
          {waysOutDaily.some(follows) && <Note>{t("dailyRefused")}</Note>}
          <Row>
            <View style={{ flex: 1 }}>
              <Label>{t("perUse")}</Label>
            </View>
            <Toggle label={t("perUse")} value={perUse} onChange={setPerUse} />
          </Row>
          {namesSites(chosen) && (
            <>
              <Field
                label={t("sites")}
                value={sites}
                onChangeText={setSites}
                placeholder="example.com"
                multiline
                {...typed}
              />
              {wrong("sites") ?? <Note>{t("sitesHint")}</Note>}
            </>
          )}
          <Pick
            label={t("onFailure")}
            chosen={[onFailure]}
            onChange={([v]) => setOnFailure(v as WayOut["on_failure"])}
            options={(["stop", "server"] as const).map((f) => ({
              value: f,
              label: t(`onFailures.${f}`),
              note: t(`onFailureHint.${f}`),
            }))}
          />
          {onFailure === "stop" && waysOutDaily.some((u) => uses.includes(u)) && (
            <Notice>{t("keepGoing", { choice: t("onFailures.server") })}</Notice>
          )}
          <Field label={t("label")} value={label} onChangeText={setLabel} placeholder={nameOf(s)} />
          {wrong("label") ?? <Note>{t("labelHint")}</Note>}
          <Note>{t("note")}</Note>
          {save.error && fields.length === 0 && <Notice tone="danger">{failure(save.error)}</Notice>}
          <Button label={t("saveCheck")} busy={save.isPending} onPress={() => save.mutate()} />
        </>
      )}
      <Button kind="plain" label={tc("cancel")} onPress={onCancel} />
    </>
  );
}

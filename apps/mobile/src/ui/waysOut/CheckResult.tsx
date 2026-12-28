/** What a check of a way out saw, and what to do about it. */
import { useState } from "react";
import { View } from "react-native";
import { useMutation } from "@tanstack/react-query";
import { useLocale, useTranslations } from "use-intl";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi } from "@/state";
import { useFailure } from "../failure";
import { Button, Label, Note, Notice } from "../kit";
import { Pick } from "../Pick";
import { Waiting } from "../Skeleton";

type WayOut = Schemas["WayOut"];
type Device = Schemas["WayOutDevice"];

const REASONS = [
  "unchecked",
  "ok",
  "same_address",
  "unreachable",
  "login",
  "site",
  "address",
  "protocol",
  "device",
  "device_off",
] as const;

export function useWhy() {
  const t = useTranslations("shared.waysOut.why");
  return (status: string) => t(REASONS.find((r) => r === status) ?? "unreachable");
}

/** The name of a country, where the phone's engine knows it. */
function countryName(code: string, locale: string): string {
  try {
    return new Intl.DisplayNames([locale], { type: "region" }).of(code) ?? code;
  } catch {
    return code;
  }
}

/** "Sites see 203.0.113.7 (France)". */
export function useSeen() {
  const t = useTranslations("shared.waysOut");
  const locale = useLocale();
  return (w: WayOut, found?: boolean) => {
    if (!w.seen_address) return t("why.ok");
    const address = w.seen_address;
    if (!w.seen_country) return t(found ? "found" : "seen", { address });
    return t(found ? "foundIn" : "seenIn", { address, country: countryName(w.seen_country, locale) });
  };
}

export function CheckResult({
  name,
  way,
  devices,
  pending,
  error,
  onAgain,
  onEdit,
  onClose,
}: {
  name: string;
  way: WayOut | undefined;
  devices: Device[];
  pending: boolean;
  error: unknown;
  onAgain: () => void;
  onEdit: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("shared.waysOut");
  const tp = useTranslations("pick");
  const why = useWhy();
  const seen = useSeen();
  const failure = useFailure();
  if (pending || (!way && !error))
    return (
      <Waiting>
        <View style={{ gap: 6 }}>
          <Label>{t("checking", { name })}</Label>
          <Note>{t("checkingHint")}</Note>
        </View>
      </Waiting>
    );
  const works = way?.status === "ok";
  const toChoose = way?.kind === "tailscale" && way.status.startsWith("device");
  return (
    <>
      <Notice tone={works ? "ok" : "warn"}>
        {way ? (works ? seen(way, true) : why(way.status)) : failure(error)}
      </Notice>
      {works && <Note>{t(way.on_failure === "server" ? "onFailureHint.server" : "never")}</Note>}
      {way && toChoose && <Devices key={way.id} way={way} devices={devices} onChosen={onAgain} />}
      {works ? (
        <Button label={t("close")} onPress={onClose} />
      ) : (
        <>
          {/* Choosing a device checks again by itself. */}
          {!(toChoose && devices.length > 0) && <Button label={t("check")} onPress={onAgain} />}
          <Button kind="plain" label={t("edit")} onPress={onEdit} />
          <Button kind="plain" label={tp("close")} onPress={onClose} />
        </>
      )}
    </>
  );
}

function Devices({ way, devices, onChosen }: { way: WayOut; devices: Device[]; onChosen: () => void }) {
  const t = useTranslations("shared.waysOut");
  const api = useApi();
  const failure = useFailure();
  const [device, setDevice] = useState(
    way.exit_node ?? (devices.length === 1 ? devices[0]!.address : undefined),
  );
  const use = useMutation({
    mutationFn: (exit_node: string) =>
      unwrap(api.PATCH("/api/v1/ways-out/{id}", { params: { path: { id: way.id } }, body: { exit_node } })),
    onSuccess: onChosen,
  });
  if (devices.length === 0) return way.status === "device" ? <Note>{t("deviceNone")}</Note> : null;
  return (
    <>
      <Note>{t("deviceHint")}</Note>
      <Pick
        label={t("device")}
        chosen={device ? [device] : []}
        onChange={([d]) => setDevice(d)}
        options={devices.map((d) => ({
          value: d.address,
          label: d.name,
          note: [d.system, d.online ? null : t("deviceOff")].filter(Boolean).join(" · "),
        }))}
      />
      {use.error && <Notice tone="danger">{failure(use.error)}</Notice>}
      {device && <Button label={t("deviceUse")} busy={use.isPending} onPress={() => use.mutate(device)} />}
    </>
  );
}

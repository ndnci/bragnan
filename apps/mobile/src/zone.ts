/** The time zone of the account beside the one of this phone (ADR-0227). */
import { useEffect } from "react";
import { Alert } from "react-native";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { cityOf, deviceZone, sameHours, zoneCase } from "@bragnan/client/timeZone";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "@/state";
import { useFailure } from "@/ui/failure";

type Change = { timezone?: string; preferences?: { timezone_kept: string } };

export function useZone() {
  const t = useTranslations("shared.zone");
  const tc = useTranslations("common");
  const failure = useFailure();
  const api = useApi();
  const { instance, demo } = useApp();
  const qc = useQueryClient();
  const key = ["me", instance?.id];
  const user = useQuery({ queryKey: key, queryFn: () => unwrap(api.GET("/api/v1/me")), enabled: !demo }).data
    ?.user;
  // An older instance does not send the last two: nothing is asked there.
  const said: Partial<Schemas["Preferences"]> | undefined = user?.preferences;
  const device = deviceZone();
  const account = user?.timezone;

  /** Asks whether what is planned by the former zone follows, when there is any. */
  const moveSchedules = async (from: string, to: string) => {
    const zones = await unwrap(api.GET("/api/v1/automations/time-zones")).catch(() => null);
    const count = zones?.others.find((zone) => zone.timezone === from)?.count ?? 0;
    if (count === 0) return;
    const move = () =>
      unwrap(api.POST("/api/v1/automations/time-zones", { body: { from } })).then(
        () => qc.invalidateQueries({ queryKey: ["automations"] }),
        (e: unknown) => Alert.alert(t("label"), failure(e)),
      );
    Alert.alert(t("sure.title"), t("sure.what", { count, from: cityOf(from), to: cityOf(to) }), [
      { text: tc("cancel"), style: "cancel" },
      { text: t("sure.do"), onPress: () => void move() },
    ]);
  };

  const save = useMutation({
    mutationFn: (body: Change) => unwrap(api.PATCH("/api/v1/me", { body })),
    onSuccess: (me, { timezone }) => {
      qc.setQueryData(key, me);
      if (timezone && account && !sameHours(timezone, account)) void moveSchedules(account, timezone);
    },
    // Nobody asked for the zone of a guess to change: nothing to say when it does not.
    onError: (e) => said?.timezone_guessed || Alert.alert(t("label"), failure(e)),
  });
  const found =
    demo || !account
      ? null
      : zoneCase({ timezone: account, guessed: said?.timezone_guessed, kept: said?.timezone_kept }, device);
  return {
    found,
    device,
    account,
    same: !!device && !!account && sameHours(device, account),
    saving: save.isPending,
    follow: () => {
      if (device) save.mutate({ timezone: device });
    },
    keep: () => {
      if (device) save.mutate({ preferences: { timezone_kept: device } });
    },
  };
}

/** The instances that got the zone of this phone: the home screen can be there twice, after a pairing. */
const adopted = new Set<string>();

/** Takes the zone of this phone, without a question, when nobody chose the one of the account. */
export function useAdoptZone({ found, follow }: Pick<ReturnType<typeof useZone>, "found" | "follow">) {
  const { instance } = useApp();
  useEffect(() => {
    if (found !== "adopt" || !instance || adopted.has(instance.id)) return;
    adopted.add(instance.id);
    follow();
  });
}

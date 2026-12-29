"use client";

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { unwrap } from "@bragnan/sdk";
import { cityOf, deviceZone, sameHours, zoneCase } from "@bragnan/client/timeZone";
import { useTranslations } from "next-intl";
import { useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import { useNotify } from "@/components/panels/ui";
import { api, automationKeys, useMe, useUpdateMe } from "./api";
import { DEMO } from "./history";
import { useSure } from "./useSure";
import { saidHere } from "./errors";

/** Read again when the page comes back in front: a laptop that travelled. */
function onReturn(read: () => void) {
  document.addEventListener("visibilitychange", read);
  return () => document.removeEventListener("visibilitychange", read);
}

/** The time zone of this device, or nothing when it does not say one of a place. */
export const useDeviceZone = () => useSyncExternalStore(onReturn, deviceZone, () => null);

/** Asks whether what is planned by the former zone follows the account to the new one, when there is any. */
export function useMoveSchedules() {
  const qc = useQueryClient();
  const sure = useSure();
  const notify = useNotify();
  const move = useMutation({
    mutationFn: (from: string) => unwrap(api.POST("/api/v1/automations/time-zones", { body: { from } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: automationKeys.all });
      notify.saved();
    },
    onError: notify.error,
  });
  return async (from: string, to: string) => {
    if (from === to) return;
    // Not known: the zone is changed all the same, and what is planned stays as it was.
    const zones = await unwrap(api.GET("/api/v1/automations/time-zones")).catch(() => null);
    const count = zones?.others.find((zone) => zone.timezone === from)?.count ?? 0;
    if (count === 0) return;
    await sure("schedules", { count, from: cityOf(from), to: cityOf(to) }, () => move.mutate(from));
  };
}

/**
 * The time zone of the account beside the one of this device (ADR-0227). A zone nobody chose follows the device by
 * itself; one the person chose is only asked about, once. Gives the question, when there is one.
 */
export function useZoneQuestion() {
  const t = useTranslations("settings.deviceZone");
  const user = useMe().data?.user;
  const device = useDeviceZone();
  const update = useUpdateMe();
  const notify = useNotify();
  const moveSchedules = useMoveSchedules();
  const adopted = useRef(false);
  const account = user?.timezone;
  const guessed = user?.preferences?.timezone_guessed;
  const kept = user?.preferences?.timezone_kept;
  const found = useMemo(
    () => (DEMO || !account ? null : zoneCase({ timezone: account, guessed, kept }, device)),
    [account, guessed, kept, device],
  );

  const follow = () => {
    if (!device || !account) return;
    update.mutate(
      { timezone: device },
      {
        onSuccess: () => {
          if (sameHours(account, device)) return;
          notify.saved(t("set", { place: cityOf(device) }));
          void moveSchedules(account, device);
        },
        // Nobody asked for the zone of a guess to change: nothing to say when it does not.
        onError: (error) => (guessed ? saidHere(error) : notify.error(error)),
      },
    );
  };

  useEffect(() => {
    if (found !== "adopt" || adopted.current) return;
    adopted.current = true;
    follow();
  });

  if (found !== "ask" || !device || !account) return null;
  return {
    device: cityOf(device),
    account: cityOf(account),
    follow,
    keep: () => update.mutate({ preferences: { timezone_kept: device } }, { onError: notify.error }),
  };
}

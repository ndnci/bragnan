/** Sends the health data of this phone when the app comes to the screen, at most once an hour, to who turned it on. */
import { useEffect, useRef } from "react";
import { AppState } from "react-native";
import { useQueryClient } from "@tanstack/react-query";
import { useChoices } from "@/phone";
import { useApi, useApp } from "@/state";
import { phoneHealth } from "./phone";
import { isDue, sendHealth } from "./send";

export function HealthSender() {
  const { instance } = useApp();
  const api = useApi();
  const qc = useQueryClient();
  const choices = useChoices();
  // A failure waits for its hour as well: nothing is tried again and again.
  const tried = useRef<Record<string, number>>({});
  const id = instance?.id;

  useEffect(() => {
    if (!id || !phoneHealth || !choices?.health.includes(id)) return;
    const phone = phoneHealth;
    const go = async () => {
      if (!isDue(choices.healthSent[id], tried.current[id] ?? 0)) return;
      tried.current[id] = Date.now();
      try {
        if (!(await phone.asked()) || (await sendHealth(api, id, choices)) === 0) return;
        await qc.invalidateQueries({ queryKey: ["health", id] });
      } catch {
        // Offline, or turned off there: the screen of Health data says it, and the next opening tries again.
      }
    };
    void go();
    const said = AppState.addEventListener("change", (s) => {
      if (s === "active") void go();
    });
    return () => said.remove();
  }, [id, api, choices, qc]);
  return null;
}

/** Gives the widgets what the app sees: when it opens, when something changes, and when it is left. */
import { useEffect } from "react";
import { useQuery } from "@tanstack/react-query";
import { unwrap } from "@bragnan/sdk";
import { useInboxCount } from "@/board";
import { useChoices } from "@/phone";
import { useApi, useApp } from "@/state";
import { glance, show } from ".";
import { DAYS, lookOf, TASKS } from "./look";

/** An administrator can turn them off. False until it is known. */
export function useGlanceOffered(): boolean {
  const api = useApi();
  const { instance } = useApp();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  return me.data?.features?.includes("phone_widgets") ?? false;
}

export function GlanceKeeper() {
  const api = useApi();
  const { instance } = useApp();
  const choices = useChoices();
  const offered = useGlanceOffered();
  const me = useQuery({ queryKey: ["me", instance?.id], queryFn: () => unwrap(api.GET("/api/v1/me")) });
  const waiting = useInboxCount().data?.pending_approvals;
  // Under "tasks", as the screen of the tasks: what is changed there is asked again here.
  const tasks = useQuery({
    queryKey: ["tasks", instance?.id, "widgets"],
    enabled: !!glance && offered,
    queryFn: () => {
      const due_before = new Date(Date.now() + DAYS * 86_400_000).toISOString();
      const query = { status: "todo,in_progress", assignee: "me", due_before, sort: "due", limit: TASKS };
      return unwrap(api.GET("/api/v1/tasks", { params: { query } }));
    },
  });
  const titles = choices?.widgetTitles;

  useEffect(() => {
    if (!glance || !me.data) return;
    if (!offered) {
      void show(null).catch(() => undefined);
      return;
    }
    if (waiting === undefined || !tasks.data || titles === undefined) return;
    void show(lookOf(waiting, tasks.data, titles)).catch(() => undefined);
  }, [me.data, offered, waiting, tasks.data, tasks.dataUpdatedAt, titles]);
  return null;
}

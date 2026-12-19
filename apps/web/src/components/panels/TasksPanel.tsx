"use client";

import { Button, SegmentedControl, Select, Switch, TextInput } from "@mantine/core";
import { IconCalendarMonth, IconLayoutKanban, IconList, IconPlus, IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useCreateTask, useTaskLists, useTasks, type TaskQuery } from "@/lib/api";
import { usePanelPage } from "@/lib/scrollMemory";
import { useUi } from "@/lib/store";
import { SubmitButton } from "../Explain";
import { Board } from "./tasks/Board";
import { Calendar } from "./tasks/Calendar";
import { ListsManager } from "./tasks/ListsManager";
import { Proposals } from "./tasks/Proposals";
import { TaskEditor } from "./tasks/TaskEditor";
import { TaskRows } from "./tasks/TaskRows";
import { useNotify, ListSkeleton } from "./ui";

type View = "list" | "board" | "calendar";

/** Tasks (T-001): inbox, lists and projects, list, board and calendar views, agent proposals. */
export default function TasksPanel() {
  const t = useTranslations("tasks");
  const [place, setPlace] = useState<string>("all");
  const [view, setView] = useState<View>("list");
  const [q, setQ] = useState("");
  const [showDone, setShowDone] = useState(false);
  const [managing, setManaging] = useState(false);
  // The open task lives in the store so a notification can open it.
  const selected = useUi((s) => s.focusTask);
  const setSelected = useUi((s) => s.setFocusTask);
  // An open task is shown above the list: its own page.
  usePanelPage(1, selected ?? `${place}/${view}`);
  const lists = useTaskLists();

  const base: TaskQuery =
    place === "all"
      ? { place: "all" }
      : place === "inbox"
        ? { place: "inbox" }
        : { place: "list", list_id: place };
  const query: TaskQuery = {
    ...base,
    q: q.trim() || undefined,
    review: false,
    status: view === "board" ? "todo,in_progress,done" : showDone ? undefined : "todo,in_progress",
    sort: view === "board" ? "position" : "priority",
  };
  const tasks = useTasks(query);
  const listOptions = [
    { value: "all", label: t("places.all") },
    { value: "inbox", label: t("places.inbox") },
    ...(lists.data ?? []).map((l) => ({ value: l.id, label: l.name })),
  ];
  const currentList = place !== "all" && place !== "inbox" ? place : null;

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end gap-3">
        <Select
          className="min-w-[180px]"
          size="xs"
          label={t("place")}
          data={listOptions}
          value={place}
          allowDeselect={false}
          onChange={(v) => setPlace(v ?? "all")}
        />
        <TextInput
          className="min-w-0 flex-1"
          size="xs"
          label={t("search")}
          leftSection={<IconSearch size={14} aria-hidden="true" />}
          value={q}
          onChange={(e) => setQ(e.currentTarget.value)}
        />
        <SegmentedControl
          data-views
          size="xs"
          value={view}
          onChange={(v) => setView(v as View)}
          aria-label={t("view")}
          data={[
            {
              value: "list",
              label: (
                <span className="inline-flex items-center gap-1">
                  <IconList size={14} aria-hidden="true" />
                  {t("views.list")}
                </span>
              ),
            },
            {
              value: "board",
              label: (
                <span className="inline-flex items-center gap-1">
                  <IconLayoutKanban size={14} aria-hidden="true" />
                  {t("views.board")}
                </span>
              ),
            },
            {
              value: "calendar",
              label: (
                <span className="inline-flex items-center gap-1">
                  <IconCalendarMonth size={14} aria-hidden="true" />
                  {t("views.calendar")}
                </span>
              ),
            },
          ]}
        />
        <Button size="compact-sm" variant="default" mb={2} onClick={() => setManaging((m) => !m)}>
          {t("lists.manage")}
        </Button>
      </div>

      {managing && <ListsManager onClose={() => setManaging(false)} />}
      <Proposals onOpen={setSelected} />
      {selected && <TaskEditor id={selected} onClose={() => setSelected(null)} onOpen={setSelected} />}
      <QuickAdd listId={currentList} />

      {view === "calendar" ? (
        <Calendar base={{ ...base, q: q.trim() || undefined }} onOpen={setSelected} />
      ) : !tasks.data ? (
        <ListSkeleton />
      ) : view === "board" ? (
        <Board tasks={tasks.data} onOpen={setSelected} />
      ) : (
        <>
          <TaskRows tasks={tasks.data} onOpen={setSelected} empty={q ? t("noResults") : t("empty")} />
          <Switch
            size="xs"
            color="accent"
            label={t("showDone")}
            checked={showDone}
            onChange={(e) => setShowDone(e.currentTarget.checked)}
          />
        </>
      )}
    </div>
  );
}

function QuickAdd({ listId }: { listId: string | null }) {
  const t = useTranslations("tasks");
  const create = useCreateTask();
  const notify = useNotify();
  const [title, setTitle] = useState("");
  return (
    <form
      data-guide="tasks.add"
      className="flex items-end gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        const v = title.trim();
        if (!v) return;
        create.mutate(
          { title: v, list_id: listId ?? undefined },
          { onError: notify.error, onSuccess: () => setTitle("") },
        );
      }}
    >
      <TextInput
        className="min-w-0 flex-1"
        size="xs"
        label={t("new")}
        placeholder={t("newPlaceholder")}
        value={title}
        maxLength={300}
        onChange={(e) => setTitle(e.currentTarget.value)}
      />
      <SubmitButton
        size="compact-sm"
        mb={2}
        leftSection={<IconPlus size={14} />}
        loading={create.isPending}
        disabled={!title.trim()}
        reason={t("needsTitle")}
      >
        {t("add")}
      </SubmitButton>
    </form>
  );
}

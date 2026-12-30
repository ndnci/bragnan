// What the recorded instance has no way to hold by itself, put in the demo's account with history: the
// offline model asks for nothing and reminds of nothing, and nobody filled its Files. Everything is in the
// shape of the API (lived.test.ts checks it against its contract), from the texts of history.ts.

import { createHash } from "node:crypto";
import type { Schemas } from "@bragnan/sdk";
import type { DemoAccount, Recorded } from "../../../packages/demo/src/types";
import { documentText } from "../../../packages/demo/src/words";
import { FOLDERS, REMINDERS, TASKS, type Note } from "./history";

const V1 = "GET /api/v1";
const HOUR_MS = 3_600_000;

/** Ids of these things alone: the same in every recording. */
const id = (n: number) => `0198c0de-0129-7000-8000-${String(n).padStart(12, "0")}`;

const json = (value: unknown): Recorded => ({
  status: 200,
  type: "application/json",
  body: JSON.stringify(value),
});

/** An object whose fields the API leaves open: its type has none. */
const open = (fields: object) => fields as Record<string, never>;

/** What was recorded for a path. */
function said<T>(account: DemoAccount, path: string): T {
  const recorded = account.responses[`${V1}${path}`];
  if (!recorded) throw new Error(`${path} was not recorded`);
  return JSON.parse(recorded.body) as T;
}

/** The account with its documents in Files, in folders. */
export function withFiles(account: DemoAccount, recordedAt: string): DemoAccount {
  const me = said<{ user: { id: string }; workspaces: { id: string }[] }>(account, "/me");
  const workspace_id = me.workspaces[0]!.id;
  const ago = (hours: number) => new Date(Date.parse(recordedAt) - hours * HOUR_MS).toISOString();

  const responses: Record<string, Recorded> = {};
  const list = (query: string, listing: Partial<Schemas["FolderListing"]>) => {
    const whole = { workspace_id, folder: null, path: [], folders: [], files: [], ...listing };
    responses[`${V1}/files?${query}workspace_id=${workspace_id}`] = json(whole);
  };

  const all: Schemas["FileEntry"][] = [];
  const file = (note: Note, folder_id: string, favorite: boolean): Schemas["FileEntry"] => {
    const text = documentText(note);
    const at = ago(5 + all.length * 26);
    const kept = {
      size: Buffer.byteLength(text),
      sha256: createHash("sha256").update(text).digest("hex"),
      mime: "text/markdown",
      created_by: me.user.id,
      created_at: at,
    };
    const entry: Schemas["FileEntry"] = {
      ...kept,
      id: id(200 + all.length),
      workspace_id,
      folder_id,
      name: `${note.title}.md`,
      current_version: 1,
      versions: 1,
      tags: [],
      provenance: open({ source: note.written ? "agent" : "upload" }),
      scan_status: "clean",
      scan_detail: null,
      favorite,
      can_edit: true,
      updated_at: at,
      deleted_at: null,
    };
    const version: Schemas["FileVersion"] = { ...kept, id: id(300 + all.length), version: 1 };
    responses[`${V1}/files/${entry.id}/versions`] = json([version]);
    responses[`${V1}/files/${entry.id}/content`] = { status: 200, type: "text/markdown", body: text };
    all.push(entry);
    return entry;
  };

  const folders = FOLDERS.map(({ name, notes }, i) => {
    const folder: Schemas["Folder"] = {
      id: id(100 + i),
      workspace_id,
      parent_id: null,
      name,
      items: notes.length,
      favorite: i === 1,
      can_edit: true,
      created_at: ago(200),
      updated_at: ago(200),
      deleted_at: null,
    };
    const files = notes.map((note, n) => file(note, folder.id, i === 0 && n === 0));
    list(`folder_id=${folder.id}&`, { folder, files });
    return folder;
  });
  list("", { folders });
  list("favorites=true&", {
    folders: folders.filter((d) => d.favorite),
    files: all.filter((f) => f.favorite),
  });
  list("recent=true&", { files: [...all].sort((a, b) => b.updated_at.localeCompare(a.updated_at)) });
  responses[`${V1}/folders?workspace_id=${workspace_id}`] = json(folders);
  const places: Schemas["FilePlaces"] = { made: null, sent: null, loose: 0 };
  responses[`${V1}/files/places`] = json(places);
  const usage = said<Schemas["StorageUsage"]>(account, "/files/usage");
  responses[`${V1}/files/usage`] = json({ ...usage, used: all.reduce((sum, f) => sum + f.size, 0) });
  return { responses: { ...account.responses, ...responses } };
}

/** The account with what waits in its inbox: an action to allow or to refuse, and reminders. */
export function withInbox(
  account: DemoAccount,
  recordedAt: string,
  /** The request that asked for the action. */
  run_id: string,
): DemoAccount {
  const ago = (hours: number) => new Date(Date.parse(recordedAt) - hours * HOUR_MS).toISOString();
  const tasks = new Map<string, string>();
  for (const [key, { body }] of Object.entries(account.responses))
    if (key.startsWith(`${V1}/tasks?`))
      for (const t of JSON.parse(body) as Schemas["TaskRow"][]) tasks.set(t.title, t.id);
  const task = (title: string) => {
    const found = tasks.get(title);
    if (!found) throw new Error(`the task “${title}” was not recorded`);
    return found;
  };

  // The tasks that are done, which it would remove: asked at the same time, so answered together.
  const done = TASKS.filter(([, status]) => status === "done").map(([title]) => title);
  const approvals = done.map((title, i): Schemas["ApprovalDto"] => ({
    id: id(1 + i),
    run_id,
    tool: "delete_task",
    title: "Delete a task",
    risk: "sensitive",
    summary: `Delete a task: ${title}`,
    // Its words say it all.
    shown: [],
    arguments: { id: task(title) },
    status: "pending",
    can_remember: true,
    service: null,
    batch_id: id(1),
    reason_detail: null,
    search_missing: false,
    reason: null,
    site: null,
    remember: null,
    expires_at: ago(-24),
    decided_at: null,
    created_at: ago(1),
  }));

  let made = 0;
  const notice = (
    subject_id: string,
    kind: string,
    title: string,
    subject: object,
    hours: number,
    read: boolean,
  ): Schemas["Notification"] => ({
    id: id(50 + ++made),
    kind,
    title,
    body: null,
    markdown: false,
    subject: open(subject),
    subject_id,
    group_key: null,
    priority: "normal",
    read_at: read ? ago(hours - 1) : null,
    reminders: 0,
    settled: false,
    created_at: ago(hours),
  });
  const [ofReminders, ofTasks] = [id(40), id(41)];
  const about = (title: string) => ({ kind: "task", id: task(title) });
  // The latest first, as in each list.
  const subjects: [key: string, id: string, notices: Schemas["Notification"][]][] = [
    [
      "tasks",
      ofTasks,
      [
        notice(ofTasks, "task.reminder", "Call the plumber back", about("Call the plumber back"), 2, false),
        notice(ofTasks, "task.reminder", "Renew the passport", about("Renew the passport"), 27, true),
      ],
    ],
    [
      "reminders",
      ofReminders,
      [
        notice(ofReminders, "reminder.due", REMINDERS.library, {}, 4, false),
        notice(ofReminders, "reminder.due", REMINDERS.cake, {}, 50, true),
      ],
    ],
  ];
  const all = subjects
    .flatMap(([, , notices]) => notices)
    .sort((a, b) => b.created_at.localeCompare(a.created_at));
  const unread = all.filter((n) => !n.read_at).length;
  const count: Schemas["InboxCount"] = {
    unread,
    pending_approvals: approvals.length,
    pending_proposals: 0,
  };
  const inbox = (items: Schemas["Notification"][]): Schemas["Inbox"] => ({ items, ...count });
  return {
    responses: {
      ...account.responses,
      [`${V1}/approvals`]: json(approvals),
      [`${V1}/notifications/count`]: json(count),
      [`${V1}/notifications?limit=50`]: json(inbox(all)),
      ...Object.fromEntries(
        subjects.map(([, subject, items]) => [
          `${V1}/notifications?limit=100&subject=${subject}`,
          json(inbox(items)),
        ]),
      ),
      [`${V1}/subjects`]: json(
        subjects.map(([key, subject, notices]): Schemas["Subject"] => ({
          id: subject,
          key,
          name: null,
          purpose: null,
          automation_id: null,
          delivery: "immediate",
          digest_hour: 8,
          unread: notices.filter((n) => !n.read_at).length,
          total: notices.length,
          last_at: notices[0]!.created_at,
          last_title: notices[0]!.title,
          last_body: null,
        })),
      ),
    },
  };
}

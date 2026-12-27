/**
 * What the widgets of this phone show (ADR-0220): what the app saw, the last time it was open. They ask the instance
 * nothing by themselves. Read by modules/glance (Android) and targets/widgets (iPhone), in this form.
 */
export interface Look {
  /** When it was seen, in seconds. */
  at: number;
  /** Actions that wait for the person's yes. */
  waiting: number;
  /** Tasks to do, those of the coming days: the widget knows which are for today. */
  tasks: { due: number; title: string | null }[];
}

/** How far ahead the tasks go: the widget is still right when the app was not opened for some days. */
export const DAYS = 8;
/** As many as are asked for. */
export const TASKS = 100;
/** A longer title does not fit on a widget. */
const LONGEST = 120;

interface TaskSeen {
  title: string;
  due_at?: string | null;
}

export function lookOf(waiting: number, tasks: readonly TaskSeen[], titles: boolean, now = new Date()): Look {
  return {
    at: Math.floor(now.getTime() / 1000),
    waiting,
    tasks: tasks.flatMap((t) => {
      const due = t.due_at ? Date.parse(t.due_at) : NaN;
      if (Number.isNaN(due)) return [];
      return [{ due: Math.floor(due / 1000), title: titles ? t.title.slice(0, LONGEST) : null }];
    }),
  };
}

/** What a widget asks the app to begin with. */
export type Start = "write" | "picture" | "talk";

/** The start that a link names, when it comes from a widget of this phone: any other link only opens the app. */
export function startOf(start: unknown, key: unknown, mine: string | undefined): Start | null {
  if (!mine || key !== mine) return null;
  return start === "write" || start === "picture" || start === "talk" ? start : null;
}

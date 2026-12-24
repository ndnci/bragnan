/** A row of the avatar's menu, as the account keeps it: a place, `theme`, `logout` or a workspace. */
export const workspaceRow = (id: string) => `workspace:${id}`;

/** The shortcuts after the eye of `row` was clicked. */
export const toggled = (chosen: string[], row: string) =>
  chosen.includes(row) ? chosen.filter((c) => c !== row) : [...chosen, row];

/** The rows to show in the bar: those chosen, in the order of the menu, that this person can open. */
export const inBar = <T extends { id: string }>(rows: T[], chosen: string[]) =>
  rows.filter((r) => chosen.includes(r.id));

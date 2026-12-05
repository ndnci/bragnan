/** Colour token of a run or step status. */
export function statusColor(status: string): string {
  switch (status) {
    case "succeeded":
      return "var(--ok)";
    case "failed":
    case "uncertain":
      return "var(--danger)";
    case "waiting_user":
    case "paused":
      return "var(--warn)";
    case "running":
    case "queued":
      return "var(--accent)";
    default:
      return "var(--muted)";
  }
}

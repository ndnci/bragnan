/**
 * What the role of the person does not allow (ADR-0096), as the server names it in a refusal;
 * null when the refusal, or the failure, is about something else.
 */
export function refusedByRole(failure: unknown): string | null {
  const e = failure as { status?: unknown; fields?: unknown } | null | undefined;
  if (e?.status !== 403 || !Array.isArray(e.fields)) return null;
  const field = (e.fields as { field?: unknown; code?: unknown }[]).find((f) => f.field === "role");
  return typeof field?.code === "string" ? field.code : null;
}

/** Whether the demo refused it: it needs an instance of one's own (packages/demo). */
export const refusedByDemo = (failure: unknown): boolean =>
  (failure as { code?: unknown } | null | undefined)?.code === "demo";

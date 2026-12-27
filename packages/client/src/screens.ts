/** A step that has a screen of a connected service (ADR-0165). */
export interface ScreenStep {
  /** The screen, not the step. */
  id: string;
  /** What was done, with the name of the service first. */
  title: string;
  /** The same service showed another one later in the request: this one says how things were. */
  earlier: boolean;
}

interface Step {
  id: string;
  tool: string | null;
  title: string;
  status: string;
  subject?: { kind: string; id: string } | null;
}

/** The service of a tool: `mcp_<service>_<tool>`, where the first part has no underscore. */
const serviceOf = (tool: string | null) => /^mcp_[^_]+_/.exec(tool ?? "")?.[0] ?? tool;

/** The screens of a request, in the order of its actions. Only the last one of each service is not `earlier`. */
export function screensOf(steps: readonly Step[]): ScreenStep[] {
  const shown = steps.filter((s) => s.status === "succeeded" && s.subject?.kind === "mcp_screen");
  return shown.map((s, i) => ({
    id: s.subject?.id ?? "",
    title: s.title,
    earlier: shown.slice(i + 1).some((later) => serviceOf(later.tool) === serviceOf(s.tool)),
  }));
}

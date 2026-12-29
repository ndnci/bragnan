import type { Schemas } from "@bragnan/sdk";
import type { RunPhase, RunView } from "../runStream";
import { copies, isCut, keeps } from "./device";

const PHASES: readonly RunPhase[] = ["succeeded", "failed", "cancelled"];
const requestAt = (id: string) => `/api/v1/runs/${id}`;
/** What a finished request shows, as this app put it together: no address of the server gives it. */
const viewAt = (id: string) => `view:${id}`;

/** Keeps what a finished request shows, to read it again without a connection. Never a private one. */
export function keepRequest(id: string, view: RunView): void {
  if (!keeps() || isCut()) return;
  void (async () => {
    const at = requestAt(id);
    // Reading it says whether it is private: its copy is then not there.
    if (!(await copies.read(at))) await copies.fetch(new Request(new URL(at, window.location.origin)));
    for (let tries = 0; tries < 10; tries++) {
      if (await copies.read(at)) return copies.write(viewAt(id), view);
      await new Promise((done) => setTimeout(done, 100));
    }
  })().catch(() => undefined);
}

/** What this device has of a finished request: all it showed, or its answer alone when it was never opened here. */
export async function keptRequest(id: string): Promise<RunView | undefined> {
  const view = await copies.read<RunView>(viewAt(id));
  if (view) return { ...view.body, reading: false };
  const [request, answer] = await Promise.all([
    copies.read<Schemas["RunDto"]>(requestAt(id)),
    copies.read<Schemas["AnswerCopy"]>(`${requestAt(id)}/answer`),
  ]);
  const phase = PHASES.find((p) => p === request?.body.status);
  if (!phase || !answer) return undefined;
  // Here, not at the top: it reads this file too.
  const { NOTHING_YET } = await import("../runStream");
  return { ...NOTHING_YET, reading: false, phase, text: answer.body.markdown };
}

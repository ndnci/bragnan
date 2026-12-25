/** What the sphere projects of the request on screen (ADR-0126): the web's scenes, without pictures. */
import { useEffect, useState } from "react";
import { isTerminal, type RunStep, type RunView } from "@bragnan/client";
import { actsOf, Director, type Act } from "@bragnan/presence/director";
import type { Projection } from "@bragnan/presence/projection";
import type { Scene } from "@bragnan/presence/scenes";

const NOTHING = { picture: null, ratio: 1.6 };

/** The actions to show now, the one in front first. */
export function useActs(view: RunView | undefined, wished: boolean): readonly Act<RunStep>[] {
  const [director] = useState(() => new Director<RunStep>());
  const [on, setOn] = useState<readonly Act<RunStep>[]>([]);
  const steps = view?.steps;
  const over = !view || isTerminal(view.phase);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const acts = wished && !over && steps ? actsOf(steps) : [];
    const ask = () => {
      const { on, again } = director.next(acts, over || !wished, performance.now());
      setOn(on);
      if (again !== null) timer = setTimeout(ask, again + 10);
    };
    ask();
    return () => clearTimeout(timer);
  }, [director, steps, over, wished]);
  return on;
}

/** Shows it, and gives the action in front: the one to name. */
export function useProjected(view: RunView | undefined, wished: boolean, projection: Projection) {
  const on = useActs(view, wished);
  const waits = view?.approvals.some((a) => a.status === "pending") ?? false;
  // The same scenes in the same order are the same picture, whatever the actions.
  const scenes = on.map((a) => a.scene).join(" ");
  useEffect(() => {
    projection.show(scenes ? { scenes: scenes.split(" ") as Scene[], seen: NOTHING, waits } : null);
  }, [projection, scenes, waits]);
  useEffect(() => () => projection.show(null), [projection]);
  return on[0]?.step;
}

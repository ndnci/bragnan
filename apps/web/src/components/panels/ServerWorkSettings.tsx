"use client";

import { MachineUse } from "./server/MachineUse";
import { WorkInProgress } from "./server/WorkInProgress";

/** Administration → Server activity (ADR-0124): what the machine uses, and everything it works on. */
export function ServerWorkSettings() {
  return (
    <div className="flex flex-col gap-4">
      <MachineUse />
      <WorkInProgress />
    </div>
  );
}

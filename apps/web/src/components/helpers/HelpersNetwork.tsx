"use client";

import { Tooltip } from "@mantine/core";
import type { RequestHelper } from "@/lib/api";
import { moodOf } from "./corona";
import { network } from "./network";
import { useHelperLine, useHelperName } from "./words";

/** The request in the middle and its helpers around it: what moves is at work. */
export function HelpersNetwork({
  helpers,
  onOpen,
}: {
  helpers: readonly RequestHelper[];
  onOpen: (id: string) => void;
}) {
  const name = useHelperName();
  const line = useHelperLine();
  const { places, rings } = network(helpers.length);
  return (
    <div className="helpers-network" data-rings={rings} data-testid="helpers-network">
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
        {helpers.map((h, i) => (
          <path
            key={h.id}
            data-mood={moodOf(h.status)}
            vectorEffect="non-scaling-stroke"
            d={`M50 50L${places[i]!.x} ${places[i]!.y}`}
          />
        ))}
      </svg>
      <span className="helpers-middle" aria-hidden="true" />
      <ul className="m-0 list-none p-0">
        {helpers.map((h, i) => (
          <li key={h.id} style={{ left: `${places[i]!.x}%`, top: `${places[i]!.y}%` }}>
            <Tooltip
              multiline
              maw={280}
              label={
                <>
                  <b>{name(h)}</b>
                  <br />
                  {line(h)}
                </>
              }
            >
              <button
                type="button"
                className="helpers-node"
                data-mood={moodOf(h.status)}
                aria-label={`${name(h)}: ${line(h)}`}
                onClick={() => onOpen(h.id)}
              >
                {h.number}
              </button>
            </Tooltip>
            {rings === 1 && (
              <span className="helpers-name" dir="auto" aria-hidden="true">
                {h.goal ?? name(h)}
              </span>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

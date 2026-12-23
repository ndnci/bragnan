"use client";

import "./corona.css";
import { Tooltip, UnstyledButton } from "@mantine/core";
import { useTranslations } from "next-intl";
import type { CSSProperties } from "react";
import { useHelpers, type RequestHelper } from "@/lib/api";
import { useUi } from "@/lib/store";
import { useHelperLine, useHelperName } from "./words";
import { crown, FLAMES, flames, inFront, moodOf } from "./corona";

/**
 * The helpers of the request on screen, as light that comes out of the sphere (ADR-0123): a flame
 * each, tied to it by a thread, or one crown with their number when they are many. A flame says what
 * its helper does, and opens the window on it.
 */
export function HelperCorona({ runId, busy }: { runId: string; busy: boolean }) {
  const t = useTranslations("helpers");
  const open = useUi((s) => s.openHelpers);
  const { data } = useHelpers(runId, { limit: FLAMES }, busy);
  if (!data || data.totals.all === 0) return null;
  const { all, working } = data.totals;
  const many = all > FLAMES;
  return (
    <div className="corona" data-testid="helper-corona" data-many={many || undefined}>
      <svg viewBox="0 0 100 100" aria-hidden="true">
        {many ? <Crown count={all} working={working > 0} /> : <Flames helpers={inFront(data.helpers)} />}
      </svg>
      {!many &&
        inFront(data.helpers).map((h, i) => (
          <Target key={h.id} helper={h} place={i} of={all} runId={runId} />
        ))}
      {/* On a phone the flames are too small for a finger: their number is the button. */}
      <UnstyledButton className="corona-count" onClick={() => open(runId)}>
        {working > 0 ? t("working", { count: all, working }) : t("count", { count: all })}
      </UnstyledButton>
    </div>
  );
}

/** Their number alone, in the page: beside the small sphere of a phone there is no room for flames. */
export function HelperCount({ runId, busy }: { runId: string; busy: boolean }) {
  const t = useTranslations("helpers");
  const open = useUi((s) => s.openHelpers);
  const { data } = useHelpers(runId, { limit: FLAMES }, busy);
  if (!data || data.totals.all === 0) return null;
  const { all, working } = data.totals;
  return (
    <UnstyledButton className="corona-count" data-alone="" onClick={() => open(runId)}>
      {working > 0 ? t("working", { count: all, working }) : t("count", { count: all })}
    </UnstyledButton>
  );
}

function Flames({ helpers }: { helpers: readonly RequestHelper[] }) {
  return flames(helpers.length).map((flame, i) => {
    const helper = helpers[i]!;
    const { x, y, angle, length: l } = flame;
    return (
      <g
        key={helper.id}
        data-mood={moodOf(helper.status)}
        style={{ "--late": `${-i * 0.7}s` } as CSSProperties}
      >
        <path className="corona-thread" d={flame.thread} pathLength={1} />
        <g transform={`translate(${x} ${y}) rotate(${angle})`}>
          <path className="corona-halo" d={drop(l * 1.25, l * 0.46)} />
          <path className="corona-flame" d={drop(l, l * 0.3)} />
          <path className="corona-heart" d={drop(l * 0.55, l * 0.15)} />
        </g>
      </g>
    );
  });
}

/** A drop of light lying to the right: round at its root, drawn out to a point. */
const drop = (length: number, half: number) =>
  `M0 0C${-half * 0.4} ${-half} ${length * 0.35} ${-half} ${length} 0C${length * 0.35} ${half} ${-half * 0.4} ${half} 0 0Z`;

function Crown({ count, working }: { count: number; working: boolean }) {
  return (
    <g data-mood={working ? "works" : "done"}>
      {crown(count).map((ray, i) => (
        <path
          key={i}
          className="corona-ray"
          data-strong={ray.strong || undefined}
          d={ray.path}
          style={{ "--late": `${-(i % 9) * 0.45}s` } as CSSProperties}
        />
      ))}
    </g>
  );
}

function Target({
  helper,
  place,
  of,
  runId,
}: {
  helper: RequestHelper;
  place: number;
  of: number;
  runId: string;
}) {
  const name = useHelperName();
  const line = useHelperLine();
  const open = useUi((s) => s.openHelpers);
  const { x, y, angle, length } = flames(of)[place]!;
  const a = (angle * Math.PI) / 180;
  return (
    <Tooltip
      multiline
      maw={280}
      events={{ hover: true, focus: true, touch: false }}
      label={
        <>
          <b>{name(helper)}</b>
          <br />
          {line(helper)}
        </>
      }
    >
      <UnstyledButton
        className="corona-target"
        style={{ left: `${x + (Math.cos(a) * length) / 2}%`, top: `${y + (Math.sin(a) * length) / 2}%` }}
        aria-label={`${name(helper)}: ${line(helper)}`}
        onClick={() => open(runId, helper.id)}
      />
    </Tooltip>
  );
}

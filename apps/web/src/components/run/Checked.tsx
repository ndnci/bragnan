"use client";

import { UnstyledButton } from "@mantine/core";
import { broken, hasPoints, type Check, type CheckPoint } from "@bragnan/client/check";
import {
  IconChevronDown,
  IconCircle,
  IconCircleCheck,
  IconCircleX,
  IconShieldCheck,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useId, useState } from "react";
import { Alert } from "@/components/Alert";
import { Notice } from "@/components/Notice";
import "./checked.css";

/**
 * The check of an answer before it is given (ADR-0237). While it works: a line that says so, which
 * unfolds what it is for and the points, with the ones that hold so far. Once
 * it is over: how many hold, unfolded with a click, and what is still not right, which is never folded.
 */
export function Checked({ check, done }: { check: Check | null; done: boolean }) {
  const t = useTranslations("selfCheck");
  if (check?.state === "unavailable") return done ? <Notice>{t("unavailable")}</Notice> : null;
  if (!hasPoints(check)) return null;
  return done ? <Result check={check} /> : <Progress check={check} />;
}

/** Folded: what it is about is one line, and its points are there for who wants them. */
function Progress({ check }: { check: Check }) {
  const t = useTranslations("selfCheck");
  const [open, setOpen] = useState(false);
  const id = useId();
  if (check.state === "listing" || check.state === "done") return null;
  const doing = t(`doing.${check.state}`);
  return (
    <section className="checked" data-testid="checked" data-state={check.state}>
      {/* Read aloud when it changes: what is inside of a button is not. */}
      <span className="sr-only" role="status">
        {doing}
      </span>
      <UnstyledButton
        className="work-log-head checked-head"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(!open)}
      >
        <IconShieldCheck size={15} stroke={1.8} aria-hidden="true" />
        <span data-live>{doing}</span>
        <IconChevronDown size={15} stroke={1.8} aria-hidden="true" />
      </UnstyledButton>
      <div id={id} hidden={!open} className="w-full">
        {open && <Points points={check.points} about={t("about")} />}
      </div>
    </section>
  );
}

function Result({ check }: { check: Check }) {
  const t = useTranslations("selfCheck");
  const [open, setOpen] = useState(false);
  const id = useId();
  const wrong = broken(check);
  const total = check.points.length;
  const Mark = wrong.length > 0 ? IconCircleX : IconCircleCheck;
  return (
    <section className="checked" data-testid="checked" data-state="done">
      {wrong.length > 0 && (
        <Alert color="orange" title={t("broken", { count: wrong.length })} className="w-full">
          <ul className="m-0 flex list-none flex-col gap-1.5 p-0">
            {wrong.map((p) => (
              <li key={p.text}>
                <Point point={p} />
              </li>
            ))}
          </ul>
        </Alert>
      )}
      <UnstyledButton
        className="work-log-head checked-head"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(!open)}
      >
        <Mark size={15} stroke={1.9} aria-hidden="true" data-mark={wrong.length > 0 ? "broken" : "holds"} />
        <span>
          {t("held", { count: total - wrong.length, total })}
          {check.corrections > 0 && ` · ${t("corrected", { count: check.corrections })}`}
        </span>
        <IconChevronDown size={15} stroke={1.8} aria-hidden="true" />
      </UnstyledButton>
      <div id={id} hidden={!open} className="w-full">
        {open && <Points points={check.points} />}
      </div>
    </section>
  );
}

function Points({ points, about }: { points: CheckPoint[]; about?: string }) {
  const t = useTranslations("selfCheck");
  const list = (
    <ul className="checked-points" aria-label={t("points")}>
      {points.map((p) => {
        const state = p.holds === null ? "todo" : p.holds ? "holds" : "broken";
        const Icon = { todo: IconCircle, holds: IconCircleCheck, broken: IconCircleX }[state];
        return (
          <li key={p.text} data-point={state}>
            <Icon size={17} stroke={1.8} aria-hidden="true" />
            <div className="min-w-0">
              <Point point={p} />
              <span className="sr-only"> ({t(`state.${state}`)})</span>
            </div>
          </li>
        );
      })}
    </ul>
  );
  if (!about) return list;
  return (
    <div className="flex flex-col gap-2">
      <p className="checked-about">{about}</p>
      {list}
    </div>
  );
}

/** Its words, and why it does not hold with what shows it. */
function Point({ point }: { point: CheckPoint }) {
  const t = useTranslations("selfCheck");
  return (
    <>
      <span dir="auto">{point.text}</span>
      {point.why && (
        <span className="checked-why" dir="auto">
          {point.why}
        </span>
      )}
      {point.quote && (
        <span className="checked-why" dir="auto">
          {t("quote", { quote: point.quote })}
        </span>
      )}
    </>
  );
}

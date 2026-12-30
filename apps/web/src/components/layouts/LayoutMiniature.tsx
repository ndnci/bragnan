"use client";

import "./miniature.css";
import { useDraggable } from "@dnd-kit/core";
import { useTranslations } from "next-intl";
import type { CSSProperties, ReactNode } from "react";
import { accentOf } from "@bragnan/client/accents";
import { useAccentChoice } from "@/lib/preferences";
import { accentVars } from "@/lib/accentVars";
import { FRAME, PHONE_FRAME, zonesOf, type Made } from "@/lib/layouts";

/** What a part of the home screen is a setting of: those that are moved. */
export type Part = "list" | "sphere" | "answer" | "box";
const PARTS: Record<string, Part> = { list: "list", sphere: "sphere", answer: "answer", box: "box" };

/** Where something is, as a share of the frame: from the side a text starts from. */
export function placed(
  [x = 0, y = 0, width = 0, height = 0]: readonly number[],
  phone = false,
): CSSProperties {
  const frame = phone ? PHONE_FRAME : FRAME;
  return {
    insetInlineStart: `${(x / frame.width) * 100}%`,
    top: `${(y / frame.height) * 100}%`,
    width: `${(width / frame.width) * 100}%`,
    height: `${(height / frame.height) * 100}%`,
  };
}

/**
 * The home screen as these settings arrange it, small, with a conversation made up for it. What it shows is said in
 * words beside it: nothing of it is read aloud. `movable`: its parts are dragged from there (LayoutEditor.tsx).
 */
export function LayoutMiniature({
  made,
  phone = false,
  rest = false,
  movable = false,
  children,
}: {
  made: Made;
  phone?: boolean;
  /** Before anything is asked. */
  rest?: boolean;
  movable?: boolean;
  children?: ReactNode;
}) {
  const mine = useAccentChoice().accent;
  const t = useTranslations("settings.layout.make.sample");
  const tr = useTranslations();
  const colour = made.colour === "mine" ? mine : accentOf(made.colour);
  const zones = zonesOf(made, { phone, rest });
  const asked = [t("firstAsked"), t("lastAsked")];
  const answers = [t("firstAnswer"), t("lastAnswer")];
  const isLast = (kind: string, i: number) => zones.slice(i + 1).every((z) => z.kind !== kind);
  const inside: Record<string, (last: boolean) => ReactNode> = {
    list: () =>
      [t("lastAsked"), t("listed1"), t("listed2"), t("listed3")].map((title, i) => (
        <span key={i} className="mini-card" data-current={i === 0 || undefined}>
          {title}
        </span>
      )),
    sphere: () => <span className="mini-orb" />,
    greeting: () => tr("presence.greeting"),
    question: (last) => <span>{asked[last ? 1 : 0]}</span>,
    steps: () => (
      <>
        <i />
        <i />
        <i />
        <span>{t("steps")}</span>
      </>
    ),
    brief: () => tr("thread.beside"),
    answer: (last) => (
      <>
        <b>Bragnan</b>
        <p>{answers[last ? 1 : 0]}</p>
        {last && <p>{t("lastAnswerMore")}</p>}
      </>
    ),
    box: () => (
      <>
        <span>{tr("composer.placeholder")}</span>
        <i />
      </>
    ),
  };
  return (
    <div
      className="mini"
      aria-hidden="true"
      data-phone={phone || undefined}
      data-text={made.text}
      data-density={made.density}
      data-fit={made.fit}
      data-flow={made.flow}
      style={accentVars(colour) as CSSProperties}
    >
      {zones.map(({ kind, at }, i) => {
        const last = isLast(kind, i);
        const part = movable && last ? PARTS[kind] : undefined;
        const content = inside[kind]?.(last);
        const where = placed(at, phone);
        return part ? (
          <Moved key={kind} part={part} kind={kind} style={where}>
            {content}
          </Moved>
        ) : (
          <div key={`${kind}${i}`} className="mini-zone" data-zone={kind} style={where}>
            {content}
          </div>
        );
      })}
      {children}
    </div>
  );
}

/** For the pointer alone: the choices beside do the same with the keyboard. */
function Moved({
  part,
  kind,
  style,
  children,
}: {
  part: Part;
  kind: string;
  style: CSSProperties;
  children: ReactNode;
}) {
  const { setNodeRef, listeners, isDragging } = useDraggable({ id: part });
  return (
    <div
      ref={setNodeRef}
      {...listeners}
      className="mini-zone mini-moved"
      data-zone={kind}
      data-part={part}
      data-held={isDragging || undefined}
      style={style}
    >
      {children}
    </div>
  );
}

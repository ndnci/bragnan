"use client";

import { CopyButton, Tooltip, UnstyledButton } from "@mantine/core";
import { useElementSize } from "@mantine/hooks";
import { layoutDiagram } from "@bragnan/client/diagram";
import type { ColorsView, DiagramView, GalleryView } from "@bragnan/client/views";
import { useTranslations } from "next-intl";
import { useId, useMemo, useState } from "react";
import { Carousel } from "../../pictures/Carousel";
import { Picture, type Shown, webPicture } from "../../pictures/Picture";
import { Viewer } from "../../pictures/Viewer";
import { Frame, useAnswer } from "./parts";

/** Boxes and arrows, in the theme's own lines. */
export function Diagram(view: DiagramView) {
  const t = useTranslations("views");
  const arrow = useId();
  const { ref, width: wide } = useElementSize<HTMLDivElement>();
  const drawn = useMemo(() => {
    const asked = layoutDiagram(view);
    // On a phone, what goes to the right and does not fit goes down instead.
    if (view.direction !== "right" || !wide || asked.width <= wide) return asked;
    return layoutDiagram({ ...view, direction: "down" });
  }, [view, wide]);
  const names = new Map(view.nodes.map((n) => [n.id, n.label]));
  return (
    <Frame title={view.title}>
      <div
        ref={ref}
        className="overflow-x-auto"
        tabIndex={0}
        role="group"
        aria-label={view.title ?? t("diagram")}
      >
        <svg
          viewBox={`-2 -2 ${drawn.width + 4} ${drawn.height + 4}`}
          width={drawn.width + 4}
          height={drawn.height + 4}
          className="view-diagram"
          aria-hidden="true"
          direction="ltr"
        >
          <defs>
            <marker
              id={arrow}
              viewBox="0 0 8 8"
              refX="7"
              refY="4"
              markerWidth="7"
              markerHeight="7"
              orient="auto"
            >
              <path d="M0 0L8 4L0 8Z" fill="var(--muted)" />
            </marker>
          </defs>
          {drawn.arrows.map((a, i) => (
            <path
              key={i}
              d={a.path}
              fill="none"
              stroke="var(--muted)"
              strokeWidth={1.4}
              markerEnd={`url(#${arrow})`}
            />
          ))}
          {drawn.boxes.map((b) => {
            const [cx, cy] = [b.x + b.width / 2, b.y + b.height / 2];
            const shape = { className: "view-box", "data-kind": b.kind };
            return (
              <g key={b.id}>
                {b.kind === "choice" ? (
                  <path
                    {...shape}
                    d={`M${cx} ${b.y}L${b.x + b.width} ${cy}L${cx} ${b.y + b.height}L${b.x} ${cy}Z`}
                  />
                ) : (
                  <rect
                    {...shape}
                    x={b.x}
                    y={b.y}
                    width={b.width}
                    height={b.height}
                    rx={b.kind === "start" || b.kind === "end" || b.kind === "person" ? b.height / 2 : 9}
                  />
                )}
                <text
                  x={cx}
                  y={cy - ((b.lines.length - 1) * 18) / 2}
                  textAnchor="middle"
                  dominantBaseline="central"
                >
                  {b.lines.map((line, i) => (
                    <tspan key={i} x={cx} dy={i === 0 ? 0 : 18}>
                      {line}
                    </tspan>
                  ))}
                </text>
              </g>
            );
          })}
          {drawn.arrows.map(
            (a, i) =>
              a.label && (
                <text
                  key={i}
                  x={a.x}
                  y={a.y}
                  textAnchor="middle"
                  dominantBaseline="central"
                  className="view-arrow-label"
                >
                  {a.label}
                </text>
              ),
          )}
        </svg>
        {/* The same thing in words, for who cannot see it. */}
        <ul className="sr-only">
          {view.links.map((l, i) => (
            <li key={i}>
              {names.get(l.from) ?? l.from} → {names.get(l.to) ?? l.to}
              {l.label ? ` (${l.label})` : ""}
            </li>
          ))}
        </ul>
      </div>
    </Frame>
  );
}

/** Pictures of Files or of pages; one press shows a picture as large as the window. */
export function Gallery({ title, items, layout }: GalleryView) {
  const t = useTranslations("views");
  const { id } = useAnswer();
  const [open, setOpen] = useState<number | null>(null);
  const pictures = items.map(({ file, image, caption, link }): Shown => ({
    file,
    src: image && id ? webPicture(id, image) : undefined,
    caption,
    link,
  }));
  return (
    <Frame title={title} bare>
      {layout === "carousel" ? (
        <Carousel pictures={pictures} onOpen={setOpen} label={title ?? t("picture")} />
      ) : (
        <ul className="view-gallery">
          {pictures.map((p, i) => (
            <li key={i}>
              <Picture picture={p} small onOpen={() => setOpen(i)} />
              {p.caption && <span className="text-xs text-muted">{p.caption}</span>}
            </li>
          ))}
        </ul>
      )}
      <Viewer pictures={pictures} at={open} onAt={setOpen} />
    </Frame>
  );
}

/** A palette: a press copies a colour. */
export function Colors({ title, items }: ColorsView) {
  const t = useTranslations("views");
  return (
    <Frame title={title}>
      <ul className="view-colors">
        {items.map((item, i) => (
          <li key={i}>
            <CopyButton value={item.color}>
              {({ copied, copy }) => (
                <Tooltip label={t(copied ? "copied" : "copyColor")}>
                  <UnstyledButton
                    onClick={copy}
                    aria-label={`${t("copyColor")}: ${item.label ?? item.color}`}
                    data-does={t(copied ? "copied" : "copyColor")}
                  >
                    <span aria-hidden="true" style={{ background: item.color }} />
                    {item.label && <span className="text-xs font-medium">{item.label}</span>}
                    <code>{item.color}</code>
                  </UnstyledButton>
                </Tooltip>
              )}
            </CopyButton>
          </li>
        ))}
      </ul>
    </Frame>
  );
}

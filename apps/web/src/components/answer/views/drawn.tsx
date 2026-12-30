"use client";

import { ActionIcon, CopyButton, Tooltip, UnstyledButton } from "@mantine/core";
import { useElementSize } from "@mantine/hooks";
import { layoutDiagram } from "@bragnan/client/diagram";
import { framed, mapLink, project, shades, type World } from "@bragnan/client/map";
import type { ColorsView, DiagramView, GalleryView, MapView } from "@bragnan/client/views";
import { IconExternalLink } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useEffect, useId, useMemo, useState } from "react";
import { Carousel } from "../../pictures/Carousel";
import { Picture, type Shown, webPicture } from "../../pictures/Picture";
import { Viewer } from "../../pictures/Viewer";
import { Frame, Line, useAnswer, useWrite } from "./parts";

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

/** Places on the world, drawn here: no map service learns what is looked at. */
export function MapOf({ title, points = [], countries = [], ...measure }: MapView) {
  const t = useTranslations("views");
  const locale = useLocale();
  const write = useWrite();
  const [world, setWorld] = useState<World | null>(null);
  useEffect(() => {
    let here = true;
    void import("@bragnan/client/world.json").then(
      (m) => here && setWorld(m.default as World),
      () => undefined,
    );
    return () => {
      here = false;
    };
  }, []);
  const names = useMemo(() => new Intl.DisplayNames(locale, { type: "region" }), [locale]);
  const placed = points.map((p) => ({ ...p, at: project(p.lat, p.lng) }));

  // The part of the world that matters, in the shape of the frame.
  const [x, y, width, height] = useMemo(() => framed(points, countries, world), [points, countries, world]);
  // Dots and names keep their size on the screen, whatever the part of the world and the width.
  const { ref, width: wide } = useElementSize<HTMLDivElement>();
  const unit = width / (wide || 640);

  const shade = shades(countries);
  const said = new Map(
    countries.map((c) => [
      c.code,
      [c.label ?? names.of(c.code), c.value !== undefined && write(c.value, measure)]
        .filter(Boolean)
        .join(": "),
    ]),
  );
  const fill = (code: string) => {
    const country = countries.find((c) => c.code === code);
    return country
      ? `color-mix(in srgb, var(--chart-1) ${Math.round(shade(country.value) * 100)}%, var(--surface))`
      : undefined;
  };

  return (
    <Frame title={title}>
      <div ref={ref}>
        <svg
          viewBox={`${x} ${y} ${width} ${height}`}
          className="view-map"
          role="group"
          aria-label={title ?? t("map")}
          strokeWidth={0.7 * unit}
        >
          {world &&
            Object.entries(world.shapes).map(([code, d]) =>
              said.has(code) ? (
                <Tooltip.Floating key={code} label={said.get(code)}>
                  <path d={d} style={{ fill: fill(code) }} role="img" aria-label={said.get(code)} />
                </Tooltip.Floating>
              ) : (
                <path key={code} d={d} />
              ),
            )}
          {world &&
            countries.map(({ code }) => {
              const dot = world.dots[code];
              return (
                dot && (
                  <Tooltip.Floating key={code} label={said.get(code)}>
                    <circle
                      cx={dot[0]}
                      cy={dot[1]}
                      r={5 * unit}
                      style={{ fill: fill(code) }}
                      role="img"
                      aria-label={said.get(code)}
                    />
                  </Tooltip.Floating>
                )
              );
            })}
          {placed.map((p, i) => (
            <Tooltip.Floating key={i} label={p.label}>
              <g className="view-point">
                <circle cx={p.at[0]} cy={p.at[1]} r={11 * unit} />
                <circle cx={p.at[0]} cy={p.at[1]} r={5 * unit} />
                {placed.length <= 12 && (
                  <text
                    x={p.at[0] + 9 * unit}
                    y={p.at[1] - 7 * unit}
                    fontSize={12 * unit}
                    strokeWidth={3 * unit}
                  >
                    {p.label}
                  </text>
                )}
              </g>
            </Tooltip.Floating>
          ))}
        </svg>
      </div>
      {points.length > 0 && (
        <ul className="view-places">
          {points.map((p, i) => (
            <li key={i}>
              <span className="min-w-0 flex-1">
                <strong className="font-medium">{p.label}</strong>
                {p.text && (
                  <span className="text-muted">
                    {" · "}
                    <Line>{p.text}</Line>
                  </span>
                )}
              </span>
              <Tooltip label={t("openMap")}>
                <ActionIcon
                  component="a"
                  href={mapLink(p)}
                  target="_blank"
                  rel="noopener noreferrer nofollow"
                  size="sm"
                  variant="subtle"
                  color="gray"
                  aria-label={`${t("openMap")}: ${p.label}`}
                  data-does={t("openMap")}
                >
                  <IconExternalLink size={14} aria-hidden="true" />
                </ActionIcon>
              </Tooltip>
            </li>
          ))}
        </ul>
      )}
      {countries.length > 0 && (
        <p className="m-0 mt-2 text-xs text-muted">
          {countries
            .slice(0, 12)
            .map((c) => said.get(c.code))
            .join(" · ")}
          {countries.length > 12 && "…"}
        </p>
      )}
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

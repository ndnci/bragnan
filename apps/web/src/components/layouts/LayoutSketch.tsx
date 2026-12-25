import "./layouts.css";
import { FRAME, PHONE_FRAME, type Layout, type Zone } from "@/lib/layouts";

/** What an arrangement looks like, drawn from its zones. Its name and its sentence say it in words. */
export function LayoutSketch({ layout, phone = false }: { layout: Layout; phone?: boolean }) {
  const { width, height } = phone ? PHONE_FRAME : FRAME;
  return (
    <svg
      className="layout-sketch"
      data-phone={phone || undefined}
      viewBox={`0 0 ${width} ${height}`}
      aria-hidden="true"
      focusable="false"
    >
      {layout.zones.map((zone, i) => (
        <Drawn key={i} {...zone} />
      ))}
    </svg>
  );
}

function Drawn({ kind, at }: Zone) {
  const [x = 0, y = 0, width = 0, height = 0] = at;
  if (kind === "sphere")
    return <circle data-zone={kind} cx={x + width / 2} cy={y + height / 2} r={Math.min(width, height) / 2} />;
  if (kind === "list") return <Rows kind={kind} at={at} each={5} gap={1.4} radius={1.2} />;
  if (kind === "answer")
    return (
      <>
        <rect data-zone={kind} x={x} y={y} width={width} height={height} rx={1.6} />
        <Rows kind="line" at={[x + 2, y + 1.8, width - 4, height - 2.6]} each={0.9} gap={1.1} radius={0.4} />
      </>
    );
  return <rect data-zone={kind} x={x} y={y} width={width} height={height} rx={Math.min(1.8, height / 2)} />;
}

/** As many rows as fit; the last line of a text is shorter. */
function Rows({ kind, at, each, gap, radius }: Zone & { each: number; gap: number; radius: number }) {
  const [x = 0, y = 0, width = 0, height = 0] = at;
  const count = Math.max(1, Math.floor((height + gap) / (each + gap)));
  return Array.from({ length: count }, (_, i) => (
    <rect
      key={i}
      data-zone={kind}
      x={x}
      y={y + i * (each + gap)}
      width={kind === "line" && i === count - 1 ? width * 0.6 : width}
      height={each}
      rx={radius}
    />
  ));
}

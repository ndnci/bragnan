"use client";

import { useComputedColorScheme } from "@mantine/core";
import { IconArrowsMaximize } from "@tabler/icons-react";
import { useLook } from "@/lib/layoutLook";
import { type Layout, pictureOf } from "@/lib/layouts";
import { Picture } from "../pictures/Picture";
import { LayoutMiniature } from "./LayoutMiniature";
import { LayoutSketch } from "./LayoutSketch";

/** What an arrangement looks like, in the colours in use: its picture, or a drawing for who prefers them and when this
 * build has none. */
export function LayoutPicture({
  layout,
  phone = false,
  name,
  onOpen,
}: {
  layout: Layout;
  phone?: boolean;
  /** Said by what enlarges it. */
  name?: string;
  onOpen?: () => void;
}) {
  const theme = useComputedColorScheme("dark");
  const { look } = useLook();
  const src = look === "pictures" ? pictureOf(layout.id, phone, theme) : undefined;
  // Nobody took a picture of one that somebody made: the same parts, arranged as it says.
  if (layout.made && look === "pictures") return <LayoutMiniature made={layout.made} phone={phone} />;
  if (!src) return <LayoutSketch layout={layout} phone={phone} />;
  return (
    <div className="layout-picture" data-phone={phone || undefined}>
      <Picture picture={{ src, caption: name }} onOpen={onOpen} />
      {onOpen && (
        <span className="layout-enlarge" aria-hidden="true">
          <IconArrowsMaximize size={14} />
        </span>
      )}
    </div>
  );
}

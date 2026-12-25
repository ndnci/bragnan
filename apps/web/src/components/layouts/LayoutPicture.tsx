"use client";

import { useComputedColorScheme } from "@mantine/core";
import { IconArrowsMaximize } from "@tabler/icons-react";
import { type Layout, pictureOf } from "@/lib/layouts";
import { Picture } from "../pictures/Picture";
import { LayoutSketch } from "./LayoutSketch";

/** What an arrangement looks like, in the colours in use: its picture, or a drawing when this build has none. */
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
  const src = pictureOf(layout.id, phone, theme);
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

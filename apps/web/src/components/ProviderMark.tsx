"use client";

import { IconFlask, IconServer } from "@tabler/icons-react";
import { useProviderCatalog } from "@/lib/api";
import { providerBrands } from "@/lib/brands";
import { ServiceMark } from "./BrandLogo";

/** The logo of a model provider, by its kind; an icon for a server of one's own. */
export function ProviderMark({ kind, size = 18 }: { kind: string; size?: number }) {
  const catalog = useProviderCatalog();
  const props = { size, stroke: 1.6, "aria-hidden": true, className: "shrink-0" } as const;
  if (kind === "fake") return <IconFlask {...props} />;
  if (!(kind in providerBrands)) return <IconServer {...props} />;
  const name = catalog.data?.find((c) => c.kind === kind)?.label ?? kind;
  return <ServiceMark brand={providerBrands[kind]} name={name} size={size} />;
}

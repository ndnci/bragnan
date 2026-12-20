import { IconDevices } from "@tabler/icons-react";
import { browserBrand } from "@/lib/brands";
import { BrandLogo } from "./BrandLogo";

/** A signed-in device: the logo of its browser when its name says one. */
export function DeviceIcon({ name, size }: { name: string | null | undefined; size: number }) {
  const brand = browserBrand(name);
  return (
    <span className="shrink-0 text-accent">
      {brand ? <BrandLogo brand={brand} size={size} /> : <IconDevices size={size} aria-hidden="true" />}
    </span>
  );
}

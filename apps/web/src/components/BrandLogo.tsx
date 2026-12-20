import { brandLogos, type Brand } from "@/lib/brandLogos";

/** The logo of a service, in the colour of the text around it. Its name is always written next to it. */
export function BrandLogo({ brand, size = 18 }: { brand: Brand; size?: number }) {
  return (
    <svg
      viewBox="0 0 24 24"
      width={size}
      height={size}
      fill="currentColor"
      aria-hidden="true"
      className="shrink-0"
    >
      <path d={brandLogos[brand]} />
    </svg>
  );
}

/** The logo of a service, or a tile with the first letter of its name when it has none here. */
export function ServiceMark({
  brand,
  name,
  size = 18,
}: {
  brand?: Brand | null;
  name: string;
  size?: number;
}) {
  if (brand) return <BrandLogo brand={brand} size={size} />;
  return (
    <span
      aria-hidden="true"
      style={{ width: size, height: size, fontSize: Math.round(size * 0.6) }}
      className="inline-grid shrink-0 place-items-center rounded-[5px] border border-line bg-surface-2 font-semibold leading-none"
    >
      {name.trim().charAt(0).toUpperCase()}
    </span>
  );
}

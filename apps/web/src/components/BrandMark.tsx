import { BASE } from "@/lib/history";

/** The Bragnan logo (docs/assets/brand; sizes made by scripts/brand-assets.mjs). */
export function BrandMark({ size = 30 }: { size?: number }) {
  return (
    // eslint-disable-next-line @next/next/no-img-element -- a fixed, pre-sized file: nothing to optimize
    <img src={`${BASE}/logo.png`} alt="" aria-hidden="true" width={size} height={size} className="shrink-0" />
  );
}

export function Brand() {
  return (
    <div className="flex items-center gap-2.5 text-[21px] font-[650] tracking-[-0.9px] max-sm:text-lg">
      <BrandMark />
      <span>
        bragnan<span className="text-accent">.</span>
      </span>
    </div>
  );
}

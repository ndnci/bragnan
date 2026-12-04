/** Bragnan mark: three interlaced orbits (original, CSS-only). */
export function BrandMark({ size = 27 }: { size?: number }) {
  return (
    <span
      aria-hidden="true"
      className="relative inline-grid place-items-center rounded-full border border-accent"
      style={{ width: size, height: size, transform: "rotate(-30deg)" }}
    >
      <span
        className="absolute rounded-full border border-accent"
        style={{ width: size * 0.37, height: size * 0.85 }}
      />
      <span
        className="absolute rounded-full border border-accent"
        style={{ width: size * 0.37, height: size * 0.85, transform: "rotate(60deg)" }}
      />
    </span>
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

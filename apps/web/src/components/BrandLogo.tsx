import { brandLogos, type Brand } from "@/lib/brandLogos";

/** The logo of a service, in the colour of the text around it. Its name is always written next to it. */
export function BrandLogo({ brand, size = 18 }: { brand: Brand; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="currentColor" aria-hidden="true">
      <path d={brandLogos[brand]} />
    </svg>
  );
}

import { useFormatter } from "next-intl";

/** Sizes, as the language writes them. */
export function useSizes() {
  const format = useFormatter();
  return {
    /** From bytes, in megabytes. */
    mb: (bytes: number) =>
      format.number(bytes / 2 ** 20, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 }),
    /** From megabytes, in gigabytes. */
    gb: (mb: number) =>
      format.number(mb / 1024, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 }),
  };
}

export function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

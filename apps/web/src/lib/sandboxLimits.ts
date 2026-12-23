import type { SandboxFeatures } from "./api";

/** The limits of the code sandbox (ADR-0133): one setting of the instance each, shown while its feature is on. */
export const LIMIT_GROUPS = [
  { unit: "sandbox_programs", needs: null },
  { unit: "sandbox_workshops", needs: "workshop" },
  { unit: "sandbox_builds", needs: "app_builds" },
] as const satisfies readonly { unit: string; needs: keyof SandboxFeatures | null }[];

/** A field that belongs to one feature inside a group everyone sees. */
export const FIELD_NEEDS: Record<string, keyof SandboxFeatures> = { browser_memory_mb: "browser" };

/** What is open at the same time, and the memory each one may take. */
const TOGETHER: Record<string, string> = { runs: "run_memory_mb", workshops: "workshop_memory_mb" };

/** What is left to Bragnan, its database and the system: a quarter of the memory. */
const SHARE = 0.75;

/** What a field shows and how it is typed. */
export const kindOf = (key: string) =>
  key.endsWith("_mb") ? "memory" : key.endsWith("_cpus") ? "processors" : "count";

/**
 * The limits with which everything open at the same time would take more memory than this server has to
 * give. What it recommends is never one of them.
 */
export function tooMuch(
  values: Record<string, number>,
  recommended: Record<string, number>,
  memoryMb: number,
): string[] {
  const room = memoryMb * SHARE;
  const over = Object.entries(TOGETHER).flatMap(([count, each]) =>
    (values[count] ?? 0) * (values[each] ?? 0) > room ? [count, each] : [],
  );
  for (const alone of ["browser_memory_mb", "build_memory_mb"])
    if ((values[alone] ?? 0) > room) over.push(alone);
  return over.filter((key) => (values[key] ?? 0) > (recommended[key] ?? 0));
}

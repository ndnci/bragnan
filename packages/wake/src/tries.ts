/** How long to wait before trying again after a failure; `null`: no more, the person decides. */
export function nextTry(failures: number): number | null {
  return [2_000, 10_000, 60_000][failures - 1] ?? null;
}

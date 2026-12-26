/** What is typed on the phone, as the value a cell keeps. */

/** A number as people write it, with a comma or a point; undefined when it is not one. */
export function numberOf(text: string): number | null | undefined {
  const said = text.replace(/\s/g, "").replace(",", ".");
  if (!said) return null;
  return /^-?(\d+\.?\d*|\.\d+)$/.test(said) ? Number(said) : undefined;
}

const two = (n: number) => String(n).padStart(2, "0");

/** The day and the hour of an instant, on this phone's clock. */
export function partsOf(instant: string): { day: string; time: string } {
  const at = new Date(instant);
  if (Number.isNaN(at.getTime())) return { day: "", time: "" };
  return {
    day: `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}`,
    time: `${two(at.getHours())}:${two(at.getMinutes())}`,
  };
}

/** The other way round; null without a day, undefined when the hour is not one. */
export function instantOf(day: string, time: string): string | null | undefined {
  if (!day) return null;
  const said = /^(\d{1,2})[:h.]?(\d{2})?$/.exec(time.trim() || "00:00");
  const [hour, minute] = [Number(said?.[1]), Number(said?.[2] ?? 0)];
  if (!said || hour > 23 || minute > 59) return undefined;
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y!, m! - 1, d, hour, minute).toISOString();
}

// The pictures taken on this day of earlier years (ADR-0304), put together by year for the web and the phone.

import type { Schemas } from "@bragnan/sdk";

export interface YearOfMemories {
  year: string;
  /** How many years ago. */
  ago: number;
  /** The ids of its files. */
  files: string[];
}

/** The last year first, as the server gives them. Around a New Year, last month is a year of its own: it is one year ago at least. */
export function yearsOf(pictures: readonly Schemas["PictureMemory"][], today: string): YearOfMemories[] {
  const years = new Map<string, string[]>();
  for (const { file, taken_on } of pictures) {
    const year = taken_on.slice(0, 4);
    years.set(year, [...(years.get(year) ?? []), file.id]);
  }
  return [...years].map(([year, files]) => ({
    year,
    ago: Math.max(1, Number(today.slice(0, 4)) - Number(year)),
    files,
  }));
}

import { useFormatter } from "next-intl";

/** How the use of the machine is said, on its screen and in the widget of a page. */
export const toneOf = (percent: number) => (percent >= 90 ? "red" : percent >= 75 ? "yellow" : "accent");
export const share = (used: number, total: number) => (total > 0 ? (used / total) * 100 : 0);

export function useSize() {
  const format = useFormatter();
  return (bytes: number) =>
    bytes < 2 ** 30
      ? format.number(bytes / 2 ** 20, { style: "unit", unit: "megabyte", maximumFractionDigits: 0 })
      : format.number(bytes / 2 ** 30, { style: "unit", unit: "gigabyte", maximumFractionDigits: 1 });
}

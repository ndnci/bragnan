// The arrangements of the home screen (ADR-0156), and the pictures this version of the web app has of them.

export * from "@bragnan/client/layouts";

/** Those this version of the app has a picture of: `classic`, `phone-classic`. */
export const PICTURED: ReadonlySet<string> = new Set(
  (process.env.NEXT_PUBLIC_LAYOUT_PICTURES ?? "").split(",").filter(Boolean),
);

/** The picture of an arrangement, taken from this version of the app; without one it is drawn. */
export function pictureOf(id: string, phone: boolean, theme: "light" | "dark", pictured = PICTURED) {
  const name = phone ? `phone-${id}` : id;
  return pictured.has(name)
    ? `${process.env.NEXT_PUBLIC_BASE_PATH ?? ""}/layouts/${name}-${theme}.webp`
    : undefined;
}

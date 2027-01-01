/**
 * Whether a file is of the kinds a field takes, written as the `accept` of a page: `.csv`, `image/*`, `application/json`. Nothing
 * written takes everything.
 */
export function accepts(accept: string | undefined, mime: string, name: string): boolean {
  const kinds = (accept ?? "")
    .split(",")
    .map((kind) => kind.trim().toLowerCase())
    .filter(Boolean);
  if (kinds.length === 0) return true;
  const type = (mime.split(";")[0] ?? "").trim().toLowerCase();
  const called = name.toLowerCase();
  return kinds.some((kind) =>
    kind.startsWith(".")
      ? called.endsWith(kind)
      : kind === "*/*" || (kind.endsWith("/*") ? type.startsWith(kind.slice(0, -1)) : type === kind),
  );
}

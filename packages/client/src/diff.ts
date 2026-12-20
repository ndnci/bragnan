/** What changed between two texts, line by line: the longest lines in common stay. */
export interface DiffLine {
  kind: "same" | "added" | "removed";
  text: string;
}

/** Past this, lines are no longer matched: everything is removed, then added. */
const MAX_CELLS = 4_000_000;

export function diffLines(before: string, after: string): DiffLine[] {
  const a = before.split("\n");
  const b = after.split("\n");
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let end = 0;
  while (end < a.length - start && end < b.length - start && a[a.length - 1 - end] === b[b.length - 1 - end])
    end++;
  const same = (lines: string[]): DiffLine[] => lines.map((text) => ({ kind: "same", text }));
  const removed = a.slice(start, a.length - end);
  const added = b.slice(start, b.length - end);
  return [...same(a.slice(0, start)), ...changed(removed, added), ...same(a.slice(a.length - end))];
}

function changed(a: string[], b: string[]): DiffLine[] {
  const out: DiffLine[] = [];
  const width = b.length + 1;
  const matched = a.length * b.length <= MAX_CELLS;
  // How many lines are in common from each place of both to their ends.
  const common = new Uint16Array(matched ? (a.length + 1) * width : 0);
  if (matched)
    for (let i = a.length - 1; i >= 0; i--)
      for (let j = b.length - 1; j >= 0; j--)
        common[i * width + j] =
          a[i] === b[j]
            ? common[(i + 1) * width + j + 1]! + 1
            : Math.max(common[(i + 1) * width + j]!, common[i * width + j + 1]!);
  let [i, j] = [0, 0];
  while (i < a.length && j < b.length) {
    if (matched && a[i] === b[j]) {
      out.push({ kind: "same", text: a[i]! });
      i++;
      j++;
    } else if (!matched || common[(i + 1) * width + j]! >= common[i * width + j + 1]!)
      out.push({ kind: "removed", text: a[i++]! });
    else out.push({ kind: "added", text: b[j++]! });
  }
  for (; i < a.length; i++) out.push({ kind: "removed", text: a[i]! });
  for (; j < b.length; j++) out.push({ kind: "added", text: b[j]! });
  return out;
}

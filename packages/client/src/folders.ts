/** Full paths ("Docs / Inner") of folders, sorted, for folder pickers. */
export function folderPaths(
  folders: { id: string; name: string; parent_id?: string | null }[],
): { value: string; label: string }[] {
  const byId = new Map(folders.map((d) => [d.id, d]));
  const path = (id: string): string => {
    const parts: string[] = [];
    let cur = byId.get(id);
    for (let i = 0; cur && i < 64; i += 1) {
      parts.unshift(cur.name);
      cur = cur.parent_id ? byId.get(cur.parent_id) : undefined;
    }
    return parts.join(" / ");
  };
  return folders
    .map((d) => ({ value: d.id, label: path(d.id) }))
    .sort((a, b) => a.label.localeCompare(b.label));
}

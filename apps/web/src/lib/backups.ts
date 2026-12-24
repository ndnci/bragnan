/** When a backup of the instance was made, from the name the installer gave its file. */
export function backupTime(file: string): string {
  const [, y, mo, d, h, mi, s] = /^bragnan-(\d{4})(\d\d)(\d\d)T(\d\d)(\d\d)(\d\d)Z/.exec(file) ?? [];
  return y ? `${y}-${mo}-${d}T${h}:${mi}:${s}Z` : new Date(0).toISOString();
}

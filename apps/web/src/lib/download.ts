/** Saves text as a file on this device. */
export function download(name: string, text: string, type: string) {
  // Spreadsheets take a CSV for the alphabet of the computer unless it starts with this mark.
  const url = URL.createObjectURL(new Blob([type === "text/csv" ? "\ufeff" : "", text], { type }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name.replace(/[\\/:*?"<>|]/g, "-");
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

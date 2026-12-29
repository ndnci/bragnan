/** Something typed that a new page would lose. The message box keeps its own text. */
export function writing(): boolean {
  if (document.querySelector("[data-holds-files]")) return true;
  const fields = document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(
    "[role=dialog] input:not([type=checkbox], [type=radio]), [role=dialog] textarea, [role=dialog] [contenteditable=true]",
  );
  return [...fields].some((f) => !f.readOnly && (f.value ?? f.textContent ?? "").trim() !== "");
}

/**
 * What an approval is about, for a card that has the name of the action already: the description begins
 * with that name, for the places that show nothing else (a chat).
 */
export function whatIsAsked(title: string, summary: string): string {
  if (summary === title) return "";
  return summary.startsWith(`${title}:`) ? summary.slice(title.length + 1).trim() : summary;
}

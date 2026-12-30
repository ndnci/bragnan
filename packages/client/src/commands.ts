/**
 * What a message that begins with a slash does (`contracts/commands.json`): the list the web and the phone show while it
 * is written. A path or a fraction stays a message.
 */
import contract from "../../../contracts/commands.json";
import { fold } from "./table";

export type Place = "web" | "phone" | "terminal" | "chat";

interface Known {
  name: string;
  where: string[];
  with?: string[];
  alone?: boolean;
}

/** All that can be written after the slash in this place, in the order of the list: "deep", "private", "private blank"… */
export const commandsOf = (place: Place): string[] =>
  (contract.commands as Known[])
    .filter((c) => c.where.includes(place))
    .flatMap((c) => [
      ...(c.alone === false ? [] : [c.name]),
      ...(c.with ?? []).map((more) => `${c.name} ${more}`),
    ]);

export interface Named {
  /** What is written after the slash. */
  words: string;
  /** Its name in the person's language, by which it is found too. */
  title: string;
}

const after = (text: string): string | null =>
  text.startsWith("/") && !text.includes("\n") ? text.slice(1).toLowerCase() : null;

/** Those that what is written so far may become; none for a message. */
export function matching<T extends Named>(text: string, commands: readonly T[]): T[] {
  const written = after(text);
  if (written === null) return [];
  const words = written.trim();
  const found = commands.filter((c) => c.words.startsWith(written) || (words !== "" && c.words === words));
  if (found.length > 0 || words.length < 2) return found;
  const said = fold(words);
  return commands.filter((c) =>
    fold(c.title)
      .split(/\s+/)
      .some((_, i, all) => all.slice(i).join(" ").startsWith(said)),
  );
}

/** The command a message begins with, once something else follows it, and that something. */
export function taken<T extends Named>(
  text: string,
  commands: readonly T[],
): { command: T; rest: string } | null {
  if (!text.startsWith("/") || matching(text, commands).length > 0) return null;
  const written = text.slice(1);
  const command = commands
    .filter(({ words }) => written.toLowerCase().startsWith(words) && /^\s/.test(written.slice(words.length)))
    .sort((a, b) => b.words.length - a.words.length)[0];
  return command ? { command, rest: written.slice(command.words.length).trimStart() } : null;
}

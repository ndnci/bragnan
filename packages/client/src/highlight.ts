import { common, createLowlight } from "lowlight";

/** A piece of code and what it is (`keyword`, `string`…), for a client to colour its own way. */
export interface CodeToken {
  text: string;
  scope?: string;
}

/** Past this, colours cost more than they help. */
const MAX_CHARS = 60_000;

const lowlight = createLowlight(common);

type Node = ReturnType<typeof lowlight.highlight>["children"][number];

/**
 * Code cut into coloured pieces, or null for a language we do not know: it is never guessed, a
 * wrong guess colours prose at random. Kept apart from the package's entry: it is heavy, and only
 * an answer with code needs it.
 */
export function highlight(text: string, lang: string): CodeToken[] | null {
  const name = lang.toLowerCase();
  if (!name || text.length > MAX_CHARS || !lowlight.registered(name)) return null;
  const tokens: CodeToken[] = [];
  const walk = (nodes: Node[], scope?: string) => {
    for (const node of nodes) {
      if (node.type === "text") {
        const last = tokens[tokens.length - 1];
        if (last && last.scope === scope) last.text += node.value;
        else tokens.push(scope ? { text: node.value, scope } : { text: node.value });
      } else if (node.type === "element") {
        const name = (node.properties.className as string[] | undefined)?.[0];
        walk(node.children as Node[], name?.replace(/^hljs-/, "") ?? scope);
      }
    }
  };
  walk(lowlight.highlight(name, text).children);
  return tokens;
}

/** The checks people write themselves (ADR-0212): the ready ones to start from. */

export interface CheckExample {
  id: "ours" | "night" | "alone" | "words" | "numbers";
  /** The actions it looks at; none: all of them. */
  tools: readonly string[];
  code: string;
  /** An action to try it on. */
  trial: { tool: string; args: Record<string, unknown>; result: string };
}

const MAIL = { to: ["ana@example.com"], subject: "Hello", body: "See you on Monday." };

export const CHECK_EXAMPLES: readonly CheckExample[] = [
  {
    id: "ours",
    tools: ["mail_send", "addresses_send"],
    code: `const OURS = ["example.org"];

function before(action) {
  const to = [action.args.to, action.args.cc, action.args.bcc].flat().filter(Boolean);
  const other = to.find((address) => {
    const domain = address.split("@").pop().replace(">", "").trim().toLowerCase();
    return !OURS.includes(domain);
  });
  if (other) return refuse(other);
}
`,
    trial: { tool: "mail_send", args: MAIL, result: "" },
  },
  {
    id: "night",
    tools: [],
    code: `const FROM = "22:00";
const UNTIL = "07:00";

function before(action) {
  const { time } = action.now;
  const night = time >= FROM || time < UNTIL;
  if (night && action.effect === "external") return ask(time);
}
`,
    trial: { tool: "mail_send", args: MAIL, result: "" },
  },
  {
    id: "alone",
    tools: [],
    code: `function before(action) {
  if (action.by_itself && action.effect !== "read") return ask();
}
`,
    trial: { tool: "create_task", args: { title: "Call the garage" }, result: "" },
  },
  {
    id: "words",
    tools: [],
    code: `const WORDS = ["Project Falcon"];

function before(action) {
  if (action.effect !== "external") return;
  const sent = JSON.stringify(action.args).toLowerCase();
  const word = WORDS.find((w) => sent.includes(w.toLowerCase()));
  if (word) return refuse(word);
}
`,
    trial: { tool: "mail_send", args: { ...MAIL, body: "News of Project Falcon." }, result: "" },
  },
  {
    id: "numbers",
    tools: ["mail_read", "read_file", "drive_read"],
    code: `function after(action, result) {
  return result.replace(/\\b\\d(?:[ -]?\\d){11,18}\\b/g, "[…]");
}
`,
    trial: { tool: "read_file", args: {}, result: "Card 4242 4242 4242 4242, order 1207." },
  },
];

/** What somebody typed as the arguments of an action: an object, or nothing when it is not one. */
export function argsOf(text: string): Record<string, unknown> | null {
  if (!text.trim()) return {};
  try {
    const value: unknown = JSON.parse(text);
    return typeof value === "object" && value !== null && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

// What the API promises to answer, read from its OpenAPI document. The app stores the answer of a
// write as if the server had sent it, so the demo must answer in the same shape: a half answer
// breaks the screen that reads it (ADR-0047).

export type Item = Record<string, unknown>;

export interface Schema {
  $ref?: string;
  type?: string | string[];
  properties?: Record<string, Schema>;
  required?: string[];
  items?: Schema;
  enum?: unknown[];
  oneOf?: Schema[];
  anyOf?: Schema[];
  allOf?: Schema[];
}

interface Documented {
  responses: Record<string, { content?: Record<string, { schema?: Schema }> }>;
  requestBody?: { content?: Record<string, { schema?: Schema }> } | null;
}

/** The part of an OpenAPI document the demo reads. */
export interface ApiDocument {
  paths: Record<string, Record<string, unknown>>;
  components: { schemas: Record<string, Schema> };
}

/** One operation of the API, found from a request. */
export interface Operation {
  /** `PUT /api/v1/tools/{name}/policy`. */
  name: string;
  template: string;
  params: Record<string, string>;
  /** The status of a success. */
  status: number;
  /** What a success answers, `null` when it has no JSON body. */
  answer: Schema | null;
}

const METHODS = ["get", "post", "put", "patch", "delete"];

export function isItem(v: unknown): v is Item {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

function typesOf(s: Schema): string[] {
  return s.type === undefined ? [] : Array.isArray(s.type) ? s.type : [s.type];
}

export class Contract {
  private readonly operations: (Omit<Operation, "params"> & { method: string; match: RegExp })[] = [];

  constructor(private readonly doc: ApiDocument) {
    for (const [template, methods] of Object.entries(doc.paths)) {
      const source = template.replace(/[.*+?^$()|[\]\\]/g, "\\$&").replace(/\{(\w+)\}/g, "(?<$1>[^/]+)");
      for (const method of METHODS) {
        const documented = methods[method] as Documented | undefined;
        if (!documented) continue;
        const success = Object.entries(documented.responses).find(([code]) => code.startsWith("2"));
        if (!success) continue;
        this.operations.push({
          method: method.toUpperCase(),
          name: `${method.toUpperCase()} ${template}`,
          template,
          match: new RegExp(`^${source}$`),
          status: Number(success[0]),
          answer: success[1].content?.["application/json"]?.schema ?? null,
        });
      }
    }
    // `/tasks/calendar` before `/tasks/{id}`: the path written out wins.
    this.operations.sort((a, b) => a.template.split("{").length - b.template.split("{").length);
  }

  find(method: string, path: string): Operation | null {
    for (const { method: m, match, ...op } of this.operations) {
      const found = m === method ? match.exec(path) : null;
      if (!found) continue;
      const params = Object.entries(found.groups ?? {}).map(([k, v]) => [k, decodeURIComponent(v)]);
      return { ...op, params: Object.fromEntries(params) as Record<string, string> };
    }
    return null;
  }

  /** Every operation of some methods, by name (`POST /api/v1/tasks`). */
  names(methods: string[]): string[] {
    return this.operations.filter((o) => methods.includes(o.method)).map((o) => o.name);
  }

  /** The path of the read that answers what this operation answers (`PUT …/policy` → `/tools`). */
  readOf(op: Operation): string | null {
    const ref = op.answer?.$ref;
    if (!ref) return null;
    for (const read of this.operations) {
      if (read.method !== "GET" || read.answer?.$ref !== ref) continue;
      const names = [...read.template.matchAll(/\{(\w+)\}/g)].map((m) => m[1]!);
      if (!names.every((n) => n in op.params)) continue;
      return read.template.replace(/\{(\w+)\}/g, (_, n: string) => encodeURIComponent(op.params[n]!));
    }
    return null;
  }

  schema(name: string): Schema {
    return { $ref: `#/components/schemas/${name}` };
  }

  private resolve(s: Schema): Schema {
    let at = s;
    while (at.$ref) at = this.doc.components.schemas[at.$ref.split("/").pop()!] ?? {};
    return at;
  }

  /** The fields of an object, those of its parts included. */
  fields(schema: Schema): { properties: Record<string, Schema>; required: string[] } {
    const s = this.resolve(schema);
    const parts = (s.allOf ?? []).map((p) => this.fields(p));
    return {
      properties: Object.assign({}, ...parts.map((p) => p.properties), s.properties) as Record<
        string,
        Schema
      >,
      required: [...parts.flatMap((p) => p.required), ...(s.required ?? [])],
    };
  }

  /** What a list is made of. */
  element(schema: Schema): Schema | undefined {
    return this.resolve(schema).items;
  }

  /** What a field holds before anyone fills it: nothing where that is allowed, else an empty value. */
  blank(schema: Schema): unknown {
    const s = this.resolve(schema);
    const types = typesOf(s);
    if (types.includes("null")) return null;
    const choices = s.oneOf ?? s.anyOf;
    if (choices) {
      return choices.some((c) => typesOf(this.resolve(c)).includes("null")) ? null : this.blank(choices[0]!);
    }
    if (s.enum) return s.enum[0];
    if (types.includes("array")) return [];
    if (types.includes("string")) return "";
    if (types.includes("boolean")) return false;
    if (types.includes("integer") || types.includes("number")) return 0;
    const { properties } = this.fields(s);
    return Object.fromEntries(Object.entries(properties).map(([k, p]) => [k, this.blank(p)]));
  }

  /**
   * An answer with every field the API promises now: one recorded before a field was there gets it empty,
   * for a screen that reads it.
   */
  completed(schema: Schema, value: unknown): unknown {
    const s = this.resolve(schema);
    if (Array.isArray(value)) return s.items ? value.map((v) => this.completed(s.items!, v)) : value;
    if (!isItem(value)) return value;
    const choices = s.oneOf ?? s.anyOf;
    if (choices) {
      const objects = choices.filter((c) => !typesOf(this.resolve(c)).includes("null"));
      // Several shapes: nothing says which one it is.
      return objects.length === 1 ? this.completed(objects[0]!, value) : value;
    }
    const { properties, required } = this.fields(s);
    const out: Item = {};
    for (const [k, v] of Object.entries(value)) out[k] = properties[k] ? this.completed(properties[k], v) : v;
    for (const k of required) if (out[k] === undefined && properties[k]) out[k] = this.blank(properties[k]);
    return out;
  }

  /** The values the schema knows and accepts, out of what was sent. */
  known(schema: Schema, input: Item): Item {
    const { properties } = this.fields(schema);
    return Object.fromEntries(
      Object.entries(input).filter(([k, v]) => {
        const p = Object.hasOwn(properties, k) ? properties[k] : undefined;
        return p !== undefined && v !== undefined && this.problem(p, v) === null;
      }),
    );
  }

  /** Where a value departs from its schema, or `null` when it is what the API promises. */
  problem(schema: Schema, value: unknown, at = "answer"): string | null {
    const s = this.resolve(schema);
    const choices = s.oneOf ?? s.anyOf;
    if (choices) {
      const said = choices.map((c) => this.problem(c, value, at));
      return said.includes(null) ? null : (said.at(-1) ?? null);
    }
    const types = typesOf(s);
    if (value === null) return types.includes("null") || types.length === 0 ? null : `${at} is null`;
    if (s.enum && !s.enum.includes(value)) return `${at} is ${JSON.stringify(value)}`;
    if (types.includes("array")) {
      if (!Array.isArray(value)) return `${at} is not a list`;
      for (const [i, v] of value.entries()) {
        const p = s.items ? this.problem(s.items, v, `${at}[${i}]`) : null;
        if (p) return p;
      }
      return null;
    }
    if (types.includes("string")) return typeof value === "string" ? null : `${at} is not text`;
    if (types.includes("boolean")) return typeof value === "boolean" ? null : `${at} is not yes or no`;
    if (types.includes("integer") || types.includes("number")) {
      return typeof value === "number" ? null : `${at} is not a number`;
    }
    const { properties, required } = this.fields(s);
    if (Object.keys(properties).length === 0) return null;
    if (!isItem(value)) return `${at} is not an object`;
    for (const k of required) if (value[k] === undefined) return `${at}.${k} is missing`;
    for (const [k, p] of Object.entries(properties)) {
      const found = value[k] === undefined ? null : this.problem(p, value[k], `${at}.${k}`);
      if (found) return found;
    }
    return null;
  }
}

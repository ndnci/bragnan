import { describe, expect, it } from "vitest";
import { partFields } from "@bragnan/client/tableChart";
import { chosenField, lacks } from "./tableLooks";
import type { Field, FieldKind } from "./tables";

const field = (key: string, kind: FieldKind) => ({ id: key, key, name: key, kind, options: {} }) as Field;

describe("the looks of a table", () => {
  const fields = [field("name", "text"), field("paid", "checkbox"), field("stage", "choice")];

  it("take the first column that suits when the one of the view is gone", () => {
    expect(chosenField(partFields(fields), "stage")?.key).toBe("stage");
    expect(chosenField(partFields(fields), "deleted")?.key).toBe("stage");
    expect(chosenField([], "stage")).toBeUndefined();
  });

  it("say which column they lack", () => {
    expect(lacks("grid", [])).toBeNull();
    expect(lacks("columns", fields)).toBeNull();
    expect(lacks("columns", [field("name", "text")])).toBe("choice");
    expect(lacks("calendar", fields)).toBe("date");
    expect(lacks("chart", [field("price", "money")])).toBe("part");
  });
});

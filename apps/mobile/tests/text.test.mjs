// Every text of the app is in its font: a screen that takes React Native's own `Text` would be in another.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import assert from "node:assert/strict";

const root = join(import.meta.dirname, "..");
const files = ["app", "src"].flatMap((folder) =>
  readdirSync(join(root, folder), { recursive: true })
    .filter((name) => /\.tsx?$/.test(name))
    .map((name) => join(folder, name)),
);

test("texts come from ui/Text", () => {
  const plain = files.filter((file) => {
    if (file === join("src", "ui", "Text.tsx")) return false;
    const [, names = ""] =
      /import \{([^}]*)\} from "react-native";/.exec(readFileSync(join(root, file), "utf8")) ?? [];
    return names.split(",").some((name) => ["Text", "TextInput"].includes(name.trim()));
  });
  assert.deepEqual(plain, []);
});

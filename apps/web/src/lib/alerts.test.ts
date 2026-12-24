import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import { expect, it } from "vitest";

/** A paragraph or a block in the colour of a warning or an error, or that says it is one. */
const BY_HAND =
  /<(p|div|section)\b[^>]*?(\btext-(danger|warn|red-\d+|orange-\d+|yellow-\d+)\b|role="alert")/g;
/** The mark of a warning drawn beside a text; the one of an `Alert` is given to it, and has its colour. */
const MARKS = /<Icon(Alert\w+|Exclamation\w+)\b[^>]*?\btext-(danger|warn|red-\d+|orange-\d+|yellow-\d+)\b/g;

/**
 * Written before the rule, with how many each has: it only goes down. A message becomes an `Alert`, and its line here
 * goes away or gets the number that is left.
 */
const BEFORE: Record<string, number> = {
  "components/Composer.tsx": 1,
  "components/Guide.tsx": 1,
  "components/panels/ApisSettings.tsx": 4,
  "components/panels/DomainsSettings.tsx": 1,
  "components/panels/DrivesSettings.tsx": 1,
  "components/panels/EmbeddingsSettings.tsx": 4,
  "components/panels/McpSettings.tsx": 2,
  "components/panels/ModelsSettings.tsx": 3,
  "components/panels/OutgoingSettings.tsx": 2,
  "components/panels/PermissionsSettings.tsx": 1,
  "components/panels/ProviderSharing.tsx": 2,
  "components/panels/SandboxSettings.tsx": 1,
  "components/panels/SecuritySettings.tsx": 1,
  "components/panels/ServerSettings.tsx": 1,
  "components/panels/StorageMigration.tsx": 1,
  "components/panels/StorageSettings.tsx": 1,
  "components/panels/UpdatesSettings.tsx": 4,
  "components/panels/VoiceSettings.tsx": 2,
  "components/panels/agentImport/ImportCards.tsx": 1,
  "components/panels/apps/PythonAppsCard.tsx": 1,
  "components/panels/automations/Editor.tsx": 1,
  "components/panels/files/FileDetails.tsx": 1,
  "components/panels/files/Sorting.tsx": 1,
  "components/panels/localModels/Download.tsx": 1,
  "components/panels/memory/Documents.tsx": 1,
  "components/panels/memory/Knowledge.tsx": 1,
  "components/panels/server/ServerActionModal.tsx": 1,
  "components/panels/server/ServerJob.tsx": 1,
  "components/run/RunSpeech.tsx": 1,
};

function byHand(dir: string, root = dir): [string, number][] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry): [string, number][] => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return byHand(path, root);
    if (!entry.name.endsWith(".tsx")) return [];
    const text = readFileSync(path, "utf8");
    const found = [...text.matchAll(BY_HAND), ...text.matchAll(MARKS)].length;
    return found ? [[relative(root, path), found]] : [];
  });
}

it("what went wrong or needs care is said in the Alert of Mantine (AGENTS.md, Alerts)", () => {
  const added = byHand(join(__dirname, "..")).filter(([file, found]) => found > (BEFORE[file] ?? 0));
  expect(added).toEqual([]);
});

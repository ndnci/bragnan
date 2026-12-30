import { readdirSync, readFileSync } from "node:fs";
import { join, relative } from "node:path";
import en from "@bragnan/i18n/messages/en.json";
import { expect, it } from "vitest";
import { ASKED } from "./useSure";

/** An action whose name says that something goes away, ends or is taken back. */
const TAKES_AWAY =
  /\b(cancel|clear|close|decline|del|delete|disable|disconnect|forget|leave|logout|regenerate|remove|restore|revoke|rotate|stop|uninstall|unlink|unshare)\w*\.mutate(Async)?\(/gi;

/** Not asked first, how many, and why (AGENTS.md, Confirmations). */
const AT_ONCE: Record<string, [number, string]> = {
  "app/connect/page.tsx": [1, "a code nobody used, thrown away when the page closes"],
  "components/AskProgress.tsx": [1, "stops an answer being written"],
  "components/Header.tsx": [2, "signs out of this device"],
  "components/Inbox.tsx": [1, "puts a notification away"],
  "components/Presence.tsx": [1, "stops an answer being written"],
  "components/Search.tsx": [1, "stops a search nobody waits for any more"],
  "components/composer/ModelChip.tsx": [1, "back to the default model"],
  "components/composer/ModelPicker.tsx": [1, "back to the default model"],
  "components/pages/AskTile.tsx": [1, "stops an answer being written"],
  "components/run/Proposal.tsx": [1, "says no to a proposal: nothing changes"],
  "components/run/RunSpeech.tsx": [1, "back to the default model"],
  "components/panels/ApisSettings.tsx": [1, "says no to a proposal: nothing changes"],
  "components/panels/ComputersSettings.tsx": [1, "a code nobody used, thrown away when the window closes"],
  "components/panels/DevicePairing.tsx": [1, "a code nobody used, thrown away when the window closes"],
  "components/panels/EmbeddingsSettings.tsx": [1, "its own window asks first"],
  "components/panels/FeatureWishes.tsx": [
    1,
    "says no to a request: nothing changes, and it can be asked again",
  ],
  "components/panels/ImportSsh.tsx": [1, "a key nobody used, thrown away for the one of the other way"],
  "components/panels/McpProposal.tsx": [1, "says no to a proposal: nothing changes"],
  "components/panels/MyAddresses.tsx": [1, "its own window asks first"],
  "components/panels/NotificationsSettings.tsx": [1, "a switch: one click turns it on again"],
  "components/panels/SandboxMachines.tsx": [1, "its own window asks first, with the password"],
  "components/panels/SecuritySettings.tsx": [2, "its own window asks first, with the password"],
  "components/panels/SettingsPanel.tsx": [1, "signs out of this device"],
  "components/panels/apps/AppSettings.tsx": [1, "its own window asks first"],
  "components/panels/apps/DraftDetails.tsx": [1, "its own window asks first"],
  "components/panels/apps/SkillsView.tsx": [1, "puts back a skill that was removed"],
  "components/panels/backups/GoBack.tsx": [1, "its own window asks first, with the password"],
  "components/panels/files/Rows.tsx": [2, "takes a file or a folder out of the trash"],
  "components/panels/localModels/Download.tsx": [1, "asked by the button; puts a failed download away"],
  "components/panels/localModels/Installed.tsx": [1, "its own window asks first"],
  "components/panels/memory/KeptFolders.tsx": [
    1,
    "its own window asks first, with what to do with its documents",
  ],
  "components/panels/memory/Knowledge.tsx": [1, "its own window asks first"],
  "components/panels/memory/Memories.tsx": [1, "its own window asks first, with words to type"],
  "components/panels/options/OptionForm.tsx": [1, "its own window asks first, with the password"],
  "components/panels/tasks/Proposals.tsx": [1, "says no to a proposal: nothing changes"],
  "components/panels/tables/CopyState.tsx": [1, "puts away what a copy said: the table stays"],
  "components/panels/tables/ImportState.tsx": [1, "puts away what an import said: the table stays"],
  "components/panels/tasks/TaskWork.tsx": [1, "stops the work on a task, which one click begins again"],
  "components/panels/training/RobotDetails.tsx": [1, "asked by the card it is in"],
  "components/panels/training/TeachingDetails.tsx": [1, "asked by the card it is in"],
  "components/panels/training/TrainingDetails.tsx": [1, "asked by the card it is in"],
};

/** How many of these actions of a file are not asked in the lines before them. */
function atOnce(text: string): number {
  return [...text.matchAll(TAKES_AWAY)].filter(({ index }) => {
    // The fourteen lines before it, or less when a button starts in them.
    const before = text.slice(0, index).split("\n").slice(-15).join("\n");
    const own = before.slice(Math.max(0, before.lastIndexOf("onClick=")));
    return !/\bconfirmAction\(|\bsure\(/.test(own);
  }).length;
}

function files(dir: string): string[] {
  return readdirSync(dir, { recursive: true, encoding: "utf8" }).filter((file) => file.endsWith(".tsx"));
}

it("an action that one click does not undo is asked first (AGENTS.md, Confirmations)", () => {
  const root = join(__dirname, "..");
  const found = files(root)
    .map(
      (file) => [relative(root, join(root, file)), atOnce(readFileSync(join(root, file), "utf8"))] as const,
    )
    .filter(([, count]) => count > 0);
  const known = Object.entries(AT_ONCE).map(([file, [count]]) => [file, count]);
  expect(Object.fromEntries(found)).toEqual(Object.fromEntries(known));
});

it("every question has its words", () => {
  expect(Object.keys(ASKED)).toEqual(Object.keys(en.confirms));
});

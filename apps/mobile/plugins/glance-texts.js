/**
 * The words of the widgets and of the watch, in every language, from the catalogs of the app
 * (packages/i18n/messages/mobile, `glance` and `watch`). Phones read them from files of their own, which the native projects are
 * made with: written at each prebuild, never kept in the repository. They follow the language of the phone, as its other widgets do.
 */
const { withDangerousMod } = require("expo/config-plugins");
const { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } = require("node:fs");
const { join } = require("node:path");

const MESSAGES = join(__dirname, "../../../packages/i18n/messages/mobile");

/** The languages of the app, and what it says in each. */
function catalogs() {
  return readdirSync(MESSAGES)
    .filter((f) => f.endsWith(".json"))
    .sort()
    .map((f) => [f.replace(".json", ""), JSON.parse(readFileSync(join(MESSAGES, f), "utf8"))]);
}

const snake = (key) => key.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);

/** A file of Android's: what is between braces is given in its order. */
function androidStrings(texts) {
  const line = ([key, text]) => {
    const said = text
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/\\/g, "\\\\")
      .replace(/(['"])/g, "\\$1")
      .replace(/\{\w+\}/g, "%1$s");
    return `  <string name="glance_${snake(key)}">${said}</string>`;
  };
  return `<resources>\n${Object.entries(texts).map(line).join("\n")}\n</resources>\n`;
}

/** A file of Apple's. The key of a text that is given something says so, as SwiftUI looks for it. */
function appleStrings(texts) {
  const quoted = (s) => `"${s.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;
  const line = ([key, text]) => {
    if (!/\{\w+\}/.test(text)) return `${quoted(key)} = ${quoted(text)};`;
    return `${quoted(`${key} %@`)} = ${quoted(text.replace(/\{\w+\}/g, "%@"))};`;
  };
  return `${Object.entries(texts).map(line).join("\n")}\n`;
}

const write = (folder, name, text) => {
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, name), text);
};

function writeAndroid(project) {
  const res = join(project, "app/src/main/res");
  for (const [language, said] of catalogs()) {
    // English is what every other language falls back to.
    write(
      join(res, language === "en" ? "values" : `values-${language}`),
      "glance.xml",
      androidStrings(said.glance),
    );
  }
}

function writeApple(targets) {
  for (const [target, part] of [
    ["widgets", "glance"],
    ["watch", "watch"],
  ]) {
    const folder = join(targets, target);
    for (const old of readdirSync(folder).filter((f) => f.endsWith(".lproj"))) {
      rmSync(join(folder, old), { recursive: true });
    }
    for (const [language, said] of catalogs()) {
      const place = language === "zh" ? "zh-Hans" : language;
      write(join(folder, `${place}.lproj`), "Localizable.strings", appleStrings(said[part]));
    }
  }
}

module.exports = function withGlanceTexts(config) {
  const android = withDangerousMod(config, [
    "android",
    (c) => {
      writeAndroid(c.modRequest.platformProjectRoot);
      return c;
    },
  ]);
  return withDangerousMod(android, [
    "ios",
    (c) => {
      writeApple(join(c.modRequest.projectRoot, "targets"));
      return c;
    },
  ]);
};
Object.assign(module.exports, { androidStrings, appleStrings });

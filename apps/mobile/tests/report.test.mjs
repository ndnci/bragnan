// The report of an offensive answer: what it holds, and what the person is told (ADR-0248).
import assert from "node:assert/strict";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { test } from "node:test";
import {
  ANSWER_LENGTH,
  beginning,
  COMMENT_LENGTH,
  REASONS,
  reportOf,
  sendReport,
  systemOf,
} from "../src/report/content.ts";

const said = {
  reason: "hate",
  comment: "  It insults people.  ",
  answer: null,
  appVersion: "1.4.0",
  system: "Android 16",
  language: "en",
};

test("a report holds what was chosen and nothing else", () => {
  assert.deepEqual(reportOf(said), {
    reason: "hate",
    comment: "It insults people.",
    appVersion: "1.4.0",
    system: "Android 16",
    language: "en",
  });
  assert.equal("comment" in reportOf({ ...said, comment: "  " }), false);
  assert.equal(reportOf({ ...said, answer: "Its text" }).answer, "Its text");
});

test("a long text is cut, never in the middle of a character", () => {
  assert.equal(beginning("ab😀", 3), "ab");
  assert.equal(beginning("ab😀", 4), "ab😀");
  const long = reportOf({ ...said, comment: "c".repeat(5000), answer: "a".repeat(50_000) });
  assert.equal(long.comment.length, COMMENT_LENGTH);
  assert.equal(long.answer.length, ANSWER_LENGTH);
});

test("the system is a name and numbers, or the name alone", () => {
  assert.equal(systemOf("android", "16"), "Android 16");
  assert.equal(systemOf("ios", "26.1"), "iOS 26.1");
  assert.equal(systemOf("android", "Baklava"), "Android");
});

/** A site that answers with this status, or with nothing. */
async function site(status) {
  const got = [];
  const server = createServer(async (request, response) => {
    let body = "";
    for await (const part of request) body += part;
    got.push({ method: request.method, headers: request.headers, body: JSON.parse(body) });
    response.writeHead(status).end();
  }).listen(0, "127.0.0.1");
  await once(server, "listening");
  return { url: `http://127.0.0.1:${server.address().port}/reports`, got, stop: () => server.close() };
}

test("it is sent once, as it was shown, with nothing about the person", async () => {
  const to = await site(204);
  const report = reportOf(said);
  assert.equal(await sendReport(to.url, report), "sent");
  to.stop();
  assert.equal(to.got.length, 1);
  assert.equal(to.got[0].method, "POST");
  assert.deepEqual(to.got[0].body, report);
  assert.equal(to.got[0].headers.authorization, undefined);
  assert.equal(to.got[0].headers.cookie, undefined);
});

test("what was not sent is said", async () => {
  for (const [status, told] of [
    [429, "many"],
    [422, "failed"],
    [500, "failed"],
  ]) {
    const to = await site(status);
    assert.equal(await sendReport(to.url, reportOf(said)), told);
    to.stop();
  }
  const gone = await site(204);
  gone.stop();
  assert.equal(await sendReport(gone.url, reportOf(said)), "failed");
});

test("every reason has its words, and a build without an address shows nothing", () => {
  const root = join(import.meta.dirname, "..");
  const words = JSON.parse(
    readFileSync(join(root, "../../packages/i18n/messages/mobile/en.json"), "utf8"),
  ).report;
  assert.deepEqual(Object.keys(words.reasons), [...REASONS]);
  assert.match(
    readFileSync(join(root, "src/ui/answer/ReportAnswer.tsx"), "utf8"),
    /if \(!REPORTS\) return null;/,
  );
});

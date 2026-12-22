import { expect, it } from "vitest";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { locales } from "./index";

const messages = join(__dirname, "..", "messages");
const file = join(messages, "shared", "mobile.json");

type Texts = Record<string, unknown>;

interface Web {
  tools: { names: Record<string, string> };
  run: { steered: string; approval: { outsideContent: string; unknownAddress: string }; atLimit: Texts };
  composer: Texts & { attachments: Texts; voice: Texts };
  requestLimits: Texts;
  modelChoice: Texts;
  voice: Texts & { modes: Texts };
  presence: { state: Record<string, string>; speech: { approvals: string } };
  hologram: { label: string };
  guide: Record<"next" | "back" | "done" | "leave" | "progress", string> & {
    tour: Record<"sphere" | "inbox" | "composer", { title: string; body: string }>;
  };
}

/** These keys of a part of the catalog. */
const only = (texts: Texts, keys: string) => Object.fromEntries(keys.split(" ").map((k) => [k, texts[k]]));

/**
 * The texts of the web app that the phone app says too: the names of the tools, why an action asks,
 * what the sphere is doing, everything a message can be sent with, and the steps of the guide that are
 * the same.
 * Their catalogs are too big for a phone, and a second translation could say something else.
 */
function shared() {
  return Object.fromEntries(
    locales.map((locale) => {
      const web = JSON.parse(readFileSync(join(messages, `${locale}.json`), "utf8")) as Web;
      const { outsideContent, unknownAddress } = web.run.approval;
      const { next, back, done, leave, progress, tour } = web.guide;
      return [
        locale,
        {
          tools: web.tools.names,
          approval: { outsideContent, unknownAddress },
          presence: { state: web.presence.state, approvals: web.presence.speech.approvals },
          hologram: web.hologram.label,
          steered: web.run.steered,
          atLimit: only(web.run.atLimit, "why more change conclude hint hintOwn hintCost"),
          composer: {
            ...only(
              web.composer,
              "attach remove stopping steer steerPlaceholder uploading stopReading tooLong model modelOffInstance modelOffHere modelLoading research researchHint researchOff budget",
            ),
            attachments: only(
              web.composer.attachments,
              "list viewNamed remove removeTitle removeBody insert insertNamed insertTooLong pastedText see characters cut tooMany",
            ),
            voice: only(web.composer.voice, "label starting transcribing finish cancel elapsed nothing"),
          },
          limits: only(
            web.requestLimits,
            "title help amount amountIn amountHelp noBudget invalidAmount time timeHelp noTime save chip",
          ),
          models: only(
            web.modelChoice,
            "title intro introFailover none currentInfo pickFirst forNext forAll useSettings chip",
          ),
          voice: {
            ...only(web.voice, "conversation conversationHint conversationNeeds provider"),
            ...only(web.voice.modes, "localHint providerHint providerMissing"),
          },
          guide: {
            next,
            back,
            done,
            leave,
            progress,
            sphereTitle: tour.sphere.title,
            composerTitle: tour.composer.title,
            inboxTitle: tour.inbox.title,
            inbox: tour.inbox.body,
          },
        },
      ];
    }),
  );
}

// After a change to one of these texts: pnpm --filter @bragnan/i18n shared:write
it("the phone app has the same texts as the web app", () => {
  const now = shared();
  if (process.env.WRITE_SHARED) {
    mkdirSync(join(messages, "shared"), { recursive: true });
    writeFileSync(file, `${JSON.stringify(now, null, 2)}\n`);
  }
  expect(JSON.parse(readFileSync(file, "utf8"))).toEqual(now);
});

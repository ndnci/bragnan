# ADR-0248: An offensive answer reported from the phone

- Status: Accepted (2026-12-29)
- Uses: ADR-0129 (the demo of the phone app), ADR-0237 (saying what is not liked in an answer)

## Context

Both stores ask an app with a chatbot for a way to report offensive content to its developer without leaving the app: the policy of Google
Play on AI-generated content, and guideline 1.2 of the App Store. **What was not good?** (ADR-0237) is something else: it asks the
assistant again, on the instance, and nobody outside reads it.

The app talks to the instance of the person and to nobody else. Who publishes the app does not know the instances it is paired with, and must not learn
them. A report through the instance would tell them which one it is, would need every instance to be up to date, and would not work in the
demo, which has none.

## Decision

**A flag under each finished answer, "Report this answer"**, on its card and on the screen that shows it whole. The person picks a reason, may write a
comment, and may add the text of the answer, which is off at first. The next step shows everything that will leave, line by line, and
only its button sends.

**What it holds is fixed**: the reason, the comment, the text of the answer when asked for, the version of the app, the system of the phone
and the language. Nothing says who the person is, which instance they use, which conversation or which model. The comment holds 1,000 characters at most and the
answer 8,000: what is longer is cut, and the app says so before.

**Straight from the phone to who publishes the app**, over HTTPS, without cookie nor token. The instance and the assistant hear nothing of it. The demo sends
it the same way, since it is where a person who reviews the app finds an answer.

**Sent once.** A failure is said, with what to do, and the report stays on the screen. Nothing is tried again by itself, nor kept on the phone.

**The address belongs to the build**: `BRAGNAN_ANSWER_REPORTS_URL`, in `apps/mobile/app.config.ts`. The official app has the one of its site. A build with another
`BRAGNAN_APP_ID` has none, and shows no flag: its reports are not ours to receive.

**On the phone only.** The web app and the terminal are the software of the person who runs the instance, without a store and without a publisher in between. They
have nobody to report to.

## Consequences

- An address that receives reports takes `POST` with this JSON, and answers any 2xx when it has it, 429 when a network sent too many: `reason` (`hate`,
  `sexual`, `violence`, `danger`, `false`, `other`), `comment` and `answer` when there is one, `appVersion`, `system`, `language`.
- The privacy page of the publisher says what a report holds and how long it is kept, and the answers given to the stores count it as data sent by choice.
- Without the instance or an address to write to, nobody can answer the person, and the screen promises no reply.
- The reasons are shared with the site that receives them: one is added there first, and none is renamed.

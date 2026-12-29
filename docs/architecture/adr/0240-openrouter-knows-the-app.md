# ADR-0240: OpenRouter knows which app asks

- Status: accepted
- Date: 2026-12-29

## Context

OpenRouter lists the apps that use it, with a public page and rankings made from their real use. People find assistants there. An app is
listed when its requests say its website in `HTTP-Referer` ([app attribution](https://openrouter.ai/docs/app-attribution), read on
2026-12-29). Bragnan only sent a title, which makes no page. People host Bragnan themselves to keep their lives private, so
anything it says elsewhere has to be known, and small.

## Decision

- Requests with an OpenRouter key carry three headers: `X-OpenRouter-Title: Bragnan`, `HTTP-Referer` with the website of the project, and
  `X-OpenRouter-Categories: personal-agent`. They are constants of the build, **never the address of the instance, nor anything of the person**.
- **On by default, with a switch on each OpenRouter service** (`names_app`). What is sent is written where the service is added, not
  in a page of settings. Off, none of the three is sent.
- **The website is given when the published images are built** (`BRAGNAN_PROJECT_URL`), as the other addresses of the project. A build of one's own
  sends the title only and makes no page.
- No other service is told which app it is.

## Consequences

- An instance already connected to OpenRouter sends them after its update. The changelog says so, with where to turn it off.
- OpenRouter's documentation says that these headers expose nothing sensitive. It does not say in so many words whether an account could ever be
  named beside an app: whoever minds has the switch.
- Counting starts with the first request: a page made by mistake is only taken away by OpenRouter's support.

## Not chosen

- **Off by default, with a question**: one more question for something that says nothing about the person.
- **`X-OpenRouter-App-Visibility: hidden`**: it is for an app used by a single account.

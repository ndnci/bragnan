# ADR-0217: Health data comes as a summary of each day, and stays with models at home

- Status: Accepted (2026-12-26)
- Uses: ADR-0146 (what is chosen on one phone), ADR-0171 (the phone as a tool), ADR-0192 and ADR-0216 (sources that are only read)

## Context

People ask how they slept or whether they move enough. The answer is in the health app of their phone, which no server can ask: only an app on the phone can
read it, after the person said yes there. Health data is also what people least want to see travel, and both stores have rules about it. Apple does not let
an app give it to a third party that is not a health or fitness service, even with the person's permission. An online model is such a third party.

## Decision

### The phone sends a summary of each day

The app reads Health (HealthKit) or Health Connect and sends one line for each day: steps, minutes asleep, heart rate, weight, workouts. Sums and averages are
made on the phone, by the system itself where it can, since it knows when two devices tell the same steps. Measures, places and routes never leave it. The
server refuses anything that is not a figure in a plausible range or a workout's name in one word, so that no sentence reaches the model through it.

It reads only while the app is open. Reading in the background needs more permissions of both systems, and would only bring the figures some hours earlier.

### Only models at home, unless the person says otherwise

`read_health` is offered to a request only when every model that may answer it, including those that take over after a failure, is on the person's own network
(`routing::is_local`). The executor decides it from the models of the request, before the first one is called. A tool that is not offered cannot be talked into
anything.

A person can allow online models for their own data (`health_online`). The screen names the services that would get it and asks to confirm. The
assistant cannot change this setting. What comes from an iPhone stays out even then: the variant of the tool leaves those days out and says so.

### Not among other sources

It is not put in the memory nor among the documents, whose embeddings may be made online. It is not offered to other apps through Bragnan's MCP server, nor in
private conversations that know nothing of the person.

### Not a doctor

The tool tells the model to say what the figures show and not what illness they would mean. Averages are made by the server: a model that averages thirty nights makes
mistakes.

## Consequences

- Off by default, sensitive and experimental. No real phone was read yet.
- The Android app now needs Android 8: Health Connect does not go below.
- Two more native modules, `react-native-health-connect` and `@kingstinct/react-native-healthkit` (which brings Nitro). Expo Go has neither: the screen says it.
- An answer already given is part of its conversation. An online model used there later reads it, and an online voice that speaks it hears it. The guide says so.
- Publishing the app asks for a declaration on both stores (Play's health apps form, Apple's review of HealthKit). Play names general assistants among the apps it
  looks at closely.
- An iPhone never says that the person refused. The app can only say that nothing came, and where to look.

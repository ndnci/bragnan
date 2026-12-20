# ADR-0091: Sandbox features stay off, and the assistant asks for the one it needs

Status: Accepted, amended by [ADR-0097](0097-modes.md) · Date: 2026-12-20

Amends ADR-0045 (who turns features on, and when the browser image is downloaded) and ADR-0090 (the
limits of a workshop).

## Context
Internet access for programs, the browser, apps in Rust and workshops are off when Bragnan is
installed. That is the safe choice: each one opens something. But an assistant that cannot read a web
page or install a converter looks broken, and nothing told people why. The tools of a feature that is
off are not offered (ADR-0045), so the model did not know that they exist, and the person had to guess
that a switch was waiting in Administration.

Turning everything on at installation would answer the request and lose the point: most instances
would run with more open than they use. It would also cost: a browser image of 2.5 GB, and containers
whose limits were the same on a server of 2 GB and on one of 64.

## Decision

### Off by default, one approval away
- The model is told which features are off, in one line, and gets one tool for them, `request_feature`.
  It exists only while something is off.
- The tool is critical: it is asked **every time**, and no permission or profile can answer for the
  person. The request names the feature, what it opens for everyone, and the assistant's reason.
- **An administrator's approval is the decision.** The feature is turned on for the instance with the
  administrator's own rights, its image is downloaded, and the same request goes on with the new tools.
- **Anyone else's approval sends a request** to the administrators, who are notified and answer in one
  click. The person is told of the answer. One request per person and feature waits at a time.
- The code sandbox itself is not installed this way. That changes what runs on the server, and stays in
  Administration → Server, behind a recent sign-in.

ADR-0045 said that the assistant has no tool to change features. The rule behind it stands: what the
model writes never changes what the model may do. Only an administrator's answer does, the database
refuses anyone else's, and every change is in the audit log.

### Nothing left to set on the server
- The installer names the browser image, as it does for the build and workshop images. The controller
  downloads it when the browser is turned on and removes it when it is turned off.
- The installer opens the controller's list of sites (`BRAGNAN_SANDBOX_EGRESS_ALLOW=*`) when it is
  empty. Internet access stays off until the switch is on, and the sites are chosen beside the switch.
  A list set on the server is kept, and the app cannot go beyond it.

### Limits that follow the server
- Limits left empty are worked out from the server's memory and processors
  ([the table](../../operations/sandbox.md#limits-that-follow-the-server)): open workshops never take
  more than half of the memory together, and a small server keeps one small workshop.
- These are limits, not reservations. Containers of the sandbox therefore give way first: fewer
  processor shares than Bragnan, no swap, and the first that Linux stops when memory runs out.
- No image is downloaded when less than 5 GB would stay free.

## Alternatives considered
- **Everything on at installation.** Rejected: more open than needed, for everyone, without a decision.
- **Turning a feature on for one person or one request.** Features say what a server offers, and share
  its memory and its images. What a person's assistant may do is already decided by the approvals and by
  My Bragnan → Permissions.
- **Letting an administrator allow the tool once and for all.** Rejected: a page the assistant reads
  could then have every feature turned on.

## Consequences
- A web page or an email can make the model ask for a feature. It shows as a request naming the
  feature, and nothing changes until an administrator approves it. The reason is the model's text: the
  request says so, and what the feature opens is written by Bragnan.
- Installs updated with the installer get `*` as the controller's list if theirs was empty. Nothing
  opens by itself: internet access for programs stays as it was in the app.

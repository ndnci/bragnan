# ADR-0125: The count of installations

- Status: accepted
- Date: 2026-12-22

## Context

Bragnan sent nothing to the people who make it, and said so in its README. They did not know whether ten or ten thousand
people ran it, nor which old versions were still in use when a correction had to be written. Pulls of the images say nothing: one
server pulls many times, and mirrors pull for many.

Other projects were blamed for silent measurement, for fingerprints made from the hardware, and for sending to an analytics company. Those that ask
first, send little and say what they send were not.

## Decision

**Two values, once a week**: a random number made for this only, and the version. No country, no size, no count of people: each would
be useful, and each would make the next one easier to add. The receiver keeps a hash of the number and days, not times, and no network
address.

**Asked, with yes as the suggested answer.** The installer asks in the terminal, the setup assistant asks where there was no
terminal, and Administration asks once on instances that were there before. `--yes` answers yes to every question of the installer, this one
included; it prints what will be sent, and `--no-count` refuses. **Until someone answers, nothing leaves**: an update never turns it on.

**The screen shows the message itself**, with the real number, where it goes and when it last left.

**The address is built into the published images**, as the release list is. A build of one's own, a fork, an instance in development,
test or demo mode, and one that a hosting service runs have none, and cannot be counted even with a yes.

**The installer's answer is a starting value**, not a lock: other variables set on the server make a setting read-only in the app, but a
choice about oneself has to be easy to take back. Saying no draws another number.

**Not the update check.** That request already reaches the publisher of the list, and counting it in silence would have needed no code here. It would
also have been what this decision is against.

**A proof with each message (amended in 0.10.0).** Anyone can send a random number, and no method proves that a message comes from a
real installation without identifying it. So inventing them is made expensive instead: with the number and the version go the week and a
`proof`, a value for which the SHA-256 of `bragnan-install:1:<id>:<version>:<week>:<proof>` begins with 22 zero bits
(`bragnan_core::install_proof`). A server finds it in a few seconds, once a week; somebody who invents installations pays that for each of
them, each week. The receiver counts a number only once it came in two different weeks, limits how many new ones an address brings, and
shows its people the bursts. It keeps no address for that: the limit lives in memory. Messages of older versions, without a proof, are
counted apart.

**And when the version changed (amended on 2027-01-01).** A week is too long to know who still runs a version with a security hole. The
worker looks every hour: when the version that runs is not the one that was sent last, it sends the same message at once, under the same
number. The receiver writes the new version on the installation it knows: no new one appears. A message that does not arrive is tried
again the next day, as before. What is sent is the same, so those who agreed are not asked again; every text that says when it leaves was
changed, and the changelog says it.

## Consequences

- The README, the data retention page and the settings file no longer say that nothing is ever sent; they say what is, and that it is asked.
- The count is low: refusals, unanswered questions, and servers without a way out are missing. It is a floor, not a total.
- A server restored from a backup on a second machine is counted once.
- A receiver that is down costs nothing: one try a day, without a notice to anyone.

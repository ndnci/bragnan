# ADR-0199: Versions of a conversation

- Status: Accepted (2026-12-26), completed on 2026-12-31 (launching a message again as it was)
- Completes: ADR-0094 (the cards of the requests), ADR-0116 (topics by themselves)
- Uses: ADR-0157 (features and their switches)

## Context

A message that was badly said leaves an answer that misses the point, and everything asked afterwards carries it along. Saying it again below
does not help: the model reads both, and the wrong turn keeps its weight. Deleting the request loses what may have been worth keeping.

## Decision

**A message asked again opens another version of the conversation.** The message goes back to the composer, whole: its words, its files, deep
research, thinking, budget and time, with everything a message can be given, the voice and the model included. What was being written there
waits, and is back once the message has left or is let go. The new request sees what was said before that message, and nothing of what followed. The first version stays as it is. Arrows under the message go from one to the other, and
the conversation goes on from the version on screen, on every device.

**A version is a branch of requests, not a copy.** `request_branches` says from which version it parted, and when. A request belongs to the
branch it was asked in; a version is made of the requests of its branch, and of those of the branches it comes from, up to the moment each
parted. The first version of all has no row: nothing changes for a conversation where no message was changed, nor for those that were there before.
Every version of one message parts at the same moment, whichever of them was changed: there are three versions of one message, not a version of a
version.

**The topic is at one version**: that of the last request asked in it, or the one the person went back to since (`runs.chosen_at`). A request
that Bragnan files in a topic by itself joins the version that topic is at.

**What was done is not undone.** Files, tasks, messages sent and memories stay, whichever version is on screen: they happened. The composer says
so while a message is changed.

**Only one's own words, once the answer is over.** What an automation, a task or a service asked is not a message. A request at work is
stopped first: two answers to the same message would act twice.

The topic of the message and its privacy are kept. Its files and its limits too, unless the request says that it is whole (`as_sent`): the
composers of the web and of the phone showed them, and what the person took away stays away. The terminal only sends words. The switch is `edit_messages`, on by default: nothing leaves the server that
would not have left it with a new message. Turned off, no message can be changed, and the versions that exist can still be read.

**A message is launched again as it was**, without anybody writing "go on" or sending it a second time (2026-12-31). `POST /runs/{id}/retry` has two ways:

- *Where it was*: a request that failed or that the person stopped is the same one again. It keeps the results it had, reads that an action was
  interrupted when one was, and writes its answer whole. What it had begun to write goes. An action nobody knows the end of is not done again
  by itself: the model is told to look first.
- *From the beginning* (`anew`): the same message, its files and its limits, as another version. This is the only way for a request that was
  answered, since it has nothing to go on with. It needs `edit_messages`; without it, the apps send the message a second time, as they did before.

The web, the phone, the terminal (`bragnan requests retry`) and the chat apps (`/retry`) choose the way from how the request ended, and
the menu of the message offers both when both are possible.

## Not done

- Memories are not kept apart by version. A fact said in the first version is still true in the second one, most of the time; the person removes
  it from Memory, like any other, when it is not.
- The assistant cannot change a message of the person, nor choose a version: these are their words.
- Versions are not compared side by side. Several answers to the same message, from several models, are another feature.

## Consequences

- Whatever reads the messages of a conversation in order reads one version: `versions::path` gives its branches.
- A request moved to another topic leaves the versions of its message; those asked after it stay where they are.
- A deleted request leaves its branch, and what was asked after it stays in the same version.

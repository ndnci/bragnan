//! Puts a conversation together from what the other agent recorded, in the order it was recorded.
//! Tools and reasoning wait for the answer they led to, and go with it.

use std::collections::HashMap;

use time::OffsetDateTime;

use super::{
    Aside, Attachment, Conversation, Extra, MAX_CONTENT, Message, Role, Step, mask, pieces, step_text,
    title_of, trimmed,
};

/// Where a step is, to give it its result later.
#[derive(Clone, Copy)]
enum At {
    Waiting(usize),
    Message(usize, usize),
}

#[derive(Default)]
pub struct Turns {
    messages: Vec<Message>,
    /// What was done since the last answer.
    waiting: Extra,
    since: Option<OffsetDateTime>,
    calls: HashMap<String, At>,
    pub aside: Aside,
}

impl Turns {
    fn masked(&mut self, text: &str) -> String {
        let (text, hidden) = mask(text);
        self.aside.masked += hidden;
        text
    }

    fn push(&mut self, role: Role, text: &str, at: Option<OffsetDateTime>, extra: Extra) {
        let text = self.masked(trimmed(text));
        let mut extra = Some(extra);
        let parts = pieces(&text, MAX_CONTENT);
        let last = parts.len() - 1;
        for (i, text) in parts.into_iter().enumerate() {
            self.messages.push(Message {
                role,
                text,
                at,
                // The pictures of a person's message come with its first part, the work behind an
                // answer with its last.
                extra: if (role == Role::User && i == 0) || (role == Role::Agent && i == last) {
                    extra.take().unwrap_or_default()
                } else {
                    Extra::default()
                },
            });
        }
    }

    /// What was done and never followed by words: it is shown on its own.
    fn settle(&mut self) {
        let extra = std::mem::take(&mut self.waiting);
        let since = self.since.take();
        if extra.steps.is_empty() && extra.thinking.is_none() && extra.attachments.is_empty() {
            return;
        }
        self.attach(&extra);
        self.push(Role::Agent, "", since, extra);
    }

    /// The steps that were waiting are about to belong to the next message.
    fn attach(&mut self, extra: &Extra) {
        let message = self.messages.len();
        if extra.steps.is_empty() {
            return;
        }
        for at in self.calls.values_mut() {
            if let At::Waiting(i) = *at {
                *at = At::Message(message, i);
            }
        }
    }

    /// The person wrote something.
    pub fn user(&mut self, text: &str, at: Option<OffsetDateTime>, attachments: Vec<Attachment>) {
        if text.trim().is_empty() && attachments.is_empty() {
            return;
        }
        self.settle();
        self.push(
            Role::User,
            text,
            at,
            Extra {
                attachments,
                ..Extra::default()
            },
        );
    }

    /// The agent answered.
    pub fn agent(&mut self, text: &str, at: Option<OffsetDateTime>, model: Option<&str>) {
        if let Some(m) = model.filter(|m| !m.is_empty()) {
            self.waiting.model = Some(m.chars().take(200).collect());
        }
        if text.trim().is_empty() {
            self.since = self.since.or(at);
            return;
        }
        let extra = std::mem::take(&mut self.waiting);
        self.since = None;
        // A long answer is several messages: the steps go with the last one.
        let message = self.messages.len();
        self.attach(&extra);
        self.push(Role::Agent, text, at, extra);
        let last = self.messages.len() - 1;
        if last != message {
            for at in self.calls.values_mut() {
                if let At::Message(m, i) = *at
                    && m == message
                {
                    *at = At::Message(last, i);
                }
            }
        }
    }

    /// The agent reasoned before answering.
    pub fn thought(&mut self, text: &str) {
        let text = self.masked(trimmed(text));
        if text.is_empty() {
            return;
        }
        match &mut self.waiting.thinking {
            Some(t) if t.contains(&text) => {}
            Some(t) => {
                t.push_str("\n\n");
                t.push_str(&text);
            }
            None => self.waiting.thinking = Some(text),
        }
    }

    /// The agent used a tool.
    pub fn call(&mut self, id: &str, tool: &str, input: &str) {
        let (input, cut) = step_text(input.trim());
        let input = self.masked(&input);
        self.waiting.steps.push(Step {
            tool: tool.chars().take(200).collect(),
            input: if input == "{}" { String::new() } else { input },
            cut,
            ..Step::default()
        });
        if !id.is_empty() {
            self.calls
                .insert(id.to_owned(), At::Waiting(self.waiting.steps.len() - 1));
        }
    }

    /// The tool answered.
    pub fn result(&mut self, id: &str, tool: Option<&str>, output: &str, failed: bool) {
        let (output, cut) = step_text(trimmed(output));
        let output = self.masked(&output);
        let step = match self.calls.get(id) {
            Some(At::Waiting(i)) => self.waiting.steps.get_mut(*i),
            Some(At::Message(m, i)) => self.messages.get_mut(*m).and_then(|m| m.extra.steps.get_mut(*i)),
            None => None,
        };
        let step = match step {
            Some(s) => s,
            // A result whose call was not recorded.
            None => {
                self.waiting.steps.push(Step {
                    tool: tool.unwrap_or("tool").chars().take(200).collect(),
                    ..Step::default()
                });
                let last = self.waiting.steps.len() - 1;
                &mut self.waiting.steps[last]
            }
        };
        step.output = Some(output);
        step.failed = failed;
        step.cut |= cut;
    }

    /// The last tool that has no answer yet answered: some agents do not say which one it was.
    pub fn answered(&mut self, tool: Option<&str>, output: &str) {
        let waits = |s: &&Step| s.output.is_none() && tool.is_none_or(|t| t == s.tool);
        let last = self.waiting.steps.iter().rposition(|s| waits(&s));
        let id = self
            .calls
            .iter()
            .find(|(_, at)| matches!((at, last), (At::Waiting(i), Some(l)) if *i == l))
            .map(|(id, _)| id.clone())
            .unwrap_or_default();
        self.result(&id, tool, output, false);
    }

    /// A file the agent made or showed.
    pub fn made(&mut self, file: Attachment) {
        if !self.waiting.attachments.contains(&file) {
            self.waiting.attachments.push(file);
        }
    }

    /// The answer just written is over: what the agent did after its last words is still of that answer.
    pub fn answer_over(&mut self) {
        let last = self.messages.len().saturating_sub(1);
        let Some(m) = self.messages.last_mut().filter(|m| m.role == Role::Agent) else {
            return;
        };
        let more = std::mem::take(&mut self.waiting);
        self.since = None;
        let before = m.extra.steps.len();
        m.extra.steps.extend(more.steps);
        m.extra.attachments.extend(more.attachments);
        m.extra.model = m.extra.model.take().or(more.model);
        m.extra.thinking = match (m.extra.thinking.take(), more.thinking) {
            (Some(a), Some(b)) => Some(format!("{a}\n\n{b}")),
            (a, b) => a.or(b),
        };
        for at in self.calls.values_mut() {
            if let At::Waiting(i) = *at {
                *at = At::Message(last, before + i);
            }
        }
    }

    /// The conversation, unless nothing was said in it.
    pub fn finish(mut self, mut c: Conversation) -> Option<Conversation> {
        self.settle();
        if self.messages.is_empty() {
            return None;
        }
        c.title = c
            .title
            .map(|t| t.trim().chars().take(200).collect::<String>())
            .filter(|t| !t.is_empty())
            .or_else(|| title_of(&self.messages))
            // A title is a line like another: it may quote a password.
            .map(|t| mask(&t).0);
        c.started = c.started.or_else(|| self.messages.iter().find_map(|m| m.at));
        c.key = c.key.chars().take(300).collect();
        c.records = c.records.max(1);
        c.messages = self.messages;
        c.aside += self.aside;
        Some(c)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_work_goes_with_the_answer_it_led_to() {
        let mut t = Turns::default();
        t.user("What is in the file?", None, vec![]);
        t.thought("I should read it.");
        t.call("1", "read_file", r#"{"path":"a.txt"}"#);
        t.result("1", None, "hello", false);
        t.agent("It says hello.", None, Some("some/model"));
        t.call("2", "send", "{}");
        // The result of a tool may come after the next words.
        t.agent("Sent.", None, None);
        t.result("2", None, "refused", true);
        t.user("Thanks", None, vec![]);
        t.call("3", "late", "x");
        let c = t.finish(Conversation::default()).unwrap();
        let texts: Vec<&str> = c.messages.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            texts,
            ["What is in the file?", "It says hello.", "Sent.", "Thanks", ""]
        );
        let first = &c.messages[1].extra;
        assert_eq!(first.thinking.as_deref(), Some("I should read it."));
        assert_eq!(first.model.as_deref(), Some("some/model"));
        assert_eq!(first.steps[0].output.as_deref(), Some("hello"));
        let second = &c.messages[2].extra.steps[0];
        assert_eq!((second.output.as_deref(), second.failed), (Some("refused"), true));
        assert_eq!(c.messages[4].extra.steps[0].tool, "late");
        assert_eq!(c.title.as_deref(), Some("What is in the file?"));
    }

    #[test]
    fn a_long_answer_keeps_its_steps_once() {
        let mut t = Turns::default();
        t.user("Go", None, vec![]);
        t.call("1", "run", "ls");
        t.agent(&"word \n".repeat(40_000), None, None);
        t.result("1", None, "done", false);
        let c = t.finish(Conversation::default()).unwrap();
        assert!(c.messages.len() > 2);
        let steps: Vec<_> = c.messages.iter().flat_map(|m| &m.extra.steps).collect();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].output.as_deref(), Some("done"));
    }

    #[test]
    fn nothing_said_is_no_conversation() {
        let mut t = Turns::default();
        t.user("  ", None, vec![]);
        t.agent("", None, Some("m"));
        assert!(t.finish(Conversation::default()).is_none());
    }
}

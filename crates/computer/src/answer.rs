//! What goes back to the instance after an order.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::order::Invalid;
use crate::rights::Rights;

/// What goes back to the instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// Of the order, as it was given beside it: one that could not be read is named too.
    pub number: u64,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Done {
        result: Done,
    },
    /// It was tried, and did not work.
    Failed {
        why: Failed,
    },
    /// It was not an order for this computer, now.
    Invalid {
        why: Invalid,
    },
    /// No right covers it: the person chooses them on this computer.
    NotAllowed,
    /// The approval of the app is needed.
    Unapproved,
    /// The person said no on this computer, or did not answer.
    Declined,
    /// The access is paused on this computer.
    Paused,
    /// The request it comes from was stopped in the app.
    LetGo,
    /// This computer could not keep what it must keep before it acts.
    Trouble,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Done {
    Rights {
        rights: Rights,
    },
    Entries(Entries),
    /// Base64.
    File {
        content: String,
    },
    Nothing,
    /// Several files, each on its own: one that did not work does not undo the others.
    Several {
        done: u32,
        not_done: Vec<NotDone>,
    },
    Output(Output),
    Screen(Screen),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotDone {
    pub path: PathBuf,
    pub why: Failed,
}

impl Outcome {
    /// One word for the journal.
    pub fn word(&self) -> String {
        match self {
            Self::Done { .. } => "done".to_owned(),
            Self::Failed { why } => format!("failed: {why}"),
            Self::Invalid { why } => format!("refused: {why}"),
            Self::NotAllowed => "refused: not allowed".to_owned(),
            Self::Unapproved => "refused: not approved in the app".to_owned(),
            Self::Declined => "refused here".to_owned(),
            Self::Paused => "refused: paused".to_owned(),
            Self::LetGo => "stopped in the app".to_owned(),
            Self::Trouble => "refused: this computer could not keep it".to_owned(),
        }
    }
}

/// Why nothing was done. Said to the instance as a code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Failed {
    #[error("this is not an allowed folder")]
    NotAllowed,
    #[error("it holds keys or passwords, or starts programs by itself: it stays out of reach")]
    Kept,
    #[error("there is nothing there")]
    Missing,
    #[error("there is something there already")]
    Exists,
    #[error("it is not a file")]
    NotAFile,
    #[error("it is not a folder")]
    NotAFolder,
    #[error("it is too large")]
    TooLarge { size: u64, limit: u64 },
    #[error("the content cannot be read")]
    Content,
    #[error("it was stopped before")]
    Stopped,
    #[error("this program does not show the screen: the desktop app does")]
    NoScreen,
    #[error("the screen is locked")]
    Locked,
    #[error("a password manager is open and its window cannot be hidden on this system: close it first")]
    Secret,
    #[error("what is on the screen is not what was looked at any more: look again")]
    Changed,
    #[error("the person used the mouse since: look again")]
    Moved,
    #[error("it is a field for a password")]
    Password,
    #[error(
        "this window stays out of reach: a password manager, a terminal, the system's own questions, or Bragnan"
    )]
    Closed,
    #[error("its program does not say where the cursor is: what is typed could go in a field for a password")]
    Unsure,
    #[error("this system lets Bragnan reach only what has a number and a name")]
    OnlyItems,
    #[error("{said}")]
    System { said: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub changed: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    File,
    Folder,
    Link,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entries {
    pub entries: Vec<Entry>,
    /// There are more than those given.
    pub more: bool,
}

/// What the person sees, as far as it can be told: a picture, and the words of the front window for a model
/// that reads no picture, or to name what is there.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    /// A JPEG, in Base64.
    pub picture: String,
    pub width: u32,
    pub height: u32,
    /// Those that show, the front one first.
    pub windows: Vec<Window>,
    /// What is in the front window, in its order.
    pub items: Vec<Item>,
    /// There is more in it than what is given.
    pub more: bool,
    /// Programs whose windows were covered before the picture left the computer.
    pub covered: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub app: String,
    pub title: String,
}

/// Something in a window: a button, a field, a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub number: u32,
    pub kind: String,
    pub name: String,
    /// What a field holds; never that of a password.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
    /// Its middle, in the picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<(i32, i32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    /// None when it was stopped.
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
    /// It said more than what is given.
    pub cut: bool,
    pub ended: Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    ByItself,
    /// It took too long.
    Time,
    /// The person stopped everything.
    Stopped,
}

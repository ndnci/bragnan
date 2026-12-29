//! What a request needs and is not there (ADR-0141): every tool says it with [`Missing`], so that the
//! model is always told how to get it, in the same words, and never answers only that it cannot.

use crate::about::{Account, THINGS};
use crate::feature_requests::Feature;

/// What is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// Off, or not set up, on this instance.
    Feature(Feature),
    /// A science kit, by the name people know it by.
    Kit(&'static str),
    /// An account the person connects.
    Account(Account),
}

/// It is missing, and why it matters now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    what: What,
    why: &'static str,
}

impl Missing {
    /// `why`: a whole sentence, shown with the step.
    pub const fn new(what: What, why: &'static str) -> Self {
        Self { what, why }
    }

    pub const fn why(&self) -> &'static str {
        self.why
    }

    /// For the model: why, then how to get it.
    pub fn told(&self) -> String {
        format!("{} {}", self.why, self.what.way())
    }
}

impl What {
    /// How it is had.
    pub(crate) fn way(self) -> String {
        match self {
            Self::Feature(f) => format!(
                "Do not answer only that you cannot: ask for it with request_feature `{}`, and do what you \
                 can without it.",
                f.as_str()
            ),
            Self::Kit(kit) => format!(
                "Do not answer only that you cannot: ask for it with request_feature `kit`, naming the \
                 {kit} kit."
            ),
            Self::Account(a) => {
                let screen = THINGS
                    .iter()
                    .find(|t| t.needs == crate::about::Needs::Account(a))
                    .map(|t| format!("[{}]({})", t.name, t.path))
                    .unwrap_or_default();
                format!("The person connects it on its screen: give them this link in your answer, {screen}.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn it_always_comes_with_the_way_to_have_it() {
        let told = |what| Missing::new(what, "It is not there.").told();
        for f in Feature::ALL {
            assert!(told(What::Feature(f)).contains(&format!("request_feature `{}`", f.as_str())));
        }
        assert!(told(What::Kit("simulation")).contains("the simulation kit"));
        for a in Account::ALL {
            let t = told(What::Account(a));
            assert!(t.starts_with("It is not there.") && t.contains("](/"), "{t}");
        }
    }
}

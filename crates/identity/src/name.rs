//! The name of a person: a first name, and a last name when they gave one (ADR-0120). The database keeps the
//! whole name, `users.display_name`, in step with the two.

use bragnan_core::Error;

use crate::validate;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonName {
    first: String,
    last: String,
}

impl PersonName {
    pub fn new(first: &str, last: &str) -> Result<Self, Error> {
        Ok(PersonName {
            first: validate::first_name(first)?,
            last: validate::last_name(last)?,
        })
    }

    /// From a whole name: its first word, then all the others.
    pub fn split(whole: &str) -> Result<Self, Error> {
        let whole = validate::display_name(whole)?;
        let (first, last) = whole.split_once(char::is_whitespace).unwrap_or((&whole, ""));
        Ok(PersonName {
            first: first.to_owned(),
            last: last.trim().to_owned(),
        })
    }

    /// From what a client sent: the two names, or the whole one from a client that does not know them.
    pub fn given(first: Option<&str>, last: Option<&str>, whole: Option<&str>) -> Result<Self, Error> {
        match (first, whole) {
            (None, Some(whole)) => Self::split(whole),
            (first, _) => Self::new(first.unwrap_or_default(), last.unwrap_or_default()),
        }
    }

    pub fn first(&self) -> &str {
        &self.first
    }

    /// Empty when they gave none.
    pub fn last(&self) -> &str {
        &self.last
    }

    pub fn whole(&self) -> String {
        format!("{} {}", self.first, self.last).trim_end().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(n: &PersonName) -> (&str, &str) {
        (n.first(), n.last())
    }

    #[test]
    fn a_whole_name_is_its_first_word_and_the_others() {
        for (whole, first, last) in [
            ("Grace HOPPER", "Grace", "HOPPER"),
            (" Ada ", "Ada", ""),
            ("Ludwig van Beethoven", "Ludwig", "van Beethoven"),
            ("Ada   Lovelace", "Ada", "Lovelace"),
        ] {
            assert_eq!(
                parts(&PersonName::split(whole).expect("a name")),
                (first, last),
                "{whole}"
            );
        }
        assert!(PersonName::split("  ").is_err());
    }

    #[test]
    fn the_two_names_come_before_the_whole_one() {
        let n =
            PersonName::given(Some("Jean Pierre"), Some(" Martin "), Some("Somebody Else")).expect("a name");
        assert_eq!(parts(&n), ("Jean Pierre", "Martin"));
        assert_eq!(n.whole(), "Jean Pierre Martin");
        assert_eq!(
            PersonName::given(Some("Ada"), None, None)
                .expect("a name")
                .whole(),
            "Ada"
        );
        let field = |r: Result<PersonName, Error>| format!("{:?}", r.expect_err("refused"));
        assert!(field(PersonName::given(None, Some("Lovelace"), None)).contains("first_name"));
        assert!(field(PersonName::given(None, None, Some(""))).contains("display_name"));
        assert!(PersonName::new("Ada", &"x".repeat(121)).is_err());
        assert!(PersonName::new("Ada", "").is_ok());
    }
}

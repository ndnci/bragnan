//! Why a model could not do what was asked, in plain words (ADR-0145). The words of its provider come after,
//! for whoever wants them.

use serde_json::Value;

/// What a failure of the model means and what can be done, from the code the server gives.
pub fn plainly(code: &str) -> Option<&'static str> {
    Some(match code.strip_prefix("provider_")? {
        "auth_failed" => "The provider of this model refused its key. Check the key in the model settings.",
        "rate_limited" => "The provider of this model is receiving too many requests. Try again in a minute.",
        "quota_exceeded" => "There is no credit left at the provider of this model. Add some on its site.",
        "bad_request" => "The provider of this model refused the request.",
        "model_not_found" => "Its provider does not offer this model any more, or not with this key.",
        "unavailable" => {
            "The provider of this model has a problem at the moment. Try again in a few minutes."
        }
        "network_error" => "The server could not reach the provider of this model. Try again in a moment.",
        "destination_blocked" => {
            "This server is not allowed to connect to the address of this model. An administrator can allow it."
        }
        "protocol_error" => "The provider of this model sent an answer that could not be understood.",
        "capability_unsupported" => "This model cannot do what the request needs.",
        "model_without_tools" => "This model cannot use tools, and the request needs some.",
        "model_without_pictures" => "This model does not read pictures.",
        "way_out" => {
            "The way out chosen for AI models let nothing through. Check it in My Bragnan, Ways out."
        }
        _ => return None,
    })
}

/// How to have another model answer, from here.
pub const ANOTHER: &str = "Another model can answer: /model <name> in a conversation, or --model <name>.";

/// What `pictures.unseen` says: the answer was written without the pictures of the request.
pub fn unseen(p: &Value) -> String {
    let model = |v: &Value| v["model"].as_str().unwrap_or_default().to_owned();
    let why = if p["blind"] == true {
        format!("{} does not read pictures", model(p))
    } else {
        "The pictures could not be read".to_owned()
    };
    let with = match p["offers"].get(0).map(model).filter(|m| !m.is_empty()) {
        Some(m) => format!("{m} reads them: send this again with /model {m}, or --model {m}."),
        None => "Send this again with a model that reads them: /model <name>, or --model <name>.".to_owned(),
    };
    format!("{why}: this answer was written without yours. {with}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn every_failure_of_a_provider_is_said_in_plain_words() {
        let source = include_str!("../../providers/src/lib.rs");
        let codes: Vec<&str> = source
            .split("=> \"provider_")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        assert!(codes.len() > 10, "{codes:?}");
        for code in codes {
            assert!(plainly(&format!("provider_{code}")).is_some(), "{code}");
        }
        assert_eq!(plainly("worker_lost"), None);
    }

    #[test]
    fn pictures_left_out_come_with_a_model_that_reads_them() {
        let said = unseen(&json!({ "model": "text-1", "blind": true, "offers": [{ "model": "seeing-1" }] }));
        assert_eq!(
            said,
            "text-1 does not read pictures: this answer was written without yours. seeing-1 reads them: send \
             this again with /model seeing-1, or --model seeing-1."
        );
        let said = unseen(&json!({ "blind": false, "offers": [] }));
        assert!(said.starts_with("The pictures could not be read"), "{said}");
    }
}

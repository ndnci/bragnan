//! Is an incoming message really from its `From` address? (RFC 8601 Authentication-Results)
//!
//! The `From` field alone proves nothing. A command is accepted only when the receiving server
//! (named by its authserv-id, chosen by the person: `mx.google.com`, `mx.fastmail.com`…) wrote an
//! Authentication-Results field saying DMARC passed for the `From` domain, or DKIM passed for a
//! signature whose domain is aligned with it. Only the topmost field with that authserv-id counts:
//! receiving servers add theirs on top and remove forged ones claiming their name.

/// Why a message was not accepted as authenticated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No field from the trusted server.
    NoResults,
    /// The trusted server did not authenticate the `From` domain.
    NotAuthenticated,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::NoResults => "no_authentication_results",
            Refusal::NotAuthenticated => "not_authenticated",
        }
    }
}

/// Removes `(comments)`, nested ones included.
fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            escaped = false;
            if depth == 0 {
                out.push(c);
            }
            continue;
        }
        match c {
            '\\' => {
                escaped = true;
                if depth == 0 {
                    out.push(c);
                }
            }
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// `d` covers `from` under relaxed alignment: the same domain, or `from` is a subdomain of it.
fn aligned(d: &str, from: &str) -> bool {
    let d = d
        .trim()
        .trim_start_matches('@')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let from = from.trim().trim_end_matches('.').to_ascii_lowercase();
    !d.is_empty() && (from == d || from.ends_with(&format!(".{d}")))
}

/// Checks the Authentication-Results fields (topmost first) for `from_domain`.
pub fn check(fields: &[String], authserv_id: &str, from_domain: &str) -> Result<(), Refusal> {
    let trusted = authserv_id.trim().to_ascii_lowercase();
    if trusted.is_empty() || from_domain.trim().is_empty() {
        return Err(Refusal::NoResults);
    }
    let field = fields.iter().map(|f| strip_comments(f)).find(|f| {
        let id = f.split(';').next().unwrap_or_default();
        // "authserv-id [version]"
        id.split_whitespace()
            .next()
            .is_some_and(|i| i.eq_ignore_ascii_case(&trusted))
    });
    let Some(field) = field else {
        return Err(Refusal::NoResults);
    };
    for result in field.split(';').skip(1) {
        let mut tokens = result.split_whitespace();
        let Some((method, outcome)) = tokens.next().and_then(|t| t.split_once('=')) else {
            continue;
        };
        if !outcome.eq_ignore_ascii_case("pass") {
            continue;
        }
        let props: Vec<(String, String)> = tokens
            .filter_map(|t| t.split_once('='))
            .map(|(k, v)| (k.to_ascii_lowercase(), v.trim_matches('"').to_owned()))
            .collect();
        let prop = |name: &str| props.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        let ok = match method.to_ascii_lowercase().as_str() {
            "dmarc" => prop("header.from").is_some_and(|d| d.eq_ignore_ascii_case(from_domain.trim())),
            "dkim" => prop("header.d")
                .or_else(|| prop("header.i").and_then(|i| i.rsplit_once('@').map(|(_, d)| d)))
                .is_some_and(|d| aligned(d, from_domain)),
            _ => false,
        };
        if ok {
            return Ok(());
        }
    }
    Err(Refusal::NotAuthenticated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(s: &str) -> Vec<String> {
        vec![s.to_owned()]
    }

    #[test]
    fn dmarc_or_aligned_dkim_from_the_trusted_server_is_required() {
        let gmail = "mx.google.com; dkim=pass header.i=@example.org header.s=s1 header.b=abc; \
                     spf=pass (google.com: domain of ada@example.org designates 1.2.3.4) smtp.mailfrom=ada@example.org; \
                     dmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=example.org";
        assert_eq!(check(&f(gmail), "mx.google.com", "example.org"), Ok(()));
        // DKIM alone, aligned (relaxed: a parent domain signs).
        let dkim = "mx.example.net 1; dkim=pass header.d=example.org";
        assert_eq!(check(&f(dkim), "mx.example.net", "mail.example.org"), Ok(()));
        // SPF alone is not enough; DKIM for another domain neither.
        let weak = "mx.example.net; spf=pass smtp.mailfrom=example.org; dkim=pass header.d=evil.test";
        assert_eq!(
            check(&f(weak), "mx.example.net", "example.org"),
            Err(Refusal::NotAuthenticated)
        );
        let failed = "mx.example.net; dmarc=fail header.from=example.org";
        assert_eq!(
            check(&f(failed), "mx.example.net", "example.org"),
            Err(Refusal::NotAuthenticated)
        );
        // A field written by someone else (a forged one further down) does not count.
        let forged = vec![
            "mx.example.net; dmarc=fail header.from=example.org".to_owned(),
            "mx.example.net; dmarc=pass header.from=example.org".to_owned(),
        ];
        assert_eq!(
            check(&forged, "mx.example.net", "example.org"),
            Err(Refusal::NotAuthenticated)
        );
        assert_eq!(
            check(
                &f("other.example; dmarc=pass header.from=example.org"),
                "mx.example.net",
                "example.org"
            ),
            Err(Refusal::NoResults)
        );
        // Comments cannot smuggle a result in.
        let comment = "mx.example.net; spf=pass (dmarc=pass header.from=example.org) smtp.mailfrom=x";
        assert_eq!(
            check(&f(comment), "mx.example.net", "example.org"),
            Err(Refusal::NotAuthenticated)
        );
        assert_eq!(check(&f(gmail), "", "example.org"), Err(Refusal::NoResults));
        assert!(!aligned("example.org", "badexample.org"));
    }
}

//! Knowing that a site refuses the server because of its address, and only then: a way out is proposed, or
//! tried once more, on a sign that means this and nothing else. A plain 403 proves nothing (a page can be
//! private), a 429 says to slow down, and a challenge is for a person: none of them is gone round.

use serde::Serialize;

/// Who refused, as far as the answer says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = RefusedByAddress)]
pub enum Refused {
    /// Cloudflare 1005: the network of the server is banned, as data centres often are.
    Network,
    /// Cloudflare 1006, 1007, 1008 and 1106: this very address is.
    Address,
    /// Cloudflare 1009: the country is.
    Country,
}

/// What the answer of a site says. `header`: reads one by its lower-case name.
pub fn by_address(status: u16, header: impl Fn(&str) -> Option<String>, body: &str) -> Option<Refused> {
    // Read a little: these pages are short, and a long article may quote one.
    let mut end = body.len().min(20_000);
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    let page = &body[..end];
    if status != 403 && status != 409 {
        return None;
    }
    if header("cf-mitigated").is_some() || header("cf-ray").is_none() {
        return None;
    }
    let code = error_code(page)?;
    match code {
        1005 => Some(Refused::Network),
        1006..=1008 | 1106 => Some(Refused::Address),
        1009 => Some(Refused::Country),
        _ => None,
    }
}

/// `Error 1005`, `error code: 1005` or `Error</span> <span>1005`, as Cloudflare's page writes it.
fn error_code(page: &str) -> Option<u32> {
    let lower = page.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("error") {
        let after = from + at + "error".len();
        let mut inside_tag = false;
        let mut digits = String::new();
        for c in lower[after..].chars().take(120) {
            match c {
                '<' => inside_tag = true,
                '>' => inside_tag = false,
                _ if inside_tag => {}
                '0'..='9' => digits.push(c),
                _ if !digits.is_empty() => break,
                ' ' | '\n' | '\r' | '\t' | ':' => {}
                _ if "code".contains(c) => {}
                _ => break,
            }
        }
        if digits.len() == 4 {
            return digits.parse().ok();
        }
        from = after;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cloudflare(name: &str) -> Option<String> {
        (name == "cf-ray").then(|| "8f1-CDG".to_owned())
    }

    #[test]
    fn only_a_refusal_of_the_address_counts() {
        let page = |n: u32| format!("<html><h1><span>Error</span>\n <span class=\"code\">{n}</span></h1>");
        assert_eq!(by_address(403, cloudflare, &page(1005)), Some(Refused::Network));
        assert_eq!(
            by_address(403, cloudflare, "error code: 1006"),
            Some(Refused::Address)
        );
        assert_eq!(
            by_address(403, cloudflare, "Error 1009 Ray ID"),
            Some(Refused::Country)
        );
        // The browser's signature, a rule of the site: another address changes nothing.
        for other in [1010, 1012, 1015, 1020] {
            assert_eq!(by_address(403, cloudflare, &page(other)), None, "{other}");
        }
        // Slow down.
        assert_eq!(by_address(429, cloudflare, &page(1015)), None);
        // An article about the error, a page of another service, a private page.
        assert_eq!(by_address(200, cloudflare, &page(1005)), None);
        assert_eq!(by_address(403, |_| None, &page(1005)), None);
        assert_eq!(by_address(403, cloudflare, "Forbidden"), None);
        // A challenge is for a person.
        let challenge = |n: &str| ["cf-ray", "cf-mitigated"].contains(&n).then(|| "x".to_owned());
        assert_eq!(by_address(403, challenge, &page(1005)), None);
        // Cut in the middle of a letter.
        assert_eq!(by_address(403, cloudflare, &"é".repeat(20_001)), None);
    }
}

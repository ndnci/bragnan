//! The way out a tool takes (ADR-0137), and what the model is told when a site refuses the server's address.

use bragnan_core::Error;
use bragnan_db::{Db, Scope};
use bragnan_net::way_out::{Failure, Out, Written};
use bragnan_vault::Envelope;
use bragnan_ways_out::{Picked, Refused, Tunnels, Use};

use crate::tools::{Subject, ToolCtx, ToolError};

/// Where the person sets one up.
pub const PLACE: &str = "/account/ways-out";
/// The subject of a step a site refused: under the answer, a card offers to set a way out up.
pub const REFUSED_SITE: &str = "refused_site";

/// The way out of the caller for `what`. An error is never "none": what the person wanted to hide would show.
pub async fn of(ctx: &ToolCtx, what: Use) -> Result<Option<Picked>, ToolError> {
    Ok(of_person(&ctx.db, ctx.scope, &ctx.envelope, what).await?)
}

/// The same outside of a request: what an answer reads from an API while it is on screen.
pub async fn of_person(
    db: &Db,
    scope: Scope,
    envelope: &Envelope,
    what: Use,
) -> Result<Option<Picked>, Error> {
    let mut tx = db.scoped(scope).await?;
    bragnan_ways_out::pick(&mut tx, envelope, what).await
}

/// The way out of a mailbox or a calendar, opened by the first connection that needs it. One that cannot be opened
/// makes that connection fail and say why.
pub async fn later(db: &Db, scope: Scope, envelope: &Envelope, what: Use) -> Result<Option<Out>, Error> {
    Ok(of_person(db, scope, envelope, what).await?.map(|p| p.later()))
}

/// The settings of mailboxes, with the way out of this person.
pub async fn mail(
    db: &Db,
    scope: Scope,
    envelope: &Envelope,
    settings: &bragnan_mail::Settings,
) -> Result<bragnan_mail::Settings, Error> {
    Ok(bragnan_mail::Settings {
        out: later(db, scope, envelope, Use::Mail).await?,
        ..settings.clone()
    })
}

/// The settings of calendars and address books, with the way out of this person.
pub async fn calendars(
    db: &Db,
    scope: Scope,
    envelope: &Envelope,
    settings: &bragnan_calendar::Settings,
) -> Result<bragnan_calendar::Settings, Error> {
    Ok(bragnan_calendar::Settings {
        out: later(db, scope, envelope, Use::Calendars).await?,
        ..settings.clone()
    })
}

/// A way out that is open.
pub struct Taken {
    pub label: String,
    pub out: Out,
}

pub async fn open(p: &Picked, tunnels: Option<&Tunnels>) -> Result<Taken, ToolError> {
    match p.open(tunnels).await {
        Ok(out) => Ok(Taken {
            label: p.label.clone(),
            out,
        }),
        Err(closed) => Err(broken(&p.label, closed.why)),
    }
}

/// For one site: the way out to take from the start, open, and the one kept for when the site refuses the
/// address of the server.
pub async fn for_site(
    ctx: &ToolCtx,
    what: Use,
    host: &str,
    tunnels: Option<&Tunnels>,
) -> Result<(Option<Taken>, Option<Picked>), ToolError> {
    match of(ctx, what).await?.filter(|p| p.sites.hold(host)) {
        Some(p) if p.only_when_refused => Ok((None, Some(p))),
        Some(p) => Ok((Some(open(&p, tunnels).await?), None)),
        None => Ok((None, None)),
    }
}

/// The way out of a program that runs in the sandbox. A program does not say that a site refused it: only one
/// taken from the start serves it.
pub async fn of_program(ctx: &ToolCtx, tunnels: Option<&Tunnels>) -> Result<Option<Written>, ToolError> {
    match of(ctx, Use::Code).await? {
        Some(p) if !p.only_when_refused => Ok(Written::of(&open(&p, tunnels).await?.out)),
        _ => Ok(None),
    }
}

/// What the model is told when a way out failed and the person lets what goes out by it go out by the server.
pub fn directly(t: &Taken) -> Option<String> {
    t.out.went_directly().then(|| {
        format!(
            "\n(The way out “{}” did not work: this went out by the server, as the person chose. They can check it in \
             [Ways out]({PLACE}).)",
            t.label
        )
    })
}

/// The way out let nothing through.
pub fn broken(label: &str, why: Failure) -> ToolError {
    let why = match why {
        Failure::Login => "it refuses its name or its password",
        Failure::Site => "it could not reach this site",
        Failure::Address => "its address is not on the public internet",
        Failure::Protocol => "it does not answer as a proxy does",
        Failure::Device => "no device to go out by is chosen",
        Failure::DeviceOff => "the device it goes out by is off, or its address is not found",
        Failure::Unreachable => "it does not answer",
    };
    ToolError::Failed(format!(
        "The way out “{label}” let nothing through: {why}. Nothing was sent directly instead. The person can check \
         it or turn it off: [Ways out]({PLACE})."
    ))
}

/// The site refuses the server because of its address. `tried`: the way out it refused as well.
pub fn refused(by: Refused, tried: Option<&str>, host: &str) -> ToolError {
    let what = match by {
        Refused::Network => "the whole network this server is in, as many sites do with data centers",
        Refused::Address => "the address of this server",
        Refused::Country => "the country of this server",
    };
    let next = match tried {
        Some(label) => format!(
            "The way out “{label}” was tried too, and is refused as well: say so, and look for the same information \
             elsewhere."
        ),
        None => format!(
            "Trying again changes nothing. Look for the same information elsewhere, or tell the person that a way \
             out can help: their own connection at home, which is free, or a VPN, so that the site sees another \
             address. A card under your answer offers it, and they set it up in [Ways out]({PLACE}); never to get \
             round a ban of their account or the rules of the site."
        ),
    };
    let told = format!("This site refuses {what}. {next}");
    let host = host.strip_prefix("www.").unwrap_or(host);
    match Subject::new(REFUSED_SITE, host).filter(|s| tried.is_none() && !s.id.is_empty()) {
        Some(site) => ToolError::Blocked(told, site),
        None => ToolError::Failed(told),
    }
}

/// An ordinary refusal (403) does not say why: what may help when the page says that it is the address. `kept`: the way
/// out the person keeps for certain refusals only, which this one is not.
pub fn perhaps(kept: Option<&str>) -> String {
    let how = match kept {
        Some(label) => format!(
            "the way out “{label}” of the person is taken only after a certain refusal, which this one is not: they \
             can have it taken always, or for this site"
        ),
        None => "a way out gives it another one: the person's own connection at home, which is free, or a VPN, for this site \
                 alone if they want"
            .to_owned(),
    };
    format!(
        "If the page says that it blocks the address or the network of this server, trying again changes nothing, but {how}. \
         Bragnan has this, and they set it up in [Ways out]({PLACE}): tell them. Never to get round a ban of their account or \
         the rules of the site."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_out_is_offered_until_one_was_tried() {
        let e = refused(Refused::Network, None, "www.shop.example");
        assert!(e.told().contains(PLACE), "{e:?}");
        assert_eq!(e.into_subject(), Subject::new(REFUSED_SITE, "shop.example"));
        let e = refused(Refused::Address, Some("Home"), "shop.example");
        let told = e.told();
        assert!(told.contains("“Home”") && !told.contains(PLACE), "{told}");
        assert_eq!(e.into_subject(), None);
    }

    #[test]
    fn an_ordinary_refusal_says_that_ways_out_exist() {
        assert!(perhaps(None).contains(PLACE));
        let kept = perhaps(Some("Home"));
        assert!(kept.contains("“Home”") && kept.contains(PLACE), "{kept}");
    }
}

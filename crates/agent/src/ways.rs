//! The way out a tool takes (ADR-0137), and what the model is told when a site refuses the server's address.

use bragnan_net::way_out::{Failure, Out, Written};
use bragnan_ways_out::{Picked, Refused, Tunnels, Use};

use crate::tools::{ToolCtx, ToolError};

/// Where the person sets one up.
pub const PLACE: &str = "/account/ways-out";

/// The way out of the caller for `what`. An error is never "none": what the person wanted to hide would show.
pub async fn of(ctx: &ToolCtx, what: Use) -> Result<Option<Picked>, ToolError> {
    let failed = |e: bragnan_core::Error| ToolError::Failed(e.message);
    let mut tx = ctx.db.scoped(ctx.scope).await.map_err(failed)?;
    bragnan_ways_out::pick(&mut tx, &ctx.envelope, what)
        .await
        .map_err(failed)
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
        Some(p) if !p.only_when_refused => Ok(Some(Written::from(&open(&p, tunnels).await?.out))),
        _ => Ok(None),
    }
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

/// The site refuses the server because of its address.
pub fn refused(by: Refused, tried: Option<&str>) -> ToolError {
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
             address. They set it up in [Ways out]({PLACE}); never do it without them, and never to get round a \
             ban of their account or the rules of the site."
        ),
    };
    ToolError::Failed(format!("This site refuses {what}. {next}"))
}

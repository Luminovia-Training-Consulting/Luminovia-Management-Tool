//! Choose exactly one destination after checking the entire DNS answer.
//! An unavailable name may be retried. A non-public answer must never be used.
#[path = "outbound.rs"]
mod outbound;
use std::net::SocketAddr;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    Unavailable,
    Denied,
}

pub(super) fn select(mut answers: impl Iterator<Item = SocketAddr>) -> Result<SocketAddr, Error> {
    let first = answers.next().ok_or(Error::Unavailable)?;
    if !outbound::public(first.ip()) || answers.any(|addr| !outbound::public(addr.ip())) {
        return Err(Error::Denied);
    }
    Ok(first)
}

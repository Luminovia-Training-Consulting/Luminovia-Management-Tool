//! Validate the entire DNS answer against the public outbound address policy.
//! An unavailable name may be retried. Any non-public answer denies the entire set.
use crate::outbound;
use std::net::SocketAddr;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Denied,
}

/// Validate every resolved address against [`outbound::public`] and return all
/// unique allowed addresses in caller order. Returns [`Error::Unavailable`] if
/// no addresses were provided, or [`Error::Denied`] if any address is non-public.
pub fn select_all(answers: impl Iterator<Item = SocketAddr>) -> Result<Vec<SocketAddr>, Error> {
    let mut allowed = Vec::new();
    for addr in answers {
        if !outbound::public(addr.ip()) {
            return Err(Error::Denied);
        }
        if !allowed.contains(&addr) {
            allowed.push(addr);
        }
    }
    if allowed.is_empty() {
        return Err(Error::Unavailable);
    }
    Ok(allowed)
}

pub fn select(answers: impl Iterator<Item = SocketAddr>) -> Result<SocketAddr, Error> {
    select_all(answers)?
        .into_iter()
        .next()
        .ok_or(Error::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(raw: &str) -> SocketAddr {
        raw.parse().unwrap()
    }

    #[test]
    fn empty_answers_return_unavailable() {
        assert_eq!(select_all(std::iter::empty()), Err(Error::Unavailable));
        assert_eq!(select(std::iter::empty()), Err(Error::Unavailable));
    }

    #[test]
    fn dual_stack_returns_all_unique_public_addresses_in_order() {
        let v6 = addr("[2001:4860:4860::8888]:443");
        let v4 = addr("8.8.8.8:443");
        let v4_alt = addr("1.1.1.1:443");

        assert_eq!(select_all([v6, v4].into_iter()), Ok(vec![v6, v4]));
        assert_eq!(select([v6, v4].into_iter()), Ok(v6));

        assert_eq!(select_all([v4, v6].into_iter()), Ok(vec![v4, v6]));
        assert_eq!(select([v4, v6].into_iter()), Ok(v4));

        assert_eq!(
            select_all([v6, v4, v6, v4_alt, v4].into_iter()),
            Ok(vec![v6, v4, v4_alt])
        );
    }

    #[test]
    fn rejects_private_loopback_and_reserved_addresses_even_when_mixed() {
        let public_v4 = addr("8.8.8.8:443");
        let public_v6 = addr("[2606:4700:4700::1111]:443");
        for blocked in [
            "0.0.0.0:443",
            "10.0.0.1:443",
            "100.64.0.1:443",
            "127.0.0.1:443",
            "169.254.169.254:443",
            "172.16.0.1:443",
            "192.168.1.1:443",
            "192.0.2.1:443",
            "198.51.100.1:443",
            "203.0.113.1:443",
            "224.0.0.1:443",
            "[::]:443",
            "[::1]:443",
            "[::ffff:127.0.0.1]:443",
            "[::ffff:8.8.8.8]:443",
            "[fe80::1]:443",
            "[fc00::1]:443",
            "[2001:db8::1]:443",
            "[2002:0808:0808::]:443",
        ] {
            let bad = addr(blocked);
            assert_eq!(select_all([bad].into_iter()), Err(Error::Denied));
            assert_eq!(select([bad].into_iter()), Err(Error::Denied));
            assert_eq!(select_all([public_v4, bad].into_iter()), Err(Error::Denied));
            assert_eq!(select_all([bad, public_v4].into_iter()), Err(Error::Denied));
            assert_eq!(
                select_all([public_v6, public_v4, bad].into_iter()),
                Err(Error::Denied)
            );
            assert_eq!(
                select([public_v6, public_v4, bad].into_iter()),
                Err(Error::Denied)
            );
        }
    }
}

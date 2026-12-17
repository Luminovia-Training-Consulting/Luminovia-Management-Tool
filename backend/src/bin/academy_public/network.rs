#[path = "../common/outbound.rs"]
mod outbound;

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

pub(super) fn client(host: &str, ip: IpAddr) -> Result<reqwest::Client, &'static str> {
    reqwest::Client::builder()
        .use_native_tls()
        .no_proxy()
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(8))
        // Reqwest substitutes the request URL's port, preserving both HTTP
        // (80) and HTTPS (443), while pinning DNS to the validated address.
        .resolve(host, SocketAddr::new(ip, 0))
        .build()
        .map_err(|_| "transport")
}

pub(super) fn addresses(raw: &[String]) -> Result<Vec<IpAddr>, &'static str> {
    if raw.is_empty() || raw.len() > 8 {
        return Err("addresses");
    }
    let mut addresses = Vec::with_capacity(raw.len());
    for value in raw {
        let address = value.parse::<IpAddr>().map_err(|_| "addresses")?;
        if !outbound::public(address) || addresses.contains(&address) {
            return Err("addresses");
        }
        addresses.push(address);
    }
    Ok(addresses)
}

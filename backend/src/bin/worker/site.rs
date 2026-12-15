//! Only send credentials over local TLS with the configured site name.
use reqwest::{Client, Url};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

pub(super) fn connect(origin: &str) -> Result<(Url, Client), &'static str> {
    let url = Url::parse(origin).map_err(|_| "invalid worker site configuration")?;
    let host = url.host_str().ok_or("invalid worker site configuration")?;
    if url.scheme() != "https"
        || url.origin().ascii_serialization() != origin
        || !host.contains('.')
        || host.parse::<IpAddr>().is_ok()
        || url.port().is_some()
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("invalid worker site");
    }
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .resolve(host, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443))
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "worker site unavailable")?;
    Ok((url, client))
}

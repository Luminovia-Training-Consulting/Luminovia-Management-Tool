use std::{
    env,
    net::{IpAddr, SocketAddr},
};
fn endpoint() -> Result<SocketAddr, ()> {
    let raw = env::var("LUMINOVIA_UPLOAD_CLAMAV_ADDR").map_err(|_| ())?;
    let addr: SocketAddr = raw.parse().map_err(|_| ())?;
    let ip = addr.ip();
    let private = ip.is_loopback()
        || match ip {
            IpAddr::V4(v) => v.is_private() || v.is_link_local(),
            IpAddr::V6(v) => v.is_unique_local() || v.is_unicast_link_local(),
        };
    if addr.port() != 3310 || !private {
        return Err(());
    }
    Ok(addr)
}

pub(super) async fn scan(bytes: &[u8]) -> Result<(bool, String), ()> {
    super::clamd::scan(endpoint()?, bytes).await
}

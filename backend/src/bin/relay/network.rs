use super::{Failure, Outcome};
use serde_json::Value;
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::timeout,
};

pub(super) fn valid_host(host: &str) -> bool {
    if host.is_empty()
        || host.len() > 253
        || host != host.to_ascii_lowercase()
        || host.parse::<IpAddr>().is_ok()
    {
        return false;
    }
    let labels: Vec<_> = host.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.as_bytes()[0].is_ascii_alphanumeric()
                && l.as_bytes()[l.len() - 1].is_ascii_alphanumeric()
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        && !["localhost", "local", "internal", "test", "invalid", "onion"]
            .iter()
            .any(|s| host.ends_with(&format!(".{s}")))
}
fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let [x, y, z, _] = a.octets();
            !(x == 0
                || x == 10
                || x == 127
                || (x == 100 && (64..=127).contains(&y))
                || (x == 169 && y == 254)
                || (x == 172 && (16..=31).contains(&y))
                || (x == 192
                    && (y == 168 || (y == 0 && matches!(z, 0 | 2)) || (y == 88 && z == 99)))
                || (x == 198 && (y == 18 || y == 19 || (y == 51 && z == 100)))
                || (x == 203 && y == 0 && z == 113)
                || x >= 224)
        }
        IpAddr::V6(a) => {
            let s = a.segments();
            (s[0] & 0xe000) == 0x2000
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && (s[1] == 0x0db8 || s[1] == 0 || s[1] == 2))
        }
    }
}
pub(super) async fn connect(host: &str, port: u16) -> Outcome<TcpStream> {
    if !valid_host(host) || port == 0 {
        return Err(Failure::Config);
    }
    let addresses: Vec<SocketAddr> = timeout(
        Duration::from_secs(8),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Connect)?
    .collect();
    if addresses.is_empty() || addresses.iter().any(|a| !public(a.ip())) {
        return Err(Failure::Config);
    }
    let mut last = Failure::Connect;
    for addr in addresses {
        match timeout(Duration::from_secs(8), TcpStream::connect(addr)).await {
            Err(_) => last = Failure::Timeout,
            Ok(Err(_)) => last = Failure::Connect,
            Ok(Ok(s)) => return Ok(s),
        }
    }
    Err(last)
}
pub(super) async fn secure(
    host: &str,
    stream: TcpStream,
) -> Outcome<tokio_native_tls::TlsStream<TcpStream>> {
    let connector = native_tls::TlsConnector::new().map_err(|_| Failure::Tls)?;
    timeout(
        Duration::from_secs(12),
        tokio_native_tls::TlsConnector::from(connector).connect(host, stream),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Tls)
}
async fn line<R: tokio::io::AsyncRead + Unpin>(r: &mut BufReader<R>) -> Outcome<String> {
    let mut s = String::new();
    timeout(
        Duration::from_secs(8),
        (&mut *r).take(4097).read_line(&mut s),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Connect)?;
    if s.is_empty() || s.len() > 4096 || !s.ends_with('\n') {
        return Err(Failure::Protocol);
    }
    Ok(s)
}
async fn send<W: tokio::io::AsyncWrite + Unpin>(w: &mut W, s: &str) -> Outcome<()> {
    timeout(Duration::from_secs(8), async {
        w.write_all(s.as_bytes()).await?;
        w.flush().await
    })
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Connect)
}
async fn response<R: tokio::io::AsyncRead + Unpin>(r: &mut BufReader<R>, tag: &str) -> Outcome<()> {
    for _ in 0..64 {
        let s = line(r).await?;
        if s.starts_with(tag) {
            return if s.starts_with(&format!("{tag} OK")) {
                Ok(())
            } else {
                Err(Failure::Protocol)
            };
        }
    }
    Err(Failure::Protocol)
}
pub(super) async fn imap(settings: &Value) -> Outcome<()> {
    super::check_transport(settings, false)?;
    let host = settings
        .get("host")
        .and_then(Value::as_str)
        .ok_or(Failure::Config)?;
    let port = settings
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|v| u16::try_from(v).ok())
        .ok_or(Failure::Config)?;
    let security = settings
        .get("security")
        .and_then(Value::as_str)
        .ok_or(Failure::Config)?;
    if !matches!(port, 143 | 993) || !matches!(security, "implicit_tls" | "starttls") {
        return Err(Failure::Config);
    }
    let username = settings
        .get("username")
        .and_then(Value::as_str)
        .ok_or(Failure::Config)?;
    let password = settings
        .get("password")
        .and_then(Value::as_str)
        .ok_or(Failure::Config)?;
    timeout(Duration::from_secs(30), async {
        let stream = connect(host, port).await?;
        let mut secure_reader = if security == "starttls" {
            let mut r = BufReader::new(stream);
            if !line(&mut r).await?.starts_with("* OK") || !r.buffer().is_empty() {
                return Err(Failure::Protocol);
            }
            send(r.get_mut(), "a001 STARTTLS\r\n").await?;
            response(&mut r, "a001").await.map_err(|_| Failure::Tls)?;
            if !r.buffer().is_empty() {
                return Err(Failure::Tls);
            }
            BufReader::new(secure(host, r.into_inner()).await?)
        } else {
            let mut r = BufReader::new(secure(host, stream).await?);
            if !line(&mut r).await?.starts_with("* OK") {
                return Err(Failure::Protocol);
            }
            r
        };
        let r = &mut secure_reader;
        let escape = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
        let user = escape(username);
        let pass = escape(password);
        send(
            r.get_mut(),
            &format!("a002 LOGIN \"{user}\" \"{pass}\"\r\n"),
        )
        .await?;
        response(r, "a002")
            .await
            .map_err(|_| Failure::Authentication)?;
        send(r.get_mut(), "a003 NOOP\r\n").await?;
        response(r, "a003").await?;
        let _ = send(r.get_mut(), "a004 LOGOUT\r\n").await;
        Ok(())
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

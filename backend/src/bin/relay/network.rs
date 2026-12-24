use super::{Failure, Outcome};
use serde_json::Value;
use std::{net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::timeout,
};

#[path = "../common/outbound.rs"]
mod outbound;
pub(super) use luminovia_backend::mail_smtp_transport::valid_server_host as valid_host;
use outbound::public;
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
) -> Outcome<tokio_rustls::client::TlsStream<TcpStream>> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| Failure::Tls)?
        .with_platform_verifier()
        .map_err(|_| Failure::Tls)?
        .with_no_client_auth();
    let server_name =
        rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|_| Failure::Tls)?;
    timeout(
        Duration::from_secs(12),
        tokio_rustls::TlsConnector::from(std::sync::Arc::new(config)).connect(server_name, stream),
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

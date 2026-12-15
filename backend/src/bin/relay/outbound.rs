use super::network::{connect, secure};
use super::{Failure, Outcome};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Duration, timeout},
};

use luminovia_backend::mail_smtp_transport::MAX_MESSAGE_BYTES as LIMIT;
async fn line<S: AsyncReadExt + Unpin>(s: &mut S) -> Outcome<(u16, Vec<u8>)> {
    let mut b = Vec::with_capacity(128);
    loop {
        let x = timeout(Duration::from_secs(8), s.read_u8())
            .await
            .map_err(|_| Failure::Timeout)?
            .map_err(|_| Failure::Protocol)?;
        b.push(x);
        // RFC 5321 limits a complete SMTP response line to 512 octets.
        if b.len() > 512 {
            return Err(Failure::Protocol);
        }
        if b.ends_with(b"\r\n") {
            break;
        }
    }
    if b.len() < 5
        || !b[..3].iter().all(u8::is_ascii_digit)
        || (b.len() > 5 && !matches!(b[3], b' ' | b'-'))
        || b[3..b.len() - 2]
            .iter()
            .any(|c| *c < 0x20 && *c != b'\t' || *c == 0x7f)
    {
        return Err(Failure::Protocol);
    }
    let code = std::str::from_utf8(&b[..3])
        .ok()
        .and_then(|x| x.parse().ok())
        .ok_or(Failure::Protocol)?;
    Ok((code, b))
}
async fn reply<S: AsyncReadExt + Unpin>(s: &mut S) -> Outcome<u16> {
    let (mut c, mut b) = line(s).await?;
    let mut n = 0;
    while b.get(3) == Some(&b'-') {
        if n == 99 {
            return Err(Failure::Protocol);
        }
        let (d, x) = line(s).await?;
        if c != d {
            return Err(Failure::Protocol);
        }
        c = d;
        b = x;
        n += 1;
    }
    Ok(c)
}
async fn cmd<S: AsyncReadExt + AsyncWriteExt + Unpin>(s: &mut S, c: &[u8]) -> Outcome<u16> {
    timeout(Duration::from_secs(8), async {
        s.write_all(c).await?;
        s.write_all(b"\r\n").await
    })
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Connect)?;
    reply(s).await
}

#[derive(Default)]
struct Capabilities {
    starttls: bool,
    plain: bool,
    login: bool,
}
async fn hello<S: AsyncReadExt + AsyncWriteExt + Unpin>(s: &mut S) -> Outcome<Capabilities> {
    timeout(
        Duration::from_secs(8),
        s.write_all(b"EHLO luminovia.internal\r\n"),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Connect)?;
    let mut caps = Capabilities::default();
    for _ in 0..100 {
        let (code, bytes) = line(s).await?;
        if (400..600).contains(&code) {
            return Err(Failure::Rejected(code));
        }
        if code != 250 || !matches!(bytes.get(3), Some(b' ' | b'-' | b'\r')) {
            return Err(Failure::Protocol);
        }
        let text = String::from_utf8_lossy(&bytes[4..]).to_ascii_uppercase();
        let mut words = text.split_ascii_whitespace();
        match words.next() {
            Some("STARTTLS") => caps.starttls = true,
            Some("AUTH") => {
                for word in words {
                    match word {
                        "PLAIN" => caps.plain = true,
                        "LOGIN" => caps.login = true,
                        _ => (),
                    }
                }
            }
            _ => (),
        }
        if bytes[3] != b'-' {
            return Ok(caps);
        }
    }
    Err(Failure::Protocol)
}
async fn login<S: AsyncReadExt + AsyncWriteExt + Unpin>(
    s: &mut S,
    user: &str,
    pass: &str,
) -> Outcome<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let caps = hello(s).await?;
    if caps.plain {
        let auth = STANDARD.encode(format!("\0{user}\0{pass}"));
        let mut code = cmd(s, format!("AUTH PLAIN {auth}").as_bytes()).await?;
        if code == 334 {
            code = cmd(s, auth.as_bytes()).await?;
        }
        if matches!(code, 235 | 503) {
            return Ok(());
        }
        if !caps.login || code == 535 {
            return Err(Failure::Authentication);
        }
    }
    if caps.login
        && cmd(s, b"AUTH LOGIN").await? == 334
        && cmd(s, STANDARD.encode(user).as_bytes()).await? == 334
        && cmd(s, STANDARD.encode(pass).as_bytes()).await? == 235
    {
        return Ok(());
    }
    Err(Failure::Authentication)
}
type Message<'a> = (&'a str, &'a [u8], Option<(&'a str, &'a str)>);
pub(super) async fn smtp(settings: &Value, message: Option<Message<'_>>) -> Outcome<()> {
    timeout(Duration::from_secs(90), async {
        super::check_transport(settings, false)?;
        let host = settings["host"].as_str().ok_or(Failure::Config)?;
        let port = settings["port"]
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(Failure::Config)?;
        let security = settings["security"].as_str().ok_or(Failure::Config)?;
        let user = settings["username"].as_str().ok_or(Failure::Config)?;
        let pass = settings["password"].as_str().ok_or(Failure::Config)?;
        let sender = settings["sender_email"].as_str().unwrap_or_default();
        if (message.is_some() && !super::mailbox(sender)) || user.is_empty() || pass.is_empty() {
            return Err(Failure::Config);
        }
        let tcp = connect(host, port).await?;
        if security == "implicit_tls" {
            let mut s = secure(host, tcp).await?;
            deliver(&mut s, settings, message, user, pass, sender).await
        } else if security == "starttls" {
            let mut s = tcp;
            if reply(&mut s).await? != 220 {
                return Err(Failure::Protocol);
            }
            if !hello(&mut s).await?.starttls {
                return Err(Failure::Protocol);
            }
            if cmd(&mut s, b"STARTTLS").await? != 220 {
                return Err(Failure::Tls);
            }
            let mut s = secure(host, s).await?;
            deliver(&mut s, settings, message, user, pass, sender).await
        } else {
            Err(Failure::Config)
        }
    })
    .await
    .map_err(|_| Failure::Timeout)?
}
async fn deliver<S: AsyncReadExt + AsyncWriteExt + Unpin>(
    s: &mut S,
    settings: &Value,
    message: Option<Message<'_>>,
    user: &str,
    pass: &str,
    sender: &str,
) -> Outcome<()> {
    if settings["security"] == "implicit_tls" && reply(s).await? != 220 {
        return Err(Failure::Protocol);
    }
    login(s, user, pass).await?;
    let Some((recipient, raw, lease)) = message else {
        if cmd(s, b"NOOP").await? != 250 {
            return Err(Failure::Protocol);
        };
        return Ok(());
    };
    if raw.len() > LIMIT || !super::mailbox(recipient) {
        return Err(Failure::Protocol);
    }
    if let Some((id, token)) = lease {
        let authorized = super::ipc::call(
            "authorize_academy_notification_email",
            json!({"p_id":id,"p_lease_token":token,"p_recipient":recipient,
                   "p_transport_version":settings["version"]}),
        )
        .await?;
        if authorized != Value::Bool(true) {
            return Err(Failure::Scope);
        }
    }
    submit(s, sender, recipient, raw).await
}

// The development capture address is fixed. It never receives provider credentials.
pub(super) async fn capture(raw: &[u8], recipient: &str) -> Outcome<()> {
    if raw.is_empty() || raw.len() > LIMIT || !super::mailbox(recipient) {
        return Err(Failure::Protocol);
    }
    let mut stream = timeout(
        Duration::from_secs(8),
        tokio::net::TcpStream::connect(("mailpit", 1025)),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Connect)?;
    if reply(&mut stream).await? != 220 {
        return Err(Failure::Protocol);
    }
    hello(&mut stream).await?;
    submit(&mut stream, "no-reply@example.invalid", recipient, raw).await
}

async fn submit<S: AsyncReadExt + AsyncWriteExt + Unpin>(
    s: &mut S,
    sender: &str,
    recipient: &str,
    raw: &[u8],
) -> Outcome<()> {
    match cmd(s, format!("MAIL FROM:<{sender}>").as_bytes()).await? {
        250 | 251 => (),
        code @ 400..=599 => return Err(Failure::Rejected(code)),
        _ => return Err(Failure::Protocol),
    }
    match cmd(s, format!("RCPT TO:<{recipient}>").as_bytes()).await? {
        250 | 251 => (),
        code @ 400..=599 => return Err(Failure::Rejected(code)),
        _ => return Err(Failure::Protocol),
    }
    match cmd(s, b"DATA").await? {
        354 => (),
        code @ 400..=599 => return Err(Failure::Rejected(code)),
        _ => return Err(Failure::Protocol),
    }
    let mut data = Vec::with_capacity(raw.len() + 4);
    for l in raw.split_inclusive(|b| *b == b'\n') {
        if l.starts_with(b".") {
            data.push(b'.')
        }
        data.extend_from_slice(l)
    }
    if !data.ends_with(b"\r\n") {
        data.extend_from_slice(b"\r\n")
    }
    data.extend_from_slice(b".\r\n");
    s.write_all(&data).await.map_err(|_| Failure::Uncertain)?;
    match reply(s).await.map_err(|_| Failure::Uncertain)? {
        250 => Ok(()),
        code @ 400..=599 => Err(Failure::Rejected(code)),
        _ => Err(Failure::Uncertain),
    }
}

use super::{Config, Failure, Outcome};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::{Duration, timeout},
};

const MAX_MESSAGE: usize = 4 * 1024 * 1024;
const MAX_LINE: usize = 8192;
const COMMAND_LINE_TIMEOUT: Duration = Duration::from_secs(15);
const PRE_DATA_DEADLINE: Duration = Duration::from_secs(30);
const DATA_LINE_TIMEOUT: Duration = Duration::from_secs(15);
const DATA_DEADLINE: Duration = Duration::from_secs(30);
// Exceeds outbound::smtp (55s) + ipc::call (10s) and stays below mail_notice_relay RELAY_REPLY_TIMEOUT (75s).
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(70);
const TIMEOUT_REPLY: &[u8] = b"421 4.4.2 Connection timeout\r\n";

async fn reply(stream: &mut TcpStream, text: &[u8]) -> Outcome<()> {
    timeout(Duration::from_secs(8), stream.write_all(text))
        .await
        .map_err(|_| Failure::Timeout)?
        .map_err(|_| Failure::Protocol)
}
async fn line(
    reader: &mut BufReader<TcpStream>,
    line_limit: Duration,
    phase_deadline: tokio::time::Instant,
) -> Outcome<Vec<u8>> {
    let Some(remaining) = phase_deadline.checked_duration_since(tokio::time::Instant::now()) else {
        return Err(Failure::Timeout);
    };
    let wait = line_limit.min(remaining);
    let mut b = Vec::new();
    let n = timeout(
        wait,
        (&mut *reader)
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut b),
    )
    .await
    .map_err(|_| Failure::Timeout)?
    .map_err(|_| Failure::Protocol)?;
    if n == 0 {
        return Ok(b);
    }
    if b.len() > MAX_LINE {
        return Err(Failure::Protocol);
    }
    Ok(b)
}
async fn read_line_or_421(
    reader: &mut BufReader<TcpStream>,
    line_limit: Duration,
    phase_deadline: tokio::time::Instant,
) -> Outcome<Vec<u8>> {
    match line(reader, line_limit, phase_deadline).await {
        Ok(raw) => Ok(raw),
        Err(Failure::Timeout) => {
            let _ = reply(reader.get_mut(), TIMEOUT_REPLY).await;
            Err(Failure::Timeout)
        }
        Err(err) => Err(err),
    }
}
fn auth_decode(s: &str) -> Option<Vec<Vec<u8>>> {
    STANDARD
        .decode(s)
        .ok()
        .map(|v| v.split(|b| *b == 0).map(|x| x.to_vec()).collect())
}
async fn record(auth_listener: bool, outcome: &str) {
    if auth_listener
        && let Err(err) =
            super::ipc::call("record_auth_mail_activity", json!({"p_outcome":outcome})).await
    {
        eprintln!(
            "failed to record auth mail activity ({outcome}): {}",
            err.code()
        );
    }
}

pub(super) async fn handle(config: &Config, stream: TcpStream, auth_listener: bool) -> Outcome<()> {
    let mut reader = BufReader::new(stream);
    let mut greeted = false;
    let mut authenticated = false;
    let mut sender = false;
    let mut recipient: Option<String> = None;
    let mut pre_data_deadline = tokio::time::Instant::now() + PRE_DATA_DEADLINE;
    reply(
        reader.get_mut(),
        b"220 Luminovia private mail relay ready\r\n",
    )
    .await?;
    loop {
        let raw = read_line_or_421(&mut reader, COMMAND_LINE_TIMEOUT, pre_data_deadline).await?;
        if raw.is_empty() {
            return Ok(());
        }
        if !raw.ends_with(b"\n") {
            let _ = reply(reader.get_mut(), b"500 5.5.2 Invalid command\r\n").await;
            return Err(Failure::Protocol);
        }
        let text = String::from_utf8_lossy(&raw);
        let text = text.trim();
        let (cmd, arg) = text.split_once(' ').unwrap_or((text, ""));
        match cmd.to_ascii_uppercase().as_str() {
            "QUIT" => {
                reply(reader.get_mut(), b"221 2.0.0 Closing connection\r\n").await?;
                return Ok(());
            }
            "NOOP" => reply(reader.get_mut(), b"250 2.0.0 OK\r\n").await?,
            "RSET" => {
                sender = false;
                recipient = None;
                pre_data_deadline = tokio::time::Instant::now() + PRE_DATA_DEADLINE;
                reply(reader.get_mut(), b"250 2.0.0 Reset\r\n").await?
            }
            "EHLO" => {
                greeted = true;
                sender = false;
                recipient = None;
                reply(reader.get_mut(),b"250-Luminovia private relay\r\n250-SIZE 4194304\r\n250-AUTH PLAIN LOGIN\r\n250 8BITMIME\r\n").await?;
            }
            "HELO" => {
                greeted = true;
                sender = false;
                recipient = None;
                reply(reader.get_mut(), b"250 Luminovia private relay\r\n").await?
            }
            "AUTH" => {
                if !greeted || authenticated || sender {
                    reply(reader.get_mut(), b"503 5.5.1 Send EHLO first\r\n").await?;
                    continue;
                }
                let mut p = arg.split_whitespace();
                let mech = p.next().unwrap_or("").to_ascii_uppercase();
                let initial = p.next();
                authenticated = if mech == "PLAIN" {
                    let v = if let Some(x) = initial {
                        x.to_owned()
                    } else {
                        reply(reader.get_mut(), b"334 \r\n").await?;
                        String::from_utf8_lossy(
                            &read_line_or_421(&mut reader, COMMAND_LINE_TIMEOUT, pre_data_deadline)
                                .await?,
                        )
                        .trim()
                        .to_owned()
                    };
                    auth_decode(&v).is_some_and(|v| {
                        v.len() == 3
                            && (v[0].is_empty() || v[0] == v[1])
                            && super::equal(&v[v.len() - 2], config.username.as_bytes())
                            && super::equal(&v[v.len() - 1], config.password.as_bytes())
                    })
                } else if mech == "LOGIN" {
                    let u = if let Some(x) = initial {
                        x.to_owned()
                    } else {
                        reply(reader.get_mut(), b"334 VXNlcm5hbWU6\r\n").await?;
                        String::from_utf8_lossy(
                            &read_line_or_421(&mut reader, COMMAND_LINE_TIMEOUT, pre_data_deadline)
                                .await?,
                        )
                        .trim()
                        .to_owned()
                    };
                    let user = auth_decode(&u);
                    reply(reader.get_mut(), b"334 UGFzc3dvcmQ6\r\n").await?;
                    let pwd =
                        read_line_or_421(&mut reader, COMMAND_LINE_TIMEOUT, pre_data_deadline)
                            .await?;
                    let pw = auth_decode(String::from_utf8_lossy(&pwd).trim());
                    let valid_user = user.is_some_and(|v| {
                        v.len() == 1 && super::equal(&v[0], config.username.as_bytes())
                    });
                    let valid_password = pw.is_some_and(|v| {
                        v.len() == 1 && super::equal(&v[0], config.password.as_bytes())
                    });
                    valid_user & valid_password
                } else {
                    reply(
                        reader.get_mut(),
                        b"504 5.5.4 Authentication mechanism unavailable\r\n",
                    )
                    .await?;
                    continue;
                };
                reply(
                    reader.get_mut(),
                    if authenticated {
                        b"235 2.7.0 Authentication successful\r\n"
                    } else {
                        b"535 5.7.8 Authentication credentials invalid\r\n"
                    },
                )
                .await?;
            }
            "MAIL" => {
                if !authenticated {
                    reply(reader.get_mut(), b"530 5.7.0 Authentication required\r\n").await?;
                } else if !greeted || !arg.to_ascii_uppercase().starts_with("FROM:") {
                    reply(reader.get_mut(), b"501 5.5.2 Invalid MAIL command\r\n").await?;
                } else {
                    sender = true;
                    recipient = None;
                    reply(reader.get_mut(), b"250 2.1.0 Sender accepted\r\n").await?;
                }
            }
            "RCPT" => {
                if !sender || recipient.is_some() || !arg.to_ascii_uppercase().starts_with("TO:") {
                    reply(
                        reader.get_mut(),
                        b"503 5.5.1 Invalid recipient sequence\r\n",
                    )
                    .await?;
                    continue;
                }
                let mut to = arg[3..].trim();
                if to.starts_with('<') && to.ends_with('>') {
                    to = &to[1..to.len() - 1];
                }
                if !super::mailbox(to) {
                    reply(reader.get_mut(), b"501 5.1.3 Invalid recipient\r\n").await?;
                } else {
                    recipient = Some(to.to_owned());
                    reply(reader.get_mut(), b"250 2.1.5 Recipient accepted\r\n").await?;
                }
            }
            "DATA" => {
                let Some(to) = recipient.clone() else {
                    reply(reader.get_mut(), b"503 5.5.1 RCPT TO required\r\n").await?;
                    continue;
                };
                reply(reader.get_mut(), b"354 End data with <CR><LF>.<CR><LF>\r\n").await?;
                let data_deadline = tokio::time::Instant::now() + DATA_DEADLINE;
                let mut data = Vec::new();
                loop {
                    let mut l =
                        read_line_or_421(&mut reader, DATA_LINE_TIMEOUT, data_deadline).await?;
                    if !l.ends_with(b"\n") {
                        return Err(Failure::Protocol);
                    }
                    if l == b".\r\n" || l == b".\n" {
                        break;
                    }
                    if l.starts_with(b"..") {
                        l.remove(0);
                    }
                    if data.len().saturating_add(l.len()) > MAX_MESSAGE {
                        reply(
                            reader.get_mut(),
                            b"552 5.3.4 Message exceeds fixed maximum size\r\n",
                        )
                        .await?;
                        return Err(Failure::Protocol);
                    }
                    if !l.ends_with(b"\r\n") {
                        l.pop();
                        l.extend_from_slice(b"\r\n");
                    }
                    if l[..l.len() - 2].contains(&b'\r') || data.len() + l.len() > MAX_MESSAGE {
                        return Err(Failure::Protocol);
                    }
                    data.extend_from_slice(&l);
                }
                let delivered = timeout(
                    DELIVERY_TIMEOUT,
                    super::deliver(config, &data, &to, auth_listener),
                )
                .await;
                match delivered {
                    Err(_) => {
                        record(auth_listener, "uncertain").await;
                        return Err(Failure::Uncertain);
                    }
                    Ok(Ok(())) => {
                        let ack = reply(reader.get_mut(), b"250 2.0.0 Message accepted\r\n").await;
                        record(auth_listener, "accepted").await;
                        ack?;
                    }
                    Ok(Err(Failure::Uncertain)) => {
                        record(auth_listener, "uncertain").await;
                        return Err(Failure::Uncertain);
                    }
                    Ok(Err(Failure::Rejected(code))) => {
                        reply(
                            reader.get_mut(),
                            if (400..500).contains(&code) {
                                b"451 4.3.0 Mail transport temporarily unavailable\r\n"
                            } else {
                                b"550 5.7.1 Message rejected by configured mail transport\r\n"
                            },
                        )
                        .await?;
                        record(auth_listener, "failed").await;
                    }
                    Ok(Err(Failure::Scope)) => {
                        reply(
                            reader.get_mut(),
                            b"550 5.7.1 Notification no longer authorized\r\n",
                        )
                        .await?
                    }
                    Ok(Err(_)) => {
                        reply(
                            reader.get_mut(),
                            b"451 4.3.0 Mail transport temporarily unavailable\r\n",
                        )
                        .await?;
                        record(auth_listener, "failed").await;
                    }
                }
                sender = false;
                recipient = None;
                pre_data_deadline = tokio::time::Instant::now() + PRE_DATA_DEADLINE;
            }
            _ => reply(reader.get_mut(), b"502 5.5.1 Command not supported\r\n").await?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn slow_loris_command_deadline_replies_421_and_closes() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(stream);
            let deadline = tokio::time::Instant::now() + Duration::from_millis(40);
            read_line_or_421(&mut reader, Duration::from_secs(5), deadline).await
        });
        let mut client = TcpStream::connect(addr).await.unwrap();
        client.write_all(b"EHLO partial").await.unwrap();
        let mut buf = Vec::new();
        tokio::time::timeout(Duration::from_secs(1), client.read_to_end(&mut buf))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(buf, TIMEOUT_REPLY);
        assert!(matches!(server.await.unwrap(), Err(Failure::Timeout)));
    }
}

//! Bounded SMTP submission over an already-connected stream.
//!
//! This is the transport slice for the notification worker; it deliberately
//! does not connect, negotiate TLS, retry, or construct MIME messages.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, split};
use zeroize::{Zeroize, Zeroizing};

pub const MAX_COMMAND_BYTES: usize = 8192;
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_REPLY_LINES: usize = 32;

/// Shared policy for stored mail settings and outbound SMTP/IMAP connections.
pub fn valid_server_host(s: &str) -> bool {
    if s.len() > 253
        || !s.contains('.')
        || !s.bytes().any(|b| b.is_ascii_lowercase())
        || matches!(
            s.rsplit('.').next(),
            Some("localhost" | "local" | "internal" | "test" | "invalid" | "onion")
        )
    {
        return false;
    }
    s.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Connect,
    Greeting,
    Ehlo,
    Authentication,
    Sender,
    Recipient,
    DataCommand,
    DataBody,
    DataReply,
}

/// Mutable delivery state for callers that wrap `deliver` in an outer timeout.
/// It intentionally has no `Debug` implementation. Inspect it after dropping
/// a timed-out future; `DataCommand` and later mean the delivery is uncertain.
pub struct Progress {
    phase: Phase,
}

impl Progress {
    pub fn new() -> Self {
        Self {
            phase: Phase::Connect,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Maps the Python worker's outer wall-budget expiry, separately from I/O errors.
    pub fn deadline_outcome(&self) -> (&'static str, &'static str) {
        if matches!(
            self.phase,
            Phase::DataCommand | Phase::DataBody | Phase::DataReply
        ) {
            ("uncertain", "worker_deadline")
        } else {
            ("retry", "worker_deadline")
        }
    }
}

impl Default for Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// Borrowed SMTP inputs. This type intentionally has no `Debug` implementation.
pub struct Submission<'a> {
    pub ehlo: &'a str,
    pub username: &'a str,
    pub password: &'a str,
    pub sender: &'a str,
    pub recipient: &'a str,
    pub message: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Io(Phase),
    Protocol(Phase),
    Input(&'static str),
    Rejected { phase: Phase, code: u16 },
}

impl Failure {
    /// Stable worker outcome matching the Python notification worker.
    pub fn outcome(&self) -> (&'static str, &'static str) {
        match self {
            Self::Protocol(Phase::DataCommand | Phase::DataBody | Phase::DataReply) => {
                ("uncertain", "smtp_ambiguous")
            }
            Self::Input(_) | Self::Io(Phase::Connect) => ("retry", "smtp_connection"),
            Self::Io(Phase::DataCommand | Phase::DataBody | Phase::DataReply) => {
                ("uncertain", "smtp_ambiguous")
            }
            Self::Io(_) => ("retry", "smtp_connection"),
            Self::Rejected { phase, code } => {
                let category = match phase {
                    Phase::Sender => "smtp_sender_rejected",
                    Phase::Recipient => "smtp_recipient_rejected",
                    Phase::DataCommand => "smtp_explicit_rejection",
                    Phase::DataReply => "smtp_data_rejected",
                    _ => "smtp_explicit_rejection",
                };
                (
                    if (400..500).contains(code) {
                        "retry"
                    } else {
                        "failed"
                    },
                    category,
                )
            }
            Self::Protocol(_) => ("failed", "smtp_explicit_rejection"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Accepted;

fn validate_command_value(value: &str, label: &'static str) -> Result<(), Failure> {
    if value.is_empty() || value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return Err(Failure::Input(label));
    }
    Ok(())
}

fn validate_envelope(value: &str, label: &'static str) -> Result<(), Failure> {
    validate_command_value(value, label)?;
    if !value.is_ascii()
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || matches!(byte, b'<' | b'>'))
    {
        return Err(Failure::Input(label));
    }
    Ok(())
}

async fn read_line<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Vec<u8>, Failure> {
    let mut line = Vec::with_capacity(128);
    loop {
        let mut byte = [0u8; 1];
        let count = reader
            .read(&mut byte)
            .await
            .map_err(|_| Failure::Io(Phase::Greeting))?;
        if count == 0 {
            return Err(Failure::Io(Phase::Greeting));
        }
        line.push(byte[0]);
        if line.len() > MAX_COMMAND_BYTES {
            return Err(Failure::Protocol(Phase::Greeting));
        }
        if byte[0] == b'\n' {
            if line.len() < 2 || line[line.len() - 2] != b'\r' {
                return Err(Failure::Protocol(Phase::Greeting));
            }
            return Ok(line);
        }
    }
}

async fn reply<R: AsyncRead + Unpin>(reader: &mut R, phase: Phase) -> Result<u16, Failure> {
    let mut expected = None;
    for _ in 0..MAX_REPLY_LINES {
        let line = read_line(reader).await.map_err(|e| match e {
            Failure::Io(_) => Failure::Io(phase),
            _ => Failure::Protocol(phase),
        })?;
        if line.len() < 5
            || !line[..3].iter().all(u8::is_ascii_digit)
            || !matches!(line[3], b' ' | b'-')
        {
            return Err(Failure::Protocol(phase));
        }
        let code = ((line[0] - b'0') as u16) * 100
            + ((line[1] - b'0') as u16) * 10
            + (line[2] - b'0') as u16;
        if expected.is_some_and(|prior| prior != code) {
            return Err(Failure::Protocol(phase));
        }
        expected = Some(code);
        let more = line[3] == b'-';
        if !more {
            return Ok(code);
        }
    }
    Err(Failure::Protocol(phase))
}

async fn command<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    reader: &mut R,
    writer: &mut W,
    bytes: &[u8],
    phase: Phase,
) -> Result<u16, Failure> {
    if bytes.len() > MAX_COMMAND_BYTES {
        return Err(Failure::Input("command_too_large"));
    }
    writer
        .write_all(bytes)
        .await
        .map_err(|_| Failure::Io(phase))?;
    writer.flush().await.map_err(|_| Failure::Io(phase))?;
    reply(reader, phase).await
}

/// Submit one already-encoded message; caller owns timeout, connection and TLS.
/// Inputs with CR/LF/NUL in SMTP command values are rejected to prevent injection.
/// The message must be RFC 5321 DATA bytes; dot transparency is applied here.
pub async fn deliver<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    progress: &mut Progress,
    submission: Submission<'_>,
) -> Result<Accepted, Failure> {
    let Submission {
        ehlo,
        username,
        password,
        sender,
        recipient,
        message,
    } = submission;
    validate_envelope(ehlo, "invalid_ehlo")?;
    validate_command_value(username, "invalid_username")?;
    validate_command_value(password, "invalid_password")?;
    validate_envelope(sender, "invalid_sender")?;
    validate_envelope(recipient, "invalid_recipient")?;
    if message.len() > MAX_MESSAGE_BYTES {
        return Err(Failure::Input("message_too_large"));
    }
    let raw_auth_len = username
        .len()
        .checked_add(password.len())
        .and_then(|length| length.checked_add(2))
        .ok_or(Failure::Input("credentials_too_large"))?;
    let max_encoded = MAX_COMMAND_BYTES - b"AUTH PLAIN \r\n".len();
    let encoded_len = raw_auth_len
        .checked_add(2)
        .and_then(|length| length.checked_div(3))
        .and_then(|length| length.checked_mul(4))
        .ok_or(Failure::Input("credentials_too_large"))?;
    if encoded_len > max_encoded {
        return Err(Failure::Input("credentials_too_large"));
    }

    let ehlo_command_len = b"EHLO \r\n"
        .len()
        .checked_add(ehlo.len())
        .ok_or(Failure::Input("command_too_large"))?;
    let sender_command_len = b"MAIL FROM:<>\r\n"
        .len()
        .checked_add(sender.len())
        .ok_or(Failure::Input("command_too_large"))?;
    let recipient_command_len = b"RCPT TO:<>\r\n"
        .len()
        .checked_add(recipient.len())
        .ok_or(Failure::Input("command_too_large"))?;
    if [ehlo_command_len, sender_command_len, recipient_command_len]
        .into_iter()
        .any(|length| length > MAX_COMMAND_BYTES)
    {
        return Err(Failure::Input("command_too_large"));
    }

    let (read_half, mut writer) = split(&mut *stream);
    let mut reader = BufReader::new(read_half);
    progress.phase = Phase::Greeting;
    let code = reply(&mut reader, Phase::Greeting).await?;
    if code != 220 {
        return Err(Failure::Rejected {
            phase: Phase::Greeting,
            code,
        });
    }
    progress.phase = Phase::Ehlo;
    let code = command(
        &mut reader,
        &mut writer,
        format!("EHLO {ehlo}\r\n").as_bytes(),
        Phase::Ehlo,
    )
    .await?;
    if code != 250 {
        return Err(Failure::Rejected {
            phase: Phase::Ehlo,
            code,
        });
    }

    let code = {
        let mut auth = Zeroizing::new(Vec::with_capacity(raw_auth_len));
        auth.push(0);
        auth.extend_from_slice(username.as_bytes());
        auth.push(0);
        auth.extend_from_slice(password.as_bytes());
        let encoded = Zeroizing::new(STANDARD.encode(&*auth));
        auth.zeroize();
        let mut auth_line =
            Zeroizing::new(Vec::with_capacity(encoded_len + b"AUTH PLAIN \r\n".len()));
        auth_line.extend_from_slice(b"AUTH PLAIN ");
        auth_line.extend_from_slice(encoded.as_bytes());
        auth_line.extend_from_slice(b"\r\n");
        progress.phase = Phase::Authentication;
        command(&mut reader, &mut writer, &auth_line, Phase::Authentication).await?
    };
    if code != 235 {
        return Err(Failure::Rejected {
            phase: Phase::Authentication,
            code,
        });
    }

    progress.phase = Phase::Sender;
    let code = command(
        &mut reader,
        &mut writer,
        format!("MAIL FROM:<{sender}>\r\n").as_bytes(),
        Phase::Sender,
    )
    .await?;
    if code != 250 {
        return Err(Failure::Rejected {
            phase: Phase::Sender,
            code,
        });
    }
    progress.phase = Phase::Recipient;
    let code = command(
        &mut reader,
        &mut writer,
        format!("RCPT TO:<{recipient}>\r\n").as_bytes(),
        Phase::Recipient,
    )
    .await?;
    if !matches!(code, 250 | 251) {
        return Err(Failure::Rejected {
            phase: Phase::Recipient,
            code,
        });
    }

    // Record the at-least-once uncertainty boundary before issuing DATA, as smtplib does.
    progress.phase = Phase::DataCommand;
    let code = command(&mut reader, &mut writer, b"DATA\r\n", Phase::DataCommand).await?;
    if code != 354 {
        return Err(Failure::Rejected {
            phase: Phase::DataCommand,
            code,
        });
    }
    let body = dot_transparent(message);
    progress.phase = Phase::DataBody;
    writer
        .write_all(&body)
        .await
        .map_err(|_| Failure::Io(Phase::DataBody))?;
    writer
        .write_all(b".\r\n")
        .await
        .map_err(|_| Failure::Io(Phase::DataBody))?;
    writer
        .flush()
        .await
        .map_err(|_| Failure::Io(Phase::DataBody))?;
    progress.phase = Phase::DataReply;
    let code = reply(&mut reader, Phase::DataReply).await?;
    if code != 250 {
        if !(400..600).contains(&code) {
            return Err(Failure::Protocol(Phase::DataReply));
        }
        return Err(Failure::Rejected {
            phase: Phase::DataReply,
            code,
        });
    }
    Ok(Accepted)
}

fn dot_transparent(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len().saturating_add(8));
    let mut at_line_start = true;
    for &byte in message {
        if at_line_start && byte == b'.' {
            out.push(b'.');
        }
        out.push(byte);
        at_line_start = byte == b'\n';
    }
    if !message.ends_with(b"\r\n") {
        out.extend_from_slice(b"\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn test_deliver<S: AsyncRead + AsyncWrite + Unpin>(
        stream: &mut S,
        message: &[u8],
    ) -> Result<Accepted, Failure> {
        let mut progress = Progress::new();
        deliver(
            stream,
            &mut progress,
            Submission {
                ehlo: "worker.example",
                username: "user",
                password: "secret",
                sender: "sender@example.invalid",
                recipient: "to@example.invalid",
                message,
            },
        )
        .await
    }

    async fn transcript(
        responses: &'static [u8],
        expected: &'static [u8],
        message: &'static [u8],
    ) -> Result<Accepted, Failure> {
        let (mut client, mut relay) = tokio::io::duplex(16 * 1024);
        let server = async move {
            relay.write_all(responses).await.unwrap();
            let mut captured = vec![0; expected.len()];
            relay.read_exact(&mut captured).await.unwrap();
            assert_eq!(captured, expected);
        };
        let client = test_deliver(&mut client, message);
        let (result, ()) = tokio::join!(client, server);
        result
    }

    #[tokio::test]
    async fn accepts_multiline_ehlo_and_dot_transparent_data() {
        let responses = b"220 ready\r\n250-relay\r\n250-SIZE 4194304\r\n250-AUTH PLAIN LOGIN\r\n250 8BITMIME\r\n235 ok\r\n250 sender\r\n251 recipient\r\n354 data\r\n250 queued\r\n";
        let expected = b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\nDATA\r\n..leading\r\nbody\r\n.\r\n";
        assert_eq!(
            transcript(responses, expected, b".leading\r\nbody\r\n").await,
            Ok(Accepted)
        );
    }

    #[tokio::test]
    async fn records_explicit_data_rejection_and_lost_final_reply_differently() {
        let rejected =
            b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n250 rcpt\r\n554 denied\r\n";
        let expected = b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\nDATA\r\n";
        let failure = transcript(rejected, expected, b"message\r\n")
            .await
            .unwrap_err();
        assert_eq!(
            failure,
            Failure::Rejected {
                phase: Phase::DataCommand,
                code: 554
            }
        );
        assert_eq!(failure.outcome(), ("failed", "smtp_explicit_rejection"));

        let (mut client, mut relay) = tokio::io::duplex(4096);
        let server = async move {
            relay
                .write_all(
                    b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n250 rcpt\r\n354 data\r\n",
                )
                .await
                .unwrap();
            let expected = b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\nDATA\r\nmessage\r\n.\r\n";
            let mut captured = vec![0; expected.len()];
            relay.read_exact(&mut captured).await.unwrap();
            assert_eq!(captured, expected);
        };
        let send = test_deliver(&mut client, b"message\r\n");
        let (result, ()) = tokio::join!(send, server);
        let failure = result.unwrap_err();
        assert_eq!(failure, Failure::Io(Phase::DataReply));
        assert_eq!(failure.outcome(), ("uncertain", "smtp_ambiguous"));
    }

    #[tokio::test]
    async fn cancellation_during_data_command_leaves_uncertainty_progress() {
        let (mut client, mut relay) = tokio::io::duplex(4096);
        let (data_seen, cancel) = tokio::sync::oneshot::channel();
        let (release, peer_release) = tokio::sync::oneshot::channel();
        let server = async move {
            relay
                .write_all(b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n250 rcpt\r\n")
                .await
                .unwrap();
            let expected = b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\nDATA\r\n";
            let mut captured = vec![0; expected.len()];
            relay.read_exact(&mut captured).await.unwrap();
            assert_eq!(captured, expected);
            data_seen.send(()).unwrap();
            peer_release.await.unwrap();
        };
        let cancelled = async {
            let mut progress = Progress::new();
            {
                let send = deliver(
                    &mut client,
                    &mut progress,
                    Submission {
                        ehlo: "worker.example",
                        username: "user",
                        password: "secret",
                        sender: "sender@example.invalid",
                        recipient: "to@example.invalid",
                        message: b"body\r\n",
                    },
                );
                tokio::pin!(send);
                let cancel_result = tokio::select! {
                    _result = &mut send => panic!("expected cancellation during DATA"),
                    result = cancel => result,
                };
                assert!(cancel_result.is_ok());
            }
            assert_eq!(progress.phase(), Phase::DataCommand);
            assert_eq!(
                progress.deadline_outcome(),
                ("uncertain", "worker_deadline")
            );
            release.send(()).unwrap();
        };
        tokio::join!(cancelled, server);
    }

    async fn rejects(phase: Phase) -> Failure {
        let (mut client, mut relay) = tokio::io::duplex(4096);
        let server = async move {
            let (responses, expected) = match phase {
                Phase::Sender => (
                    &b"220 ready\r\n250 relay\r\n235 ok\r\n451 temporary\r\n"[..],
                    &b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\n"[..],
                ),
                Phase::Recipient => (
                    &b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n451 temporary\r\n"[..],
                    &b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\n"[..],
                ),
                Phase::DataCommand => (
                    &b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n250 rcpt\r\n451 temporary\r\n"[..],
                    &b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\nDATA\r\n"[..],
                ),
                Phase::DataReply => (
                    &b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n250 rcpt\r\n354 data\r\n451 temporary\r\n"[..],
                    &b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\nDATA\r\nbody\r\n.\r\n"[..],
                ),
                _ => unreachable!(),
            };
            relay.write_all(responses).await.unwrap();
            let mut captured = vec![0; expected.len()];
            relay.read_exact(&mut captured).await.unwrap();
            assert_eq!(captured, expected);
        };
        let send = test_deliver(&mut client, b"body\r\n");
        let (result, ()) = tokio::join!(send, server);
        result.unwrap_err()
    }

    #[tokio::test]
    async fn temporary_rejections_and_malformed_final_reply_are_classified_from_transcripts() {
        for phase in [
            Phase::Sender,
            Phase::Recipient,
            Phase::DataCommand,
            Phase::DataReply,
        ] {
            let failure = rejects(phase).await;
            assert_eq!(failure.outcome().0, "retry");
            assert_eq!(failure, Failure::Rejected { phase, code: 451 });
        }

        let (mut client, mut relay) = tokio::io::duplex(4096);
        let server = async move {
            relay.write_all(b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n250 rcpt\r\n354 data\r\nbogus\r\n").await.unwrap();
            let expected = b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\nDATA\r\nbody\r\n.\r\n";
            let mut captured = vec![0; expected.len()];
            relay.read_exact(&mut captured).await.unwrap();
            assert_eq!(captured, expected);
        };
        let send = test_deliver(&mut client, b"body\r\n");
        let (result, ()) = tokio::join!(send, server);
        let failure = result.unwrap_err();
        assert_eq!(failure, Failure::Protocol(Phase::DataReply));
        assert_eq!(failure.outcome(), ("uncertain", "smtp_ambiguous"));
    }

    #[tokio::test]
    async fn non_error_final_data_status_is_ambiguous() {
        let responses = b"220 ready\r\n250 relay\r\n235 ok\r\n250 sender\r\n250 rcpt\r\n354 data\r\n354 still data\r\n";
        let expected = b"EHLO worker.example\r\nAUTH PLAIN AHVzZXIAc2VjcmV0\r\nMAIL FROM:<sender@example.invalid>\r\nRCPT TO:<to@example.invalid>\r\nDATA\r\nbody\r\n.\r\n";
        let failure = transcript(responses, expected, b"body\r\n")
            .await
            .unwrap_err();
        assert_eq!(failure, Failure::Protocol(Phase::DataReply));
        assert_eq!(failure.outcome(), ("uncertain", "smtp_ambiguous"));
    }

    #[test]
    fn preserves_lf_and_bare_cr_and_adds_terminal_crlf() {
        assert_eq!(dot_transparent(b"a\nb\r"), b"a\nb\r\r\n");
        assert_eq!(dot_transparent(b""), b"\r\n");
        assert_eq!(
            Progress::default().deadline_outcome(),
            ("retry", "worker_deadline")
        );
    }

    #[tokio::test]
    async fn rejects_command_injection_before_writing() {
        let (mut client, _relay) = tokio::io::duplex(32);
        let mut progress = Progress::new();
        let error = deliver(
            &mut client,
            &mut progress,
            Submission {
                ehlo: "worker\r\nQUIT",
                username: "user",
                password: "secret",
                sender: "a@b.invalid",
                recipient: "c@d.invalid",
                message: b"x",
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error, Failure::Input("invalid_ehlo"));
    }
}

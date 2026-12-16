use serde::Deserialize;
use serde_json::{Value, json};

/// A test never takes a caller-selected destination. Only SMTP can send a
/// message and its address comes from the authenticated account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailCheck {
    Smtp,
    SmtpToSelf,
    Imap,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    input: MailCheck,
}

// Serde's derived struct decoder also accepts positional arrays. Both
// the IPC and public boundaries require a JSON object with unique keys.
impl<'de> Deserialize<'de> for MailCheck {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{Error, MapAccess, Visitor};
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = MailCheck;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a mail check object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<MailCheck, A::Error> {
                let mut protocol = None;
                let mut send = false;
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "protocol" if protocol.is_none() => {
                            protocol = Some(map.next_value::<String>()?)
                        }
                        "send_to_self" if !send && map.next_value::<bool>()? => send = true,
                        _ => return Err(A::Error::custom("unexpected mail option")),
                    }
                }
                match (protocol.as_deref(), send) {
                    (Some("smtp"), true) => Ok(MailCheck::SmtpToSelf),
                    (Some("smtp"), false) => Ok(MailCheck::Smtp),
                    (Some("imap"), false) => Ok(MailCheck::Imap),
                    _ => Err(A::Error::custom("invalid mail check")),
                }
            }
        }
        d.deserialize_map(Fields)
    }
}
impl MailCheck {
    pub fn parse(body: &[u8]) -> Option<Self> {
        serde_json::from_slice(body).ok()
    }
    pub fn protocol(self) -> &'static str {
        match self {
            Self::Imap => "imap",
            Self::Smtp | Self::SmtpToSelf => "smtp",
        }
    }
}

/// The identity IPC wrapper uses exactly the same schema as HTTP.
pub fn mail_test_input(body: &[u8]) -> Value {
    if !body.trim_ascii_start().starts_with(b"{") {
        return Value::Null;
    }
    match serde_json::from_slice::<Envelope>(body)
        .ok()
        .map(|v| v.input)
    {
        Some(MailCheck::SmtpToSelf) => json!({"protocol":"smtp","send_to_self":true}),
        Some(check) => json!({"protocol":check.protocol()}),
        None => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn http_and_ipc_agree_on_exact_mail_commands() {
        for (body, expected) in [
            (r#"{"protocol":"smtp"}"#, Some(MailCheck::Smtp)),
            (r#"{"protocol":"imap"}"#, Some(MailCheck::Imap)),
            (
                r#"{"protocol":"smtp","send_to_self":true}"#,
                Some(MailCheck::SmtpToSelf),
            ),
            (r#"{"protocol":"imap","send_to_self":true}"#, None),
            (r#"{"protocol":"smtp","send_to_self":null}"#, None),
            (r#"{"protocol":"smtp","send_to_self":false}"#, None),
            (
                r#"{"protocol":"smtp","recipient":"other@example.org"}"#,
                None,
            ),
            (r#"{"protocol":"imap","protocol":"smtp"}"#, None),
            (r#"{"protocol":"imap"},"input":{"protocol":"smtp"}"#, None),
            (r#"{"protocol":"pop3"}"#, None),
            (r#"["smtp"]"#, None),
        ] {
            assert_eq!(MailCheck::parse(body.as_bytes()), expected, "{body}");
            let ipc = format!(r#"{{"input":{body}}}"#);
            assert_eq!(
                mail_test_input(ipc.as_bytes()),
                expected.map_or(Value::Null, |_| serde_json::from_str(body).unwrap())
            );
        }
    }
}

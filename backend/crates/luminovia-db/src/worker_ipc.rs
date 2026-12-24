//! Private authenticated Unix socket transport shared by native workers.
//! Family and operation names are compile-time implementation details.

use std::{path::Path, time::Duration};

use hmac::{Hmac, KeyInit, Mac};
use serde::{
    Deserialize, Serialize,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::{Map, Number, Value};
use sha2::Sha256;
use std::{
    collections::HashSet,
    fmt,
    io::{self, Write},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::{Instant, timeout_at},
};
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
pub(crate) enum Family {
    Entry,
    Identity,
    Mail,
    Removal,
    Webhook,
}

impl Family {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Entry => b"entry",
            Self::Identity => b"identity",
            Self::Mail => b"mail",
            Self::Removal => b"removal",
            Self::Webhook => b"webhook",
        }
    }
    pub(crate) fn request_limit(self) -> usize {
        match self {
            Self::Mail => 8192,
            Self::Entry | Self::Identity | Self::Webhook => 16384,
            Self::Removal => 32 * 1024,
        }
    }
    pub(crate) fn response_limit(self) -> usize {
        match self {
            Self::Entry | Self::Identity | Self::Mail => 65536,
            Self::Removal => 8 * 1024 * 1024,
            Self::Webhook => 131072,
        }
    }
    fn call_limit(self) -> Duration {
        match self {
            Self::Entry | Self::Identity | Self::Removal => Duration::from_secs(12),
            Self::Mail => Duration::from_secs(20),
            Self::Webhook => Duration::from_secs(10),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Error {
    Configuration,
    Argument,
    Deadline,
    Unavailable,
    Peer,
    Large,
    Reply,
    Server,
    Declined(u16),
}

pub(crate) struct Client<'a> {
    key: &'a Zeroizing<String>,
    path: &'a Path,
    uid: u32,
    family: Family,
}
impl<'a> Client<'a> {
    pub(crate) fn new(
        key: &'a Zeroizing<String>,
        path: &'a Path,
        uid: u32,
        family: Family,
    ) -> Result<Self, Error> {
        if key.len() != 64
            || !key.bytes().all(|b| b.is_ascii_hexdigit())
            || !path.is_absolute()
            || uid == 0
        {
            return Err(Error::Configuration);
        }
        Ok(Self {
            key,
            path,
            uid,
            family,
        })
    }
    pub(crate) async fn call<T, A, F>(
        &self,
        op: &'static str,
        args: A,
        started: Instant,
        deadline: Instant,
        max_wait: Duration,
        decode: F,
    ) -> Result<T, Error>
    where
        A: Serialize,
        F: FnOnce(Value) -> Result<T, Error>,
    {
        let bound = started + max_wait.min(self.family.call_limit());
        let deadline = deadline.min(bound);
        self.call_with_limit(op, args, started, deadline, decode)
            .await
    }

    pub(crate) async fn wait_wakeup(
        &self,
        channel: &'static str,
        since: u64,
        wait: Duration,
    ) -> Result<(u64, bool), Error> {
        #[derive(Serialize)]
        struct WaitArgs<'a> {
            channel: &'a str,
            since: u64,
            timeout_ms: u64,
        }
        let clamped = wait.clamp(Duration::from_millis(100), Duration::from_secs(45));
        let timeout_ms = u64::try_from(clamped.as_millis()).map_err(|_| Error::Argument)?;
        let started = Instant::now();
        let deadline = started + clamped + Duration::from_secs(5);
        self.call_with_limit(
            "wait_queue",
            WaitArgs {
                channel,
                since,
                timeout_ms,
            },
            started,
            deadline,
            |value| {
                let obj = value.as_object().ok_or(Error::Reply)?;
                if obj.len() != 2 {
                    return Err(Error::Reply);
                }
                let seq = obj.get("seq").and_then(Value::as_u64).ok_or(Error::Reply)?;
                let notified = obj
                    .get("notified")
                    .and_then(Value::as_bool)
                    .ok_or(Error::Reply)?;
                Ok((seq, notified))
            },
        )
        .await
    }

    async fn call_with_limit<T, A, F>(
        &self,
        op: &'static str,
        args: A,
        started: Instant,
        deadline: Instant,
        decode: F,
    ) -> Result<T, Error>
    where
        A: Serialize,
        F: FnOnce(Value) -> Result<T, Error>,
    {
        if started >= deadline {
            return Err(Error::Deadline);
        }
        let key = self.key.as_bytes();
        let path = self.path;
        let uid = self.uid;
        let family = self.family;
        timeout_at(deadline, async move {
            let request = encode_request(op, &args, family.request_limit())?;
            ensure_before(deadline)?;
            let mut s = UnixStream::connect(path)
                .await
                .map_err(|_| Error::Unavailable)?;
            ensure_before(deadline)?;
            let cred = s.peer_cred().map_err(|_| Error::Unavailable)?;
            if cred.uid() != uid {
                return Err(Error::Peer);
            }
            ensure_before(deadline)?;
            let mut challenge = [0; 32];
            s.read_exact(&mut challenge)
                .await
                .map_err(|_| Error::Unavailable)?;
            ensure_before(deadline)?;
            s.write_all(&(request.len() as u32).to_be_bytes())
                .await
                .map_err(|_| Error::Unavailable)?;
            s.write_all(
                &mac(key, family, 1, &challenge, &request)
                    .finalize()
                    .into_bytes(),
            )
            .await
            .map_err(|_| Error::Unavailable)?;
            s.write_all(&request)
                .await
                .map_err(|_| Error::Unavailable)?;
            ensure_before(deadline)?;
            let mut n = [0; 4];
            s.read_exact(&mut n).await.map_err(|_| Error::Unavailable)?;
            let len = u32::from_be_bytes(n) as usize;
            if !(1..=family.response_limit()).contains(&len) {
                return Err(Error::Reply);
            }
            let mut tag = [0; 32];
            s.read_exact(&mut tag)
                .await
                .map_err(|_| Error::Unavailable)?;
            let mut bytes = Zeroizing::new(vec![0; len]);
            s.read_exact(&mut bytes)
                .await
                .map_err(|_| Error::Unavailable)?;
            ensure_before(deadline)?;
            mac(key, family, 2, &challenge, &bytes)
                .verify_slice(&tag)
                .map_err(|_| Error::Reply)?;
            let data = decode_reply(&bytes)?;
            ensure_before(deadline)?;
            let value = decode(data)?;
            ensure_before(deadline)?;
            Ok(value)
        })
        .await
        .map_err(|_| Error::Deadline)?
    }
}
fn ensure_before(deadline: Instant) -> Result<(), Error> {
    if Instant::now() >= deadline {
        Err(Error::Deadline)
    } else {
        Ok(())
    }
}
pub(crate) fn mac(
    key: &[u8],
    family: Family,
    domain: u8,
    challenge: &[u8; 32],
    body: &[u8],
) -> Hmac<Sha256> {
    let Ok(mut h) = Hmac::<Sha256>::new_from_slice(key) else {
        panic!("HMAC-SHA256 accepts any key length");
    };
    h.update(&[domain]);
    h.update(family.bytes());
    h.update(challenge);
    h.update(body);
    h
}
struct Bounded {
    bytes: Zeroizing<Vec<u8>>,
    limit: usize,
    exceeded: bool,
}
impl Write for Bounded {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if self.bytes.len().saturating_add(b.len()) > self.limit {
            self.exceeded = true;
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.bytes.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub(crate) fn encode_request<A: Serialize>(
    op: &str,
    args: &A,
    limit: usize,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    let mut w = Bounded {
        bytes: Zeroizing::new(Vec::new()),
        limit,
        exceeded: false,
    };
    if w.write_all(op.as_bytes())
        .and_then(|_| w.write_all(&[0]))
        .is_err()
    {
        return Err(if w.exceeded {
            Error::Large
        } else {
            Error::Argument
        });
    }
    if serde_json::to_writer(&mut w, args).is_err() {
        return Err(if w.exceeded {
            Error::Large
        } else {
            Error::Argument
        });
    }
    Ok(w.bytes)
}
struct Strict(Value);
impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(StrictVisitor)
    }
}
struct StrictVisitor;
impl<'de> Visitor<'de> for StrictVisitor {
    type Value = Strict;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("strict JSON value")
    }
    fn visit_unit<E>(self) -> Result<Strict, E> {
        Ok(Strict(Value::Null))
    }
    fn visit_none<E>(self) -> Result<Strict, E> {
        Ok(Strict(Value::Null))
    }
    fn visit_bool<E>(self, v: bool) -> Result<Strict, E> {
        Ok(Strict(Value::Bool(v)))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Strict, E> {
        Ok(Strict(Value::Number(Number::from(v))))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Strict, E> {
        Ok(Strict(Value::Number(Number::from(v))))
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> Result<Strict, E> {
        Number::from_f64(v)
            .map(|n| Strict(Value::Number(n)))
            .ok_or_else(|| E::custom("invalid number"))
    }
    fn visit_str<E>(self, v: &str) -> Result<Strict, E> {
        Ok(Strict(Value::String(v.to_owned())))
    }
    fn visit_string<E>(self, v: String) -> Result<Strict, E> {
        Ok(Strict(Value::String(v)))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Strict, A::Error> {
        let mut v = Vec::new();
        while let Some(Strict(x)) = a.next_element()? {
            v.push(x)
        }
        Ok(Strict(Value::Array(v)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Strict, A::Error> {
        let mut m = Map::new();
        let mut seen = HashSet::new();
        while let Some(k) = a.next_key::<String>()? {
            if !seen.insert(k.clone()) {
                return Err(de::Error::custom("duplicate key"));
            }
            let Strict(v) = a.next_value()?;
            m.insert(k, v);
        }
        Ok(Strict(Value::Object(m)))
    }
}
pub(crate) fn decode_reply(bytes: &[u8]) -> Result<Value, Error> {
    let mut d = serde_json::Deserializer::from_slice(bytes);
    let Strict(v) = Strict::deserialize(&mut d).map_err(|_| Error::Reply)?;
    d.end().map_err(|_| Error::Reply)?;
    let mut m = v.as_object().cloned().ok_or(Error::Reply)?;
    if m.len() != 2 || !m.contains_key("data") || !m.contains_key("error") {
        return Err(Error::Reply);
    }
    let error = m.remove("error").ok_or(Error::Reply)?;
    if !error.is_null() {
        return Err(match error.get("code").and_then(Value::as_str) {
            Some("42501") => Error::Declined(403),
            Some("22023") => Error::Declined(400),
            Some("40001" | "PT409") => Error::Declined(409),
            Some("PT429") => Error::Declined(429),
            _ => Error::Server,
        });
    }
    m.remove("data").ok_or(Error::Reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn family_is_authenticated_and_limits_are_distinct() {
        let challenge = [3; 32];
        let body = b"fixture";
        let key = vec![b'c'; 64];
        assert_ne!(
            mac(&key, Family::Mail, 1, &challenge, body)
                .finalize()
                .into_bytes(),
            mac(&key, Family::Webhook, 1, &challenge, body)
                .finalize()
                .into_bytes()
        );
        assert_eq!(Family::Webhook.request_limit(), 16384);
        assert_eq!(Family::Webhook.response_limit(), 131072);
    }
    #[test]
    fn request_bound_checked_during_serialization_and_reply_is_strict() {
        assert!(matches!(
            encode_request("op", &"x".repeat(100), 8),
            Err(Error::Large)
        ));
        assert_eq!(
            decode_reply(br#"{"data":false,"error":null}"#).unwrap(),
            Value::Bool(false)
        );
        for b in [
            br#"{"data":1,"data":2,"error":null}"#.as_slice(),
            br#"{"data":{"x":1,"x":2},"error":null}"#,
            br#"{"data":1,"error":null,"other":0}"#,
        ] {
            assert!(matches!(decode_reply(b), Err(Error::Reply)));
        }
    }
}

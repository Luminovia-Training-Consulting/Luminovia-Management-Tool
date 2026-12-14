//! Typed client for the authenticated local mail-worker socket.
//!
//! The caller provisions the protected key, absolute socket path, and expected
//! nonroot worker UID independently. This adapter makes one fresh connection
//! per operation and never retries an incomplete or ambiguous exchange.
//! Compared with Python's default JSON decoder, it rejects duplicate keys in
//! the envelope and nested prepared value. Lease arrays are also checked for
//! canonical IDs, unique message IDs, unknown lease-object fields, and the
//! requested batch bound here. It accepts RFC 8259 JSON only; Python's decoder
//! also accepts nonstandard `NaN`/infinity spellings.
//! Prepared payload semantics remain the round/assembly adapter's responsibility.

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        collections::HashSet,
        fmt,
        io::{self, Write},
        path::{Path, PathBuf},
        time::Duration,
    };

    use hmac::{Hmac, Mac};
    use serde::{
        Deserialize, Serialize,
        de::{self, MapAccess, SeqAccess, Visitor},
    };
    use serde_json::{Map, Number, Value};
    use sha2::Sha256;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
        time::{Instant, timeout_at},
    };
    use zeroize::Zeroizing;

    use crate::{invoice_repository::mail_worker::Lease, mail_notice_round::NotificationQueue};

    const FAMILY: &[u8] = b"mail";
    const TAG_SIZE: usize = 32;
    const MAX_REQUEST_BYTES: usize = 8_192;
    const MAX_RESPONSE_BYTES: usize = 65_536;
    const MAX_BATCH: usize = 20;
    const MAX_REFRESHED: u64 = 100_000;
    const MAX_CALL_WAIT: Duration = Duration::from_secs(20);

    /// Fixed, value-free queue failures. Display text never includes input,
    /// response bytes, socket paths, lease data, or credentials.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum QueueError {
        InvalidConfiguration,
        InvalidArgument,
        Deadline,
        Unavailable,
        PeerRejected,
        RequestTooLarge,
        InvalidReply,
        ServerRejected,
    }

    impl fmt::Display for QueueError {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str(match self {
                Self::InvalidConfiguration => "Mail queue configuration is invalid",
                Self::InvalidArgument => "Mail queue request is invalid",
                Self::Deadline => "Mail queue deadline elapsed",
                Self::Unavailable => "Mail queue is unavailable",
                Self::PeerRejected => "Mail queue peer is not trusted",
                Self::RequestTooLarge => "Mail queue request exceeds its size limit",
                Self::InvalidReply => "Mail queue reply is invalid",
                Self::ServerRejected => "Mail queue request was declined",
            })
        }
    }

    impl std::error::Error for QueueError {}

    /// Borrowed protected key and independently trusted socket identity.
    /// This type intentionally has no `Debug` implementation.
    pub struct MailNoticeQueue<'a> {
        key: &'a Zeroizing<String>,
        socket_path: PathBuf,
        expected_uid: u32,
    }

    impl<'a> MailNoticeQueue<'a> {
        /// Build a client from caller-owned provisioning values. The HMAC key
        /// remains literal ASCII hex and is never decoded or copied.
        pub fn new(
            key: &'a Zeroizing<String>,
            socket_path: &Path,
            expected_uid: u32,
        ) -> Result<Self, QueueError> {
            if !valid_key(key.as_bytes()) || !socket_path.is_absolute() || expected_uid == 0 {
                return Err(QueueError::InvalidConfiguration);
            }
            Ok(Self {
                key,
                socket_path: socket_path.to_path_buf(),
                expected_uid,
            })
        }

        async fn call<T, A, F>(
            &self,
            started: Instant,
            operation: &'static str,
            args: A,
            caller_deadline: Instant,
            max_wait: Duration,
            decode: F,
        ) -> Result<T, QueueError>
        where
            A: Serialize,
            F: FnOnce(Value) -> Result<T, QueueError>,
        {
            let deadline = caller_deadline.min(started + max_wait.min(MAX_CALL_WAIT));
            if started >= deadline {
                return Err(QueueError::Deadline);
            }

            let key = self.key.as_bytes();
            let path = &self.socket_path;
            let expected_uid = self.expected_uid;
            timeout_at(deadline, async move {
                let request = encode_request(operation, &args)?;
                ensure_before(deadline)?;

                let mut stream = UnixStream::connect(path)
                    .await
                    .map_err(|_| QueueError::Unavailable)?;
                ensure_before(deadline)?;

                // Check the connected peer before reading its challenge or
                // transmitting any client bytes.
                let credentials = stream.peer_cred().map_err(|_| QueueError::Unavailable)?;
                if credentials.uid() != expected_uid {
                    return Err(QueueError::PeerRejected);
                }
                ensure_before(deadline)?;

                let mut challenge = [0u8; TAG_SIZE];
                stream
                    .read_exact(&mut challenge)
                    .await
                    .map_err(|_| QueueError::Unavailable)?;
                ensure_before(deadline)?;

                let request_size =
                    u32::try_from(request.len()).map_err(|_| QueueError::RequestTooLarge)?;
                stream
                    .write_all(&request_size.to_be_bytes())
                    .await
                    .map_err(|_| QueueError::Unavailable)?;
                stream
                    .write_all(&mac(key, 1, &challenge, &request).finalize().into_bytes())
                    .await
                    .map_err(|_| QueueError::Unavailable)?;
                stream
                    .write_all(&request)
                    .await
                    .map_err(|_| QueueError::Unavailable)?;
                ensure_before(deadline)?;

                let mut size_bytes = [0u8; 4];
                stream
                    .read_exact(&mut size_bytes)
                    .await
                    .map_err(|_| QueueError::Unavailable)?;
                let response_size = u32::from_be_bytes(size_bytes) as usize;
                if !(1..=MAX_RESPONSE_BYTES).contains(&response_size) {
                    return Err(QueueError::InvalidReply);
                }

                let mut response_tag = [0u8; TAG_SIZE];
                stream
                    .read_exact(&mut response_tag)
                    .await
                    .map_err(|_| QueueError::Unavailable)?;
                let mut response = Zeroizing::new(vec![0u8; response_size]);
                stream
                    .read_exact(&mut response)
                    .await
                    .map_err(|_| QueueError::Unavailable)?;
                ensure_before(deadline)?;
                mac(key, 2, &challenge, &response)
                    .verify_slice(&response_tag)
                    .map_err(|_| QueueError::InvalidReply)?;

                let data = decode_reply(&response)?;
                ensure_before(deadline)?;
                let value = decode(data)?;
                ensure_before(deadline)?;
                Ok(value)
            })
            .await
            .map_err(|_| QueueError::Deadline)?
        }
    }

    impl NotificationQueue for MailNoticeQueue<'_> {
        type Error = QueueError;

        async fn refresh_reminders(
            &mut self,
            limit: u32,
            deadline: Instant,
            max_wait: Duration,
        ) -> Result<u32, Self::Error> {
            let started = Instant::now();
            if limit != 100 {
                return Err(QueueError::InvalidArgument);
            }
            let args = RefreshArgs { p_limit: limit };
            self.call(
                started,
                "refresh_notification_reminders",
                args,
                deadline,
                max_wait,
                decode_refresh,
            )
            .await
        }

        async fn lease_emails(
            &mut self,
            limit: usize,
            deadline: Instant,
            max_wait: Duration,
        ) -> Result<Vec<Lease>, Self::Error> {
            let started = Instant::now();
            if !(1..=MAX_BATCH).contains(&limit) {
                return Err(QueueError::InvalidArgument);
            }
            let p_limit = i32::try_from(limit).map_err(|_| QueueError::InvalidArgument)?;
            self.call(
                started,
                "lease_notification_emails",
                LimitArgs { p_limit },
                deadline,
                max_wait,
                move |value| decode_leases(value, limit),
            )
            .await
        }

        async fn prepare(
            &mut self,
            lease: &Lease,
            deadline: Instant,
            max_wait: Duration,
        ) -> Result<Option<Value>, Self::Error> {
            let started = Instant::now();
            validate_lease(lease)?;
            self.call(
                started,
                "prepare_notification_email",
                LeaseArgs {
                    p_id: &lease.id,
                    p_lease_token: &lease.lease_token,
                },
                deadline,
                max_wait,
                |value| {
                    if value.is_null() {
                        Ok(None)
                    } else {
                        Ok(Some(value))
                    }
                },
            )
            .await
        }

        async fn finish(
            &mut self,
            lease: &Lease,
            outcome: &'static str,
            reason: Option<&'static str>,
            deadline: Instant,
            max_wait: Duration,
        ) -> Result<bool, Self::Error> {
            let started = Instant::now();
            validate_lease(lease)?;
            if !matches!(outcome, "accepted" | "retry" | "failed" | "uncertain")
                || reason.is_some_and(|value| !valid_reason(value))
            {
                return Err(QueueError::InvalidArgument);
            }
            self.call(
                started,
                "finish_notification_email",
                FinishArgs {
                    p_id: &lease.id,
                    p_lease_token: &lease.lease_token,
                    p_outcome: outcome,
                    p_error_code: reason,
                },
                deadline,
                max_wait,
                decode_finish,
            )
            .await
        }
    }

    #[derive(Serialize)]
    struct RefreshArgs {
        p_limit: u32,
    }

    #[derive(Serialize)]
    struct LimitArgs {
        p_limit: i32,
    }

    #[derive(Serialize)]
    struct LeaseArgs<'a> {
        p_id: &'a str,
        p_lease_token: &'a str,
    }

    #[derive(Serialize)]
    struct FinishArgs<'a> {
        p_id: &'a str,
        p_lease_token: &'a str,
        p_outcome: &'a str,
        p_error_code: Option<&'a str>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LeaseWire {
        id: String,
        lease_token: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ReplyEnvelope {
        data: StrictValue,
        error: StrictValue,
    }

    struct StrictValue(Value);

    impl<'de> Deserialize<'de> for StrictValue {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            deserializer.deserialize_any(StrictVisitor)
        }
    }

    struct StrictVisitor;

    impl<'de> Visitor<'de> for StrictVisitor {
        type Value = StrictValue;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a JSON value without duplicate object keys")
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(StrictValue(Value::Null))
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(StrictValue(Value::Null))
        }

        fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
            Ok(StrictValue(Value::Bool(value)))
        }

        fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
            Ok(StrictValue(Value::Number(Number::from(value))))
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
            Ok(StrictValue(Value::Number(Number::from(value))))
        }

        fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Number::from_f64(value)
                .map(Value::Number)
                .map(StrictValue)
                .ok_or_else(|| E::custom("invalid JSON number"))
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
            Ok(StrictValue(Value::String(value.to_owned())))
        }

        fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
            Ok(StrictValue(Value::String(value)))
        }

        fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let mut values = Vec::new();
            while let Some(StrictValue(value)) = sequence.next_element()? {
                values.push(value);
            }
            Ok(StrictValue(Value::Array(values)))
        }

        fn visit_map<A>(self, mut object: A) -> Result<Self::Value, A::Error>
        where
            A: MapAccess<'de>,
        {
            let mut values = Map::new();
            let mut seen = HashSet::new();
            while let Some(key) = object.next_key::<String>()? {
                if !seen.insert(key.clone()) {
                    return Err(de::Error::custom("duplicate JSON object key"));
                }
                let StrictValue(value) = object.next_value()?;
                values.insert(key, value);
            }
            Ok(StrictValue(Value::Object(values)))
        }
    }

    struct BoundedRequest {
        bytes: Zeroizing<Vec<u8>>,
        exceeded: bool,
    }

    impl Write for BoundedRequest {
        fn write(&mut self, input: &[u8]) -> io::Result<usize> {
            if self.bytes.len().saturating_add(input.len()) > MAX_REQUEST_BYTES {
                self.exceeded = true;
                return Err(io::ErrorKind::InvalidData.into());
            }
            self.bytes.extend_from_slice(input);
            Ok(input.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn encode_request<A: Serialize>(
        operation: &str,
        args: &A,
    ) -> Result<Zeroizing<Vec<u8>>, QueueError> {
        let mut request = BoundedRequest {
            bytes: Zeroizing::new(Vec::with_capacity(256)),
            exceeded: false,
        };
        request
            .write_all(operation.as_bytes())
            .and_then(|_| request.write_all(&[0]))
            .map_err(|_| QueueError::InvalidArgument)?;
        if serde_json::to_writer(&mut request, args).is_err() {
            return Err(if request.exceeded {
                QueueError::RequestTooLarge
            } else {
                QueueError::InvalidArgument
            });
        }
        Ok(request.bytes)
    }

    fn decode_reply(bytes: &[u8]) -> Result<Value, QueueError> {
        let mut deserializer = serde_json::Deserializer::from_slice(bytes);
        let ReplyEnvelope { data, error } =
            ReplyEnvelope::deserialize(&mut deserializer).map_err(|_| QueueError::InvalidReply)?;
        deserializer.end().map_err(|_| QueueError::InvalidReply)?;
        if !error.0.is_null() {
            return Err(QueueError::ServerRejected);
        }
        Ok(data.0)
    }

    fn valid_key(key: &[u8]) -> bool {
        key.len() == 64 && key.iter().all(u8::is_ascii_hexdigit)
    }

    fn canonical_uuid(value: &str) -> bool {
        crate::identifiers::parse_uuid_bytes(value).is_ok()
            && value.bytes().all(|byte| !byte.is_ascii_uppercase())
    }

    fn decode_leases(value: Value, limit: usize) -> Result<Vec<Lease>, QueueError> {
        let leases: Vec<LeaseWire> =
            serde_json::from_value(value).map_err(|_| QueueError::InvalidReply)?;
        if leases.len() > limit {
            return Err(QueueError::InvalidReply);
        }
        let mut ids = HashSet::with_capacity(leases.len());
        let mut result = Vec::with_capacity(leases.len());
        for item in leases {
            if !canonical_uuid(&item.id)
                || !canonical_uuid(&item.lease_token)
                || !ids.insert(item.id.clone())
            {
                return Err(QueueError::InvalidReply);
            }
            result.push(Lease {
                id: item.id,
                lease_token: item.lease_token,
            });
        }
        Ok(result)
    }

    fn decode_refresh(value: Value) -> Result<u32, QueueError> {
        value
            .as_u64()
            .filter(|count| *count <= MAX_REFRESHED)
            .and_then(|count| u32::try_from(count).ok())
            .ok_or(QueueError::InvalidReply)
    }

    fn decode_finish(value: Value) -> Result<bool, QueueError> {
        value.as_bool().ok_or(QueueError::InvalidReply)
    }

    fn validate_lease(lease: &Lease) -> Result<(), QueueError> {
        if canonical_uuid(&lease.id) && canonical_uuid(&lease.lease_token) {
            Ok(())
        } else {
            Err(QueueError::InvalidArgument)
        }
    }

    fn valid_reason(value: &str) -> bool {
        matches!(
            value,
            "payload_invalid"
                | "smtp_relay_config"
                | "smtp_sender_rejected"
                | "smtp_recipient_rejected"
                | "smtp_data_rejected"
                | "smtp_explicit_rejection"
                | "smtp_ambiguous"
                | "smtp_tls"
                | "smtp_connection"
                | "worker_deadline"
        )
    }

    fn ensure_before(deadline: Instant) -> Result<(), QueueError> {
        if Instant::now() >= deadline {
            Err(QueueError::Deadline)
        } else {
            Ok(())
        }
    }

    fn mac(key: &[u8], domain: u8, challenge: &[u8; TAG_SIZE], payload: &[u8]) -> Hmac<Sha256> {
        let mut hmac =
            Hmac::<Sha256>::new_from_slice(key).expect("caller validates 64 ASCII hex bytes");
        hmac.update(&[domain]);
        hmac.update(FAMILY);
        hmac.update(challenge);
        hmac.update(payload);
        hmac
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{
            fs,
            os::unix::fs::DirBuilderExt,
            sync::atomic::{AtomicU64, Ordering},
        };
        use tokio::{net::UnixListener, time::timeout};

        const FIXTURE_KEY: &str =
            "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
        const ID: &str = "19c6e270-e55b-73d1-87d8-4e01f1f75043";
        const TOKEN: &str = "70b40bbe-4059-4ad9-9536-fc88c933a62f";
        const CHALLENGE: [u8; TAG_SIZE] = [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
            24, 25, 26, 27, 28, 29, 30, 31,
        ];

        struct TestSocketDir(PathBuf);

        impl Drop for TestSocketDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        fn listener() -> (TestSocketDir, UnixListener, PathBuf) {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            loop {
                let dir = std::env::temp_dir().join(format!(
                    "luminovia-mail-queue-test-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                let mut builder = fs::DirBuilder::new();
                builder.mode(0o700);
                if builder.create(&dir).is_err() {
                    continue;
                }
                let path = dir.join("mail.sock");
                let listener = UnixListener::bind(&path).unwrap();
                return (TestSocketDir(dir), listener, path);
            }
        }

        fn current_uid() -> u32 {
            let (peer, _other) = tokio::net::UnixStream::pair().unwrap();
            peer.peer_cred().unwrap().uid()
        }

        fn fixture_key() -> Zeroizing<String> {
            Zeroizing::new(FIXTURE_KEY.to_owned())
        }

        fn hex(bytes: &[u8]) -> String {
            const DIGITS: &[u8; 16] = b"0123456789abcdef";
            let mut out = String::with_capacity(bytes.len() * 2);
            for byte in bytes {
                out.push(DIGITS[(byte >> 4) as usize] as char);
                out.push(DIGITS[(byte & 0x0f) as usize] as char);
            }
            out
        }

        struct Exchange<'a> {
            request_hex: &'a str,
            request_tag_hex: &'a str,
            response: &'a [u8],
            tamper_response_tag: bool,
            declared_size: Option<u32>,
        }

        async fn exchange(listener: &UnixListener, exchange: Exchange<'_>) {
            let (mut peer, _) = listener.accept().await.unwrap();
            peer.write_all(&CHALLENGE).await.unwrap();
            let size = peer.read_u32().await.unwrap() as usize;
            assert!((4..=MAX_REQUEST_BYTES).contains(&size));
            let mut supplied_tag = [0u8; TAG_SIZE];
            peer.read_exact(&mut supplied_tag).await.unwrap();
            let mut request = vec![0u8; size];
            peer.read_exact(&mut request).await.unwrap();
            assert_eq!(hex(&request), exchange.request_hex);
            assert_eq!(hex(&supplied_tag), exchange.request_tag_hex);
            mac(FIXTURE_KEY.as_bytes(), 1, &CHALLENGE, &request)
                .verify_slice(&supplied_tag)
                .unwrap();

            if let Some(size) = exchange.declared_size {
                peer.write_all(&size.to_be_bytes()).await.unwrap();
                std::future::pending::<()>().await;
            }
            let mut signature = mac(FIXTURE_KEY.as_bytes(), 2, &CHALLENGE, exchange.response)
                .finalize()
                .into_bytes();
            if exchange.tamper_response_tag {
                signature[0] ^= 0x80;
            }
            let size = u32::try_from(exchange.response.len()).unwrap();
            peer.write_all(&size.to_be_bytes()).await.unwrap();
            peer.write_all(&signature).await.unwrap();
            peer.write_all(exchange.response).await.unwrap();
        }

        fn queue<'a>(key: &'a Zeroizing<String>, path: &Path) -> MailNoticeQueue<'a> {
            MailNoticeQueue::new(key, path, current_uid()).unwrap()
        }

        fn deadline() -> Instant {
            Instant::now() + Duration::from_secs(3)
        }

        #[tokio::test]
        async fn exact_worker_operations_match_legacy_frames_and_decode_typed_results() {
            if current_uid() == 0 {
                return;
            }
            let (_dir, listener, path) = listener();
            let key = fixture_key();
            let server = tokio::spawn(async move {
                for spec in [
                    Exchange {
                        request_hex: "726566726573685f6e6f74696669636174696f6e5f72656d696e64657273007b22705f6c696d6974223a3130307d",
                        request_tag_hex: "5f2170755e26c8be9a1e5e0a6fc7e6a7e6890e60d74d6cdcb3c243780fdac60a",
                        response: br#"{"data":17,"error":null}"#,
                        tamper_response_tag: false,
                        declared_size: None,
                    },
                    Exchange {
                        request_hex: "6c656173655f6e6f74696669636174696f6e5f656d61696c73007b22705f6c696d6974223a31307d",
                        request_tag_hex: "11a67fb2deb998ef5120051163c403ef8b4fa9c7ccdc46b77dd3faf554ef7c6e",
                        response: br#"{"data":[{"id":"19c6e270-e55b-73d1-87d8-4e01f1f75043","lease_token":"70b40bbe-4059-4ad9-9536-fc88c933a62f"}],"error":null}"#,
                        tamper_response_tag: false,
                        declared_size: None,
                    },
                    Exchange {
                        request_hex: "707265706172655f6e6f74696669636174696f6e5f656d61696c007b22705f6964223a2231396336653237302d653535622d373364312d383764382d346530316631663735303433222c22705f6c656173655f746f6b656e223a2237306234306262652d343035392d346164392d393533362d666338386339333361363266227d",
                        request_tag_hex: "7fea7111d8f1715470adb597faef16e3081001c9e4e61e939676b715e0457524",
                        response: br#"{"data":null,"error":null}"#,
                        tamper_response_tag: false,
                        declared_size: None,
                    },
                    Exchange {
                        request_hex: "707265706172655f6e6f74696669636174696f6e5f656d61696c007b22705f6964223a2231396336653237302d653535622d373364312d383764382d346530316631663735303433222c22705f6c656173655f746f6b656e223a2237306234306262652d343035392d346164392d393533362d666338386339333361363266227d",
                        request_tag_hex: "7fea7111d8f1715470adb597faef16e3081001c9e4e61e939676b715e0457524",
                        response: br#"{"data":{"fixture":"payload"},"error":null}"#,
                        tamper_response_tag: false,
                        declared_size: None,
                    },
                    Exchange {
                        request_hex: "66696e6973685f6e6f74696669636174696f6e5f656d61696c007b22705f6964223a2231396336653237302d653535622d373364312d383764382d346530316631663735303433222c22705f6c656173655f746f6b656e223a2237306234306262652d343035392d346164392d393533362d666338386339333361363266222c22705f6f7574636f6d65223a22756e6365727461696e222c22705f6572726f725f636f6465223a22736d74705f616d626967756f7573227d",
                        request_tag_hex: "d7d773f03da9d62b6110ff26ebc8a1c0e37dcec9782cc5eeb23300e28cda165b",
                        response: br#"{"data":true,"error":null}"#,
                        tamper_response_tag: false,
                        declared_size: None,
                    },
                    Exchange {
                        request_hex: "66696e6973685f6e6f74696669636174696f6e5f656d61696c007b22705f6964223a2231396336653237302d653535622d373364312d383764382d346530316631663735303433222c22705f6c656173655f746f6b656e223a2237306234306262652d343035392d346164392d393533362d666338386339333361363266222c22705f6f7574636f6d65223a226163636570746564222c22705f6572726f725f636f6465223a6e756c6c7d",
                        request_tag_hex: "618c9e976e0f815f5824cce7e799b1d9e02aa35eac4a6e38a979dd3b824127db",
                        response: br#"{"data":false,"error":null}"#,
                        tamper_response_tag: false,
                        declared_size: None,
                    },
                ] {
                    exchange(&listener, spec).await;
                }
            });

            let mut q = queue(&key, &path);
            assert_eq!(
                q.refresh_reminders(100, deadline(), Duration::from_secs(20))
                    .await
                    .unwrap(),
                17
            );
            let leases = q
                .lease_emails(10, deadline(), Duration::from_secs(20))
                .await
                .unwrap();
            assert_eq!(leases.len(), 1);
            assert_eq!(leases[0].id, ID);
            assert_eq!(leases[0].lease_token, TOKEN);
            assert!(
                q.prepare(&leases[0], deadline(), Duration::from_secs(20))
                    .await
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                q.prepare(&leases[0], deadline(), Duration::from_secs(20))
                    .await
                    .unwrap(),
                Some(serde_json::json!({"fixture": "payload"}))
            );
            assert!(
                q.finish(
                    &leases[0],
                    "uncertain",
                    Some("smtp_ambiguous"),
                    deadline(),
                    Duration::from_secs(20),
                )
                .await
                .unwrap()
            );
            assert!(
                !q.finish(
                    &leases[0],
                    "accepted",
                    None,
                    deadline(),
                    Duration::from_secs(20),
                )
                .await
                .unwrap()
            );
            server.await.unwrap();
        }

        #[test]
        fn strict_envelope_rejects_errors_unknown_fields_and_duplicates() {
            assert_eq!(
                decode_reply(br#"{"data":1,"error":null}"#).unwrap(),
                Value::from(1)
            );
            for invalid in [
                &br#"{"data":1,"error":{"code":"08006"}}"#[..],
                &br#"{"data":1,"error":null,"extra":true}"#[..],
                &br#"{"data":1,"data":2,"error":null}"#[..],
                &br#"{"data":{"x":1,"x":2},"error":null}"#[..],
                &br#"{"data":1}"#[..],
            ] {
                assert!(decode_reply(invalid).is_err());
            }
            assert_eq!(decode_refresh(Value::from(17)), Ok(17));
            assert_eq!(
                decode_refresh(Value::Bool(true)),
                Err(QueueError::InvalidReply)
            );
            assert_eq!(
                decode_refresh(Value::from(MAX_REFRESHED + 1)),
                Err(QueueError::InvalidReply)
            );
            assert_eq!(decode_finish(Value::Bool(false)), Ok(false));
            assert_eq!(decode_finish(Value::Null), Err(QueueError::InvalidReply));
            let one = serde_json::json!([{"id": ID, "lease_token": TOKEN}]);
            assert_eq!(decode_leases(one.clone(), 1).unwrap().len(), 1);
            assert!(
                decode_leases(
                    serde_json::json!([{"id": ID.to_ascii_uppercase(), "lease_token": TOKEN}]),
                    1
                )
                .is_err()
            );
            assert!(
                decode_leases(
                    serde_json::json!([
                        {"id": ID, "lease_token": TOKEN},
                        {"id": ID, "lease_token": "00000000-0000-4000-8000-000000000003"}
                    ]),
                    2
                )
                .is_err()
            );
            assert!(decode_leases(one, 0).is_err());
            assert!(
                decode_leases(
                    serde_json::json!([{"id": ID, "lease_token": TOKEN, "extra": true}]),
                    1
                )
                .is_err()
            );
        }

        #[tokio::test]
        async fn signed_duplicate_and_tampered_responses_are_rejected() {
            if current_uid() == 0 {
                return;
            }
            for (response, tamper, expected) in [
                (
                    br#"{"data":1,"data":2,"error":null}"#.as_slice(),
                    false,
                    QueueError::InvalidReply,
                ),
                (
                    br#"{"data":17,"error":null}"#.as_slice(),
                    true,
                    QueueError::InvalidReply,
                ),
                (
                    br#"{"data":null,"error":{"code":"08006","message":"hidden"}}"#.as_slice(),
                    false,
                    QueueError::ServerRejected,
                ),
            ] {
                let (_dir, listener, path) = listener();
                let key = fixture_key();
                let server = tokio::spawn(async move {
                    exchange(
                        &listener,
                        Exchange {
                            request_hex: "726566726573685f6e6f74696669636174696f6e5f72656d696e64657273007b22705f6c696d6974223a3130307d",
                            request_tag_hex: "5f2170755e26c8be9a1e5e0a6fc7e6a7e6890e60d74d6cdcb3c243780fdac60a",
                            response,
                            tamper_response_tag: tamper,
                            declared_size: None,
                        },
                    )
                    .await;
                });
                let mut q = queue(&key, &path);
                assert_eq!(
                    q.refresh_reminders(100, deadline(), Duration::from_secs(20))
                        .await,
                    Err(expected)
                );
                server.await.unwrap();
            }
        }

        #[tokio::test]
        async fn oversized_response_is_rejected_before_body_allocation() {
            if current_uid() == 0 {
                return;
            }
            let (_dir, listener, path) = listener();
            let key = fixture_key();
            let server = tokio::spawn(async move {
                exchange(
                    &listener,
                    Exchange {
                        request_hex: "726566726573685f6e6f74696669636174696f6e5f72656d696e64657273007b22705f6c696d6974223a3130307d",
                        request_tag_hex: "5f2170755e26c8be9a1e5e0a6fc7e6a7e6890e60d74d6cdcb3c243780fdac60a",
                        response: b"",
                        tamper_response_tag: false,
                        declared_size: Some((MAX_RESPONSE_BYTES + 1) as u32),
                    },
                )
                .await;
            });
            let mut q = queue(&key, &path);
            assert_eq!(
                q.refresh_reminders(100, deadline(), Duration::from_secs(20))
                    .await,
                Err(QueueError::InvalidReply)
            );
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
        }

        #[tokio::test]
        async fn handshake_timeout_is_bounded_and_does_not_retry() {
            if current_uid() == 0 {
                return;
            }
            let (_dir, listener, path) = listener();
            let key = fixture_key();
            let server = tokio::spawn(async move {
                let (_peer, _) = listener.accept().await.unwrap();
                std::future::pending::<()>().await;
            });
            let mut q = queue(&key, &path);
            let result = q
                .refresh_reminders(
                    100,
                    Instant::now() + Duration::from_secs(2),
                    Duration::from_millis(50),
                )
                .await;
            assert_eq!(result, Err(QueueError::Deadline));
            server.abort();
            assert!(server.await.unwrap_err().is_cancelled());
        }

        #[tokio::test]
        async fn wrong_uid_sends_no_client_bytes() {
            let (_dir, listener, path) = listener();
            let uid = current_uid();
            let expected = uid.wrapping_add(1).max(1);
            let server = tokio::spawn(async move {
                let (mut peer, _) = listener.accept().await.unwrap();
                let mut first = [0u8; 1];
                let count = timeout(Duration::from_secs(1), peer.read(&mut first))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(count, 0);
            });
            let key = fixture_key();
            let mut q = MailNoticeQueue::new(&key, &path, expected).unwrap();
            assert_eq!(
                q.refresh_reminders(100, deadline(), Duration::from_secs(2))
                    .await,
                Err(QueueError::PeerRejected)
            );
            server.await.unwrap();
        }

        #[tokio::test]
        async fn limits_invalid_leases_and_elapsed_deadlines_fail_closed() {
            let (_dir, listener, path) = listener();
            let key = fixture_key();
            let mut q = MailNoticeQueue::new(&key, &path, current_uid().max(1)).unwrap();
            assert_eq!(
                MailNoticeQueue::new(&key, Path::new("relative.sock"), current_uid().max(1)).err(),
                Some(QueueError::InvalidConfiguration)
            );
            assert_eq!(
                MailNoticeQueue::new(&key, &path, 0).err(),
                Some(QueueError::InvalidConfiguration)
            );
            let bad_key = Zeroizing::new("z".repeat(64));
            assert_eq!(
                MailNoticeQueue::new(&bad_key, &path, current_uid().max(1)).err(),
                Some(QueueError::InvalidConfiguration)
            );
            assert_eq!(
                q.refresh_reminders(99, deadline(), Duration::from_secs(1))
                    .await,
                Err(QueueError::InvalidArgument)
            );
            assert!(matches!(
                q.lease_emails(0, deadline(), Duration::from_secs(1)).await,
                Err(QueueError::InvalidArgument)
            ));
            assert!(matches!(
                q.lease_emails(MAX_BATCH + 1, deadline(), Duration::from_secs(1))
                    .await,
                Err(QueueError::InvalidArgument)
            ));
            let bad = Lease {
                id: ID.to_ascii_uppercase(),
                lease_token: TOKEN.to_owned(),
            };
            assert_eq!(
                q.prepare(&bad, deadline(), Duration::from_secs(1)).await,
                Err(QueueError::InvalidArgument)
            );
            assert_eq!(
                q.finish(&bad, "accepted", None, deadline(), Duration::from_secs(1))
                    .await,
                Err(QueueError::InvalidArgument)
            );
            assert_eq!(
                q.finish(
                    &Lease {
                        id: ID.to_owned(),
                        lease_token: TOKEN.to_owned()
                    },
                    "unknown",
                    None,
                    deadline(),
                    Duration::from_secs(1),
                )
                .await,
                Err(QueueError::InvalidArgument)
            );
            assert_eq!(
                q.finish(
                    &Lease {
                        id: ID.to_owned(),
                        lease_token: TOKEN.to_owned()
                    },
                    "accepted",
                    Some("untrusted response text"),
                    deadline(),
                    Duration::from_secs(1),
                )
                .await,
                Err(QueueError::InvalidArgument)
            );
            assert_eq!(
                q.refresh_reminders(100, Instant::now(), Duration::from_secs(1))
                    .await,
                Err(QueueError::Deadline)
            );
            assert!(matches!(
                encode_request("test", &"x".repeat(MAX_REQUEST_BYTES)),
                Err(QueueError::RequestTooLarge)
            ));
            assert!(
                timeout(Duration::from_millis(20), listener.accept())
                    .await
                    .is_err()
            );
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{MailNoticeQueue, QueueError};

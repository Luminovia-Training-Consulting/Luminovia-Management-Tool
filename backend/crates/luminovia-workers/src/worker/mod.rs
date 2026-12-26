mod academy_invite;
mod account_create;
mod account_invite;
mod branding_flow {
    //! The caller and expected version are checked on both sides of the upload.
    //! Only the platform worker can publish the validated raster.
    use super::{branding_http::Service, uuid};
    use axum::{
        Json,
        http::StatusCode,
        response::{IntoResponse, Response},
    };
    use hyper::body::Incoming;
    use serde_json::{Value, json};

    type Failure = (u16, &'static str);
    const UNAVAILABLE: Failure = (503, "upload_failed");
    fn failure(code: u16, logo: bool) -> Failure {
        match code {
            409 => (409, if logo { "logo_changed" } else { "icon_changed" }),
            401 => (401, "authentication_required"),
            403 => (403, "access_denied"),
            _ => UNAVAILABLE,
        }
    }
    async fn authorize(
        service: &Service,
        token: &str,
        logo: bool,
        version: i32,
    ) -> Result<String, Failure> {
        let rpc = if logo {
            "check_academy_logo_write"
        } else {
            "check_academy_pwa_icon_write"
        };
        let result = super::site::post_bounded(
            &service.client,
            &service.root,
            rpc,
            token,
            &json!({"p_expected_version":version,"p_include_actor":true}),
            128,
        )
        .await
        .map_err(|code| failure(code, logo))?;
        result
            .as_str()
            .filter(|s| uuid(s))
            .map(str::to_owned)
            .ok_or(UNAVAILABLE)
    }
    async fn publish(
        service: &Service,
        token: &str,
        logo: bool,
        version: i32,
        content_type: &str,
        body: Incoming,
    ) -> Result<Value, Failure> {
        let actor = authorize(service, token, logo, version).await?;
        let upload = super::branding_input::parse(body, content_type, logo).await?;
        if authorize(service, token, logo, version).await? != actor {
            return Err((403, "access_denied"));
        }
        service
            .worker
            .publish_brand(&actor, version, upload)
            .await
            .map_err(|code| {
                failure(
                    match code {
                        "PT409" => 409,
                        "42501" => 403,
                        _ => 503,
                    },
                    logo,
                )
            })
    }
    pub(super) async fn handle(
        service: &Service,
        token: &str,
        logo: bool,
        version: i32,
        content_type: &str,
        body: Incoming,
    ) -> Response {
        match publish(service, token, logo, version, content_type, body).await {
            Ok(data) => Json(data).into_response(),
            Err((code, message)) => luminovia_domain::problem::ApiError::from_slug(
                StatusCode::from_u16(code).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
                message,
            )
            .into_response(),
        }
    }
}
mod branding_http;
mod branding_input {
    use http_body_util::BodyExt;
    use hyper::body::Incoming;
    use luminovia_db::invoice_repository::BrandUpload;
    use std::collections::BTreeMap;

    const LOGO_LIMIT: usize = 256 * 1024;
    const ICON_LIMIT: usize = 1_000_000;

    pub(super) async fn parse(
        body: Incoming,
        content_type: &str,
        logo: bool,
    ) -> Result<BrandUpload, (u16, &'static str)> {
        if logo {
            if !content_type
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("image/png")
            {
                return Err((415, "unsupported_type"));
            }
            let bytes = http_body_util::Limited::new(body, LOGO_LIMIT)
                .collect()
                .await
                .map_err(|_| (413, "file_size"))?
                .to_bytes();
            if bytes.len() > LOGO_LIMIT {
                return Err((413, "file_size"));
            }
            return BrandUpload::logo(bytes.to_vec()).map_err(|_| (415, "invalid_logo"));
        }
        if !content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("multipart/form-data")
        {
            return Err((415, "unsupported_type"));
        }
        let boundary =
            multer::parse_boundary(content_type).map_err(|_| (400, "invalid_request"))?;
        let mut multipart = multer::Multipart::new(
            http_body_util::Limited::new(body, LOGO_LIMIT + 2 * ICON_LIMIT + 16_384)
                .into_data_stream(),
            boundary,
        );
        let caps = [
            ("icon_192", LOGO_LIMIT),
            ("icon_512", ICON_LIMIT),
            ("maskable_512", ICON_LIMIT),
        ];
        let mut results = BTreeMap::new();
        while let Some(mut field) = multipart
            .next_field()
            .await
            .map_err(|_| (400, "invalid_request"))?
        {
            let name = field.name().ok_or((400, "invalid_request"))?.to_owned();
            let (_, limit) = caps
                .iter()
                .find(|(n, _)| *n == name)
                .ok_or((400, "invalid_request"))?;
            if field.file_name().is_none() || results.contains_key(&name) {
                return Err((400, "invalid_request"));
            }
            if field.content_type().map(|v| v.to_string()).as_deref() != Some("image/png") {
                return Err((415, "unsupported_type"));
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|_| (400, "invalid_request"))? {
                if chunk.len() > limit.saturating_sub(bytes.len()) {
                    return Err((413, "file_size"));
                }
                bytes.extend_from_slice(&chunk);
            }
            results.insert(name, bytes);
        }
        let mut take = |key: &str| results.remove(key).ok_or((400, "invalid_request"));
        BrandUpload::icons(take("icon_192")?, take("icon_512")?, take("maskable_512")?)
            .map_err(|_| (415, "invalid_icon"))
    }
}
use luminovia_auth::clamd;
mod company_http;
mod company_invite {
    use super::{invite_auth::InviteAuth, invite_store::InviteStore};
    use serde_json::{Value, json};

    fn uuid(value: &Value) -> Option<&str> {
        value.as_str().filter(|v| super::uuid(v))
    }

    fn error(status: u16, code: &str) -> (u16, Value) {
        (status, json!({"error":code}))
    }

    fn requested() -> (u16, Value) {
        (202, json!({"status":"requested"}))
    }

    /// Create a company participant invitation while keeping delivery state private.
    pub(super) async fn handle(
        store: &InviteStore,
        auth: &InviteAuth,
        token: &str,
        input: &Value,
    ) -> (u16, Value) {
        let Some(normalized) = super::account_invite::normalized("participant", input) else {
            return error(400, "invalid_request");
        };
        let Some(organisation) = uuid(&normalized["organisation_id"]) else {
            return error(400, "invalid_request");
        };
        let (name, mut args) = if let Some(class_id) = uuid(&normalized["class_id"]) {
            (
                "reserve_class_participant_invitation",
                json!({"p_organisation_id":organisation,"p_class_id":class_id}),
            )
        } else {
            (
                "reserve_company_participant_invitation",
                json!({"p_organisation_id":organisation}),
            )
        };
        args["p_email"] = normalized["email"].clone();
        args["p_display_name"] = normalized["display_name"].clone();
        args["p_request_id"] = normalized["idempotency_key"].clone();
        let reservation = match store.rpc(token, name, &args).await {
            Ok(value) => value,
            Err(403) => return error(403, "permission_required"),
            Err(409) => return error(409, "invalid_request"),
            Err(400) => return error(400, "invalid_request"),
            Err(_) => return error(503, "invitation_unavailable"),
        };
        let Some(request_id) = uuid(&reservation["request_id"]) else {
            return requested();
        };

        super::account_invite::deliver_company(store, auth, request_id, &normalized, None).await;
        requested()
    }
}
mod deletion_flow;
mod deletion_http;
mod deletion_service {
    //! This gateway gets neither the database passwords nor a Storage/Auth admin key.
    //! All mutations are authorized again inside the private removal coordinator.
    use super::{
        Bound,
        deletion_http::{self, Service},
        invite_auth::private_key,
        site,
    };
    use serde_json::Value;
    use std::{env, fs, os::unix::fs::PermissionsExt, path::Path, sync::Arc, time::Duration};
    use tokio::{task::JoinSet, time::timeout};

    pub(super) async fn run() -> Result<(), &'static str> {
        const CONFIG: &str = "invalid deletion gateway";
        let dir = Path::new("/run/luminovia-deletions-http");
        if env::var_os("RUNTIME_DIRECTORY").as_deref() != Some(dir.as_os_str())
            || env::var_os("LUMINOVIA_WORKER_KEY_FILE").is_some()
        {
            return Err(CONFIG);
        }
        let meta = fs::symlink_metadata(dir).map_err(|_| CONFIG)?;
        if !meta.is_dir() || meta.permissions().mode() & 0o027 != 0 {
            return Err(CONFIG);
        }
        let root = site::origin_url(&env::var("LUMINOVIA_DELETIONS_ORIGIN").map_err(|_| CONFIG)?)?;
        let path = env::var_os("LUMINOVIA_DELETIONS_KEY_FILE").ok_or(CONFIG)?;
        let key = private_key(Path::new(&path))?;
        if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CONFIG);
        }
        let templates_only = luminovia_db::invoice_repository::removal::configured_templates_only()
            .map_err(|_| CONFIG)?;
        let accounts = luminovia_db::invoice_repository::removal::configured_accounts_enabled()
            .map_err(|_| CONFIG)?;
        if templates_only && accounts {
            return Err(CONFIG);
        }
        let service = Arc::new(Service {
            root,
            key,
            templates_only,
            accounts,
        });
        let listener = Bound::bind(dir.join("http.sock"))?;
        let mut tasks = JoinSet::new();
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .map_err(|_| CONFIG)?;
        let result = loop {
            tokio::select! {
                _=term.recv()=>break Ok(()),
                _=tokio::signal::ctrl_c()=>break Ok(()),
                Some(_)=tasks.join_next(),if !tasks.is_empty()=>{},
                connection=listener.listener.accept(),if tasks.len()<4=>{
                    let Ok((stream,_))=connection else {break Err(CONFIG)};
                    tasks.spawn(timeout(Duration::from_secs(52),deletion_http::serve(stream,service.clone())));
                }
            }
        };
        drop(listener);
        super::drain_join_set(&mut tasks, Duration::from_secs(48)).await;
        result
    }

    impl Service {
        pub(super) async fn operation(
            &self,
            token: &str,
            name: &'static str,
            args: &Value,
        ) -> Result<Value, u16> {
            #[cfg(target_os = "linux")]
            {
                luminovia_db::invoice_repository::removal::account_operation(
                    self.templates_only,
                    self.accounts,
                    &self.key,
                    token,
                    name,
                    args,
                )
                .await
            }
            #[cfg(not(target_os = "linux"))]
            Err(503)
        }
    }
}
mod dispatch;
mod document_flow;
mod document_http;
mod document_render;
mod document_session;
mod document_store;
mod upload_flow;
mod upload_form;
mod upload_format;
mod upload_lease {
    use super::uuid as valid_uuid;
    use serde_json::{Value, json};

    /// One protected-scan lifecycle step for a document version.
    pub(super) struct ScanStep<'a> {
        pub(super) action: &'a str,
        pub(super) lease_id: Option<&'a str>,
        pub(super) sha256: Option<&'a str>,
        pub(super) scanner_version: Option<&'a str>,
    }

    impl super::document_http::Service {
        pub(super) async fn deletion_upload_begin(
            &self,
            document_id: &str,
            version_id: &str,
        ) -> Result<String, (u16, &'static str)> {
            let request = json!({"p_document_id":document_id,"p_version_id":version_id});
            let value = self
                .worker
                .file_command("deletion_upload_begin", &request)
                .await
                .map_err(worker_error)?;
            value
                .as_str()
                .filter(|s| valid_uuid(s))
                .map(str::to_owned)
                .ok_or((503, "deletion_unavailable"))
        }

        pub(super) async fn deletion_upload_end(
            &self,
            lease_id: &str,
        ) -> Result<(), (u16, &'static str)> {
            let request = json!({"p_lease_id":lease_id});
            self.worker
                .file_command("deletion_upload_end", &request)
                .await
                .map(|_| ())
                .map_err(worker_error)
        }

        pub(super) async fn protected_scan(
            &self,
            operation: &str,
            document_id: &str,
            version_id: &str,
            step: ScanStep<'_>,
        ) -> Result<String, (u16, &'static str)> {
            let ScanStep {
                action,
                lease_id,
                sha256,
                scanner_version,
            } = step;
            if !matches!(
                operation,
                "learning_upload_scan" | "course_submission_scan" | "academy_course_material_scan"
            ) || !matches!(
                action,
                "begin" | "end" | "scan_error" | "rejected" | "clean"
            ) {
                return Err((400, "invalid_request"));
            }
            let request = json!({
                "p_document_id":document_id,"p_version_id":version_id,"p_action":action,
                "p_lease_id":lease_id,"p_sha256":sha256,"p_scanner_version":scanner_version
            });
            let value = self
                .worker
                .file_command(operation, &request)
                .await
                .map_err(worker_error)?;
            value
                .as_str()
                .filter(|s| valid_uuid(s) && lease_id.is_none_or(|lease| lease == *s))
                .map(str::to_owned)
                .ok_or((503, "deletion_unavailable"))
        }

        pub(super) async fn upload_scan_receipt(
            &self,
            operation: &str,
            request: &Value,
        ) -> Result<Value, (u16, &'static str)> {
            self.worker
                .file_command(operation, request)
                .await
                .map_err(worker_error)
        }
    }

    fn worker_error(error: &'static str) -> (u16, &'static str) {
        match error {
            "42501" => (403, "access_denied"),
            "PT409" | "40001" => (409, "version_superseded"),
            _ => (503, "deletion_unavailable"),
        }
    }
}
mod upload_scan {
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
        super::clamd::scan(endpoint()?, bytes).await.map_err(|_| ())
    }
}
mod upload_status;
mod upload_store;

mod file_download_access;
mod file_download_avatar;
mod file_download_flow;
mod file_download_http {
    //! Response adapter for file downloads on the shared document HTTP service.
    pub(super) use super::document_http::Service;

    use super::{
        file_download_flow::{DownloadBody, DownloadReply},
        http_common::{self, ByteRangeParse, RangeHeader},
        uuid as valid_uuid,
    };
    use axum::{
        body::Body,
        http::{HeaderMap, HeaderValue, StatusCode, header},
        response::{IntoResponse, Response},
    };
    use serde_json::Value;
    use std::{
        io,
        pin::Pin,
        task::{Context, Poll},
    };

    struct ByteRangeBody<B> {
        inner: B,
        skip: u64,
        remaining: u64,
    }

    impl<B> http_body::Body for ByteRangeBody<B>
    where
        B: http_body::Body<Data = bytes::Bytes, Error = io::Error> + Unpin,
    {
        type Data = bytes::Bytes;
        type Error = io::Error;

        fn is_end_stream(&self) -> bool {
            self.remaining == 0 || self.inner.is_end_stream()
        }

        fn size_hint(&self) -> http_body::SizeHint {
            http_body::SizeHint::with_exact(self.remaining)
        }

        fn poll_frame(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
            let this = self.get_mut();
            while this.remaining > 0 {
                match Pin::new(&mut this.inner).poll_frame(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Some(Err(err))) => return Poll::Ready(Some(Err(err))),
                    Poll::Ready(None) => {
                        return Poll::Ready(Some(Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "byte range truncated",
                        ))));
                    }
                    Poll::Ready(Some(Ok(frame))) => {
                        let Ok(mut data) = frame.into_data() else {
                            continue;
                        };
                        if this.skip > 0 {
                            let data_len = data.len() as u64;
                            if data_len <= this.skip {
                                this.skip -= data_len;
                                continue;
                            }
                            let drop_len = this.skip as usize;
                            this.skip = 0;
                            data = data.slice(drop_len..);
                        }
                        if data.is_empty() {
                            continue;
                        }
                        let take = (data.len() as u64).min(this.remaining) as usize;
                        let slice = if take == data.len() {
                            data
                        } else {
                            data.slice(..take)
                        };
                        this.remaining -= take as u64;
                        return Poll::Ready(Some(Ok(http_body::Frame::data(slice))));
                    }
                }
            }
            Poll::Ready(None)
        }
    }

    pub(super) async fn handle_with_range(
        service: &Service,
        token: &str,
        actor: &str,
        input: &Value,
        request_headers: Option<&HeaderMap>,
    ) -> Response {
        match super::file_download_flow::handle(service, token, actor, input).await {
            Ok(reply) => {
                if input["action"] == "job_source_available"
                    && matches!(reply.body, DownloadBody::Empty)
                {
                    return (StatusCode::NO_CONTENT, Body::empty()).into_response();
                }
                let avatar = input["action"] == "avatar";
                build_response(reply, avatar, request_headers)
            }
            Err((status, message)) => error(
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                message,
            ),
        }
    }

    fn build_response(
        reply: DownloadReply,
        avatar: bool,
        request_headers: Option<&HeaderMap>,
    ) -> Response {
        let disposition = if avatar {
            "inline; filename=\"avatar.png\"".to_owned()
        } else {
            reply.meta.clone()
        };
        let (Ok(mime), Ok(disposition)) = (
            HeaderValue::from_str(&reply.mime),
            HeaderValue::from_str(&disposition),
        ) else {
            return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
        };
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, mime);
        headers.insert(header::CONTENT_DISPOSITION, disposition);
        headers.insert(
            header::HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("default-src 'none'; sandbox"),
        );
        if let Some(etag) = reply.etag
            && let Ok(value) = HeaderValue::from_str(&etag)
        {
            headers.insert(header::ETAG, value);
        }
        if avatar {
            if !valid_uuid(&reply.meta) {
                return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
            }
            let Ok(version) = HeaderValue::from_str(&reply.meta) else {
                return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
            };
            headers.insert(header::HeaderName::from_static("x-avatar-version"), version);
        }
        if !http_common::is_streamable_media_mime(&reply.mime) {
            if let Some(len) = reply.content_length
                && let Ok(value) = HeaderValue::from_str(&len.to_string())
            {
                headers.insert(header::CONTENT_LENGTH, value);
            }
            let body = match reply.body {
                DownloadBody::Empty => Body::empty(),
                DownloadBody::Bytes(bytes) => Body::from(bytes),
                DownloadBody::Stream(stream) => Body::new(*stream),
            };
            return http_common::body_response(StatusCode::OK, body, headers);
        }

        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static(http_common::MEDIA_EXPOSE_HEADERS),
        );
        http_common::secure_headers(&mut headers, None);

        let total = match &reply.body {
            DownloadBody::Empty => Some(0),
            DownloadBody::Bytes(bytes) => Some(bytes.len() as u64),
            DownloadBody::Stream(stream) => {
                reply.content_length.or_else(|| stream.content_length())
            }
        };

        let range_header = request_headers
            .map(http_common::extract_range_header)
            .unwrap_or(RangeHeader::Missing);

        match range_header {
            RangeHeader::Duplicate => return error(StatusCode::BAD_REQUEST, "invalid_request"),
            RangeHeader::Missing | RangeHeader::InvalidEncoding => {}
            RangeHeader::Single(raw) => {
                if let Some(total) = total {
                    match http_common::parse_single_byte_range(raw, total) {
                        ByteRangeParse::Invalid => {}
                        ByteRangeParse::Unsatisfiable => {
                            return unsatisfiable_response(headers, total);
                        }
                        ByteRangeParse::Range { start, end } => {
                            let content_len = (end - start).saturating_add(1);
                            let Ok(content_range) =
                                HeaderValue::from_str(&format!("bytes {start}-{end}/{total}"))
                            else {
                                return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error");
                            };
                            let body = match reply.body {
                                DownloadBody::Empty => {
                                    return unsatisfiable_response(headers, total);
                                }
                                DownloadBody::Bytes(bytes) => {
                                    let (Ok(start_idx), Ok(end_idx)) =
                                        (usize::try_from(start), usize::try_from(end))
                                    else {
                                        return unsatisfiable_response(headers, total);
                                    };
                                    let Some(slice) = bytes.get(start_idx..=end_idx) else {
                                        return unsatisfiable_response(headers, total);
                                    };
                                    Body::from(slice.to_vec())
                                }
                                DownloadBody::Stream(stream) => Body::new(ByteRangeBody {
                                    inner: *stream,
                                    skip: start,
                                    remaining: content_len,
                                }),
                            };
                            headers.insert(header::CONTENT_RANGE, content_range);
                            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(content_len));
                            return http_common::body_response(
                                StatusCode::PARTIAL_CONTENT,
                                body,
                                headers,
                            );
                        }
                    }
                }
            }
        }

        if let Some(len) = total {
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
        }
        let body = match reply.body {
            DownloadBody::Empty => Body::empty(),
            DownloadBody::Bytes(bytes) => Body::from(bytes),
            DownloadBody::Stream(stream) => Body::new(*stream),
        };
        http_common::body_response(StatusCode::OK, body, headers)
    }

    fn unsatisfiable_response(mut headers: HeaderMap, total: u64) -> Response {
        headers.remove(header::CONTENT_TYPE);
        headers.remove(header::CONTENT_DISPOSITION);
        let Ok(content_range) = HeaderValue::from_str(&format!("bytes */{total}")) else {
            return error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error");
        };
        headers.insert(header::CONTENT_RANGE, content_range);
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from_static("0"));
        http_common::body_response(StatusCode::RANGE_NOT_SATISFIABLE, Body::empty(), headers)
    }

    fn error(status: StatusCode, message: &str) -> Response {
        luminovia_domain::problem::ApiError::from_slug(status, message).into_response()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use http_body_util::BodyExt;
        use std::collections::VecDeque;

        struct ChunkedBody {
            chunks: VecDeque<bytes::Bytes>,
        }

        impl http_body::Body for ChunkedBody {
            type Data = bytes::Bytes;
            type Error = io::Error;

            fn is_end_stream(&self) -> bool {
                self.chunks.is_empty()
            }

            fn poll_frame(
                self: Pin<&mut Self>,
                _cx: &mut Context<'_>,
            ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
                Poll::Ready(
                    self.get_mut()
                        .chunks
                        .pop_front()
                        .map(|chunk| Ok(http_body::Frame::data(chunk))),
                )
            }
        }

        fn media_reply(mime: &str, body: Vec<u8>) -> DownloadReply {
            let len = body.len() as u64;
            DownloadReply {
                body: DownloadBody::Bytes(body),
                mime: mime.to_owned(),
                meta: "inline; filename=\"clip.mp4\"".to_owned(),
                content_length: Some(len),
                etag: Some("\"abc123\"".to_owned()),
            }
        }

        #[tokio::test]
        async fn streamable_media_supports_full_partial_unsatisfiable_invalid_and_duplicate_ranges()
        {
            let payload = b"0123456789".to_vec();

            // 200 OK without Range advertises Accept-Ranges and CORS exposure.
            let full = build_response(media_reply("video/mp4", payload.clone()), false, None);
            assert_eq!(full.status(), StatusCode::OK);
            assert_eq!(full.headers()[header::ACCEPT_RANGES], "bytes");
            assert_eq!(full.headers()[header::CONTENT_LENGTH], "10");
            assert_eq!(full.headers()[header::CONTENT_TYPE], "video/mp4");
            assert_eq!(
                full.headers()[header::CONTENT_DISPOSITION],
                "inline; filename=\"clip.mp4\""
            );
            assert_eq!(full.headers()[header::CACHE_CONTROL], "no-store, private");
            assert_eq!(full.headers()[header::ETAG], "\"abc123\"");
            let exposed = full.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS]
                .to_str()
                .unwrap();
            assert!(exposed.contains("Accept-Ranges"));
            assert!(exposed.contains("Content-Range"));
            assert_eq!(
                full.into_body()
                    .collect()
                    .await
                    .unwrap()
                    .to_bytes()
                    .as_ref(),
                payload.as_slice()
            );

            // 206 Partial Content for bounded, clamped, open-ended, and suffix ranges.
            for (range, expected_range, expected_body) in [
                ("bytes=2-5", "bytes 2-5/10", b"2345".as_slice()),
                ("bytes=7-99", "bytes 7-9/10", b"789".as_slice()),
                ("bytes=6-", "bytes 6-9/10", b"6789".as_slice()),
                ("bytes=-3", "bytes 7-9/10", b"789".as_slice()),
                ("bytes=-50", "bytes 0-9/10", b"0123456789".as_slice()),
            ] {
                let mut req_headers = HeaderMap::new();
                req_headers.insert(header::RANGE, HeaderValue::from_str(range).unwrap());
                let resp = build_response(
                    media_reply("video/webm; codecs=vp9", payload.clone()),
                    false,
                    Some(&req_headers),
                );
                assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT, "{range}");
                assert_eq!(resp.headers()[header::ACCEPT_RANGES], "bytes");
                assert_eq!(resp.headers()[header::CONTENT_RANGE], expected_range);
                assert_eq!(
                    resp.headers()[header::CONTENT_LENGTH],
                    expected_body.len().to_string().as_str()
                );
                assert_eq!(
                    resp.headers()[header::CONTENT_TYPE],
                    "video/webm; codecs=vp9"
                );
                assert_eq!(
                    resp.headers()[header::CONTENT_DISPOSITION],
                    "inline; filename=\"clip.mp4\""
                );
                assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store, private");
                assert_eq!(resp.headers()[header::ETAG], "\"abc123\"");
                assert_eq!(
                    resp.headers()[header::ACCESS_CONTROL_EXPOSE_HEADERS],
                    http_common::MEDIA_EXPOSE_HEADERS
                );
                assert_eq!(
                    resp.into_body()
                        .collect()
                        .await
                        .unwrap()
                        .to_bytes()
                        .as_ref(),
                    expected_body
                );
            }

            // 416 Range Not Satisfiable returns Content-Range: bytes */total and empty body.
            for (body, range, expected_cr) in [
                (payload.clone(), "bytes=10-12", "bytes */10"),
                (payload.clone(), "bytes=-0", "bytes */10"),
                (Vec::new(), "bytes=0-0", "bytes */0"),
            ] {
                let mut req_headers = HeaderMap::new();
                req_headers.insert(header::RANGE, HeaderValue::from_str(range).unwrap());
                let resp =
                    build_response(media_reply("audio/mpeg", body), false, Some(&req_headers));
                assert_eq!(resp.status(), StatusCode::RANGE_NOT_SATISFIABLE, "{range}");
                assert_eq!(resp.headers()[header::CONTENT_RANGE], expected_cr);
                assert_eq!(resp.headers()[header::ACCEPT_RANGES], "bytes");
                assert_eq!(resp.headers()[header::CONTENT_LENGTH], "0");
                assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store, private");
                assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
                assert!(resp.headers().get(header::CONTENT_TYPE).is_none());
                assert!(resp.headers().get(header::CONTENT_DISPOSITION).is_none());
                assert!(
                    resp.into_body()
                        .collect()
                        .await
                        .unwrap()
                        .to_bytes()
                        .is_empty()
                );
            }

            // Invalid Range syntax is ignored and falls back to 200 OK full body (RFC 9110 §14.2).
            for invalid in ["bytes=0-1, 3-4", "bytes=5-2", "bytes=-", "items=0-2"] {
                let mut req_headers = HeaderMap::new();
                req_headers.insert(header::RANGE, HeaderValue::from_str(invalid).unwrap());
                let resp = build_response(
                    media_reply("video/ogg", payload.clone()),
                    false,
                    Some(&req_headers),
                );
                assert_eq!(resp.status(), StatusCode::OK, "{invalid}");
                assert_eq!(resp.headers()[header::ACCEPT_RANGES], "bytes");
                assert_eq!(resp.headers()[header::CONTENT_LENGTH], "10");
                assert_eq!(
                    resp.into_body()
                        .collect()
                        .await
                        .unwrap()
                        .to_bytes()
                        .as_ref(),
                    payload.as_slice()
                );
            }

            // Duplicate Range headers are rejected cleanly with 400 Bad Request.
            let mut dup_headers = HeaderMap::new();
            dup_headers.append(header::RANGE, HeaderValue::from_static("bytes=0-1"));
            dup_headers.append(header::RANGE, HeaderValue::from_static("bytes=2-3"));
            let dup = build_response(media_reply("video/mp4", payload), false, Some(&dup_headers));
            assert_eq!(dup.status(), StatusCode::BAD_REQUEST);
        }

        #[tokio::test]
        async fn non_media_downloads_keep_existing_behavior_without_range_headers() {
            let mut req_headers = HeaderMap::new();
            req_headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-3"));
            let resp = build_response(
                DownloadReply {
                    body: DownloadBody::Bytes(b"%PDF-1.7".to_vec()),
                    mime: "application/pdf".to_owned(),
                    meta: "attachment; filename=\"doc.pdf\"".to_owned(),
                    content_length: Some(8),
                    etag: None,
                },
                false,
                Some(&req_headers),
            );
            assert_eq!(resp.status(), StatusCode::OK);
            assert!(resp.headers().get(header::ACCEPT_RANGES).is_none());
            assert!(resp.headers().get(header::CONTENT_RANGE).is_none());
            assert!(
                resp.headers()
                    .get(header::ACCESS_CONTROL_EXPOSE_HEADERS)
                    .is_none()
            );
            assert_eq!(resp.headers()[header::CONTENT_LENGTH], "8");
            assert_eq!(
                resp.into_body()
                    .collect()
                    .await
                    .unwrap()
                    .to_bytes()
                    .as_ref(),
                b"%PDF-1.7"
            );
        }

        #[tokio::test]
        async fn byte_range_body_slices_across_multiple_chunks_and_detects_truncation() {
            let stream = ByteRangeBody {
                inner: ChunkedBody {
                    chunks: VecDeque::from([
                        bytes::Bytes::from_static(b"012"),
                        bytes::Bytes::from_static(b""),
                        bytes::Bytes::from_static(b"3456"),
                        bytes::Bytes::from_static(b"789"),
                    ]),
                },
                skip: 2,
                remaining: 6,
            };
            assert_eq!(http_body::Body::size_hint(&stream).exact(), Some(6));
            let bytes = Body::new(stream).collect().await.unwrap().to_bytes();
            assert_eq!(bytes.as_ref(), b"234567");

            let truncated = ByteRangeBody {
                inner: ChunkedBody {
                    chunks: VecDeque::from([bytes::Bytes::from_static(b"0123")]),
                },
                skip: 2,
                remaining: 5,
            };
            let err = Body::new(truncated).collect().await.unwrap_err();
            assert!(err.to_string().contains("byte range truncated"));
        }
    }
}
mod file_download_job;
mod file_download_standard;
mod http_common;
mod invite_auth;
mod invite_http;
mod invite_store;
mod login_auth;
mod login_http;
mod lti_ags;
mod lti_browser;
mod lti_claims;
mod lti_deep;
mod lti_http;
mod lti_memberships;
mod lti_registration;
mod lti_sign;
mod lti_token;
mod removal;
mod response {
    //! Single-pass response limits for Supabase Auth, private objects and API calls.
    //! The caller decides whether an oversized reply is a conflict or an outage.
    use zeroize::Zeroizing;

    #[derive(Debug, PartialEq, Eq)]
    pub(super) enum Error {
        TooLarge,
        Transport,
    }

    impl Error {
        pub(super) fn status(self, oversized: u16) -> u16 {
            match self {
                Self::TooLarge => oversized,
                Self::Transport => 503,
            }
        }
    }

    pub(super) async fn consume(
        mut response: reqwest::Response,
        limit: usize,
        mut receive: impl FnMut(&[u8]),
    ) -> Result<usize, Error> {
        if response
            .content_length()
            .is_some_and(|len| len > limit as u64)
        {
            return Err(Error::TooLarge);
        }
        let mut size = 0;
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Transport)? {
            if chunk.len() > limit - size {
                return Err(Error::TooLarge);
            }
            size += chunk.len();
            receive(&chunk);
        }
        Ok(size)
    }

    pub(super) async fn private_bytes(
        response: reqwest::Response,
        limit: usize,
    ) -> Result<Zeroizing<Vec<u8>>, Error> {
        // Don't reserve an untrusted, file-sized Content-Length. Wipe partial
        // authentication responses on errors as well as after decoding.
        let capacity = response
            .content_length()
            .unwrap_or(0)
            .min(limit.min(65536) as u64);
        let mut bytes = Zeroizing::new(Vec::with_capacity(capacity as usize));
        consume(response, limit, |chunk| bytes.extend_from_slice(chunk)).await?;
        Ok(bytes)
    }
}
mod site;
mod transport {
    //! Exactly one request per Unix stream. Server-generated challenges bind the
    //! payload to this connection. The response is authenticated independently.
    use super::{
        QueueWakeups, WAIT_QUEUE_MAX_MS, WAIT_QUEUE_MIN_MS, WAIT_QUEUE_OP, WAIT_QUEUE_TIMEOUT,
        dispatch::{self, Reply, Worker},
        wait_shutdown,
    };
    use hmac::{Hmac, KeyInit, Mac};
    use serde::Deserialize;
    use sha2::Sha256;
    use std::{
        fs,
        io::{self, Error, ErrorKind},
        path::Path,
        sync::Arc,
        time::Duration,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
        sync::{Semaphore, watch},
        time::timeout,
    };
    use zeroize::Zeroizing;

    const MAX_REQUEST: usize = 4 * 1024 * 1024;
    const MAX_RESPONSE: usize = 8 * 1024 * 1024;
    const AUTH: usize = 32;
    const IPC_TIMEOUT: Duration = Duration::from_secs(12);

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    pub(super) struct WaitQueueRequest {
        pub(super) channel: String,
        pub(super) since: u64,
        pub(super) timeout_ms: u64,
    }

    pub(super) fn parse_wait_request(body: &[u8]) -> Result<WaitQueueRequest, &'static str> {
        let req: WaitQueueRequest = serde_json::from_slice(body).map_err(|_| "22023")?;
        if !(WAIT_QUEUE_MIN_MS..=WAIT_QUEUE_MAX_MS).contains(&req.timeout_ms) {
            return Err("22023");
        }
        Ok(req)
    }

    pub struct Peer {
        key: Zeroizing<Vec<u8>>,
        worker: Arc<Worker>,
        wakeups: QueueWakeups,
        db_limit: Arc<Semaphore>,
        wait_limit: Arc<Semaphore>,
        shutdown: watch::Receiver<bool>,
    }
    impl Peer {
        pub(super) fn new(
            worker: Arc<Worker>,
            secret: &Path,
            wakeups: QueueWakeups,
            db_limit: Arc<Semaphore>,
            wait_limit: Arc<Semaphore>,
            shutdown: watch::Receiver<bool>,
        ) -> io::Result<Self> {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::symlink_metadata(secret)?;
            if !secret.is_absolute()
                || !meta.is_file()
                || meta.permissions().mode() & 0o077 != 0
                || !(64..=65).contains(&meta.len())
            {
                return Err(ErrorKind::InvalidInput.into());
            }
            let mut key = Zeroizing::new(fs::read(secret)?);
            if key.last() == Some(&b'\n') {
                key.pop();
            }
            if key.len() != 64 || !key.iter().all(u8::is_ascii_hexdigit) {
                return Err(ErrorKind::InvalidInput.into());
            }
            Ok(Self {
                worker,
                key,
                wakeups,
                db_limit,
                wait_limit,
                shutdown,
            })
        }
        fn mac(&self, domain: u8, challenge: &[u8; 32], data: &[u8]) -> Hmac<Sha256> {
            let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(&self.key) else {
                panic!("HMAC-SHA256 accepts any key length");
            };
            mac.update(&[domain]);
            mac.update(self.worker.family().as_bytes());
            mac.update(challenge);
            mac.update(data);
            mac
        }
        async fn write_reply(
            &self,
            io: &mut UnixStream,
            challenge: &[u8; 32],
            result: Reply,
        ) -> io::Result<()> {
            let reply = match result {
                Ok(data) => serde_json::json!({"data":data,"error":null}),
                Err(code) => {
                    serde_json::json!({"data":null,"error":{"code":code,"message":"Request declined"}})
                }
            };
            let payload =
                Zeroizing::new(serde_json::to_vec(&reply).map_err(|_| ErrorKind::InvalidData)?);
            if payload.len() > MAX_RESPONSE {
                return Err(ErrorKind::InvalidData.into());
            }
            io.write_u32(payload.len() as u32).await?;
            io.write_all(&self.mac(2, challenge, &payload).finalize().into_bytes())
                .await?;
            io.write_all(&payload).await?;
            io.shutdown().await
        }
        async fn serve_wait(
            &self,
            io: &mut UnixStream,
            challenge: &[u8; 32],
            body: &[u8],
        ) -> io::Result<()> {
            let result = match parse_wait_request(body) {
                Err(code) => Err(code),
                Ok(req) => {
                    let mut shutdown = self.shutdown.clone();
                    let mut eof_buf = [0u8; 1];
                    tokio::select! {
                        biased;
                        _ = wait_shutdown(&mut shutdown) => Err(dispatch::STORAGE),
                        read = io.read(&mut eof_buf) => {
                            return match read {
                                Ok(0) => Ok(()),
                                Ok(_) => Err(ErrorKind::InvalidData.into()),
                                Err(err) => Err(err),
                            };
                        }
                        res = self.wakeups.wait(
                            self.worker.family(),
                            &req.channel,
                            req.since,
                            Duration::from_millis(req.timeout_ms),
                        ) => res.map(|(seq, notified)| serde_json::json!({"seq": seq, "notified": notified})),
                    }
                }
            };
            self.write_reply(io, challenge, result).await
        }
        pub async fn serve(self: Arc<Self>, mut io: UnixStream) -> io::Result<()> {
            let (challenge, bytes, split) = timeout(IPC_TIMEOUT, async {
                let mut challenge = [0u8; 32];
                getrandom::fill(&mut challenge)
                    .map_err(|_| Error::other("challenge unavailable"))?;
                io.write_all(&challenge).await?;
                let size = io.read_u32().await? as usize;
                if !(4..=MAX_REQUEST).contains(&size) {
                    return Err(ErrorKind::InvalidData.into());
                }
                let mut supplied = [0; AUTH];
                io.read_exact(&mut supplied).await?;
                let mut bytes = Zeroizing::new(vec![0; size]);
                io.read_exact(&mut bytes).await?;
                self.mac(1, &challenge, &bytes)
                    .verify_slice(&supplied)
                    .map_err(|_| Error::from(ErrorKind::PermissionDenied))?;
                let split = bytes
                    .iter()
                    .position(|v| *v == 0)
                    .ok_or(ErrorKind::InvalidInput)?;
                Ok::<_, io::Error>((challenge, bytes, split))
            })
            .await
            .map_err(|_| Error::from(ErrorKind::TimedOut))??;
            let (name, body) = bytes.split_at(split);
            if !(1..=80).contains(&name.len())
                || !name
                    .iter()
                    .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || *v == b'_')
                || body.get(1) != Some(&b'{')
            {
                return Err(ErrorKind::InvalidInput.into());
            }
            let name = std::str::from_utf8(name).map_err(|_| ErrorKind::InvalidInput)?;
            if name == WAIT_QUEUE_OP {
                let Ok(_wait_permit) = self.wait_limit.clone().try_acquire_owned() else {
                    return Err(ErrorKind::WouldBlock.into());
                };
                return timeout(
                    WAIT_QUEUE_TIMEOUT,
                    self.serve_wait(&mut io, &challenge, &body[1..]),
                )
                .await
                .map_err(|_| Error::from(ErrorKind::TimedOut))?;
            }
            let db_permit = self
                .db_limit
                .clone()
                .try_acquire_owned()
                .map_err(|_| Error::from(ErrorKind::WouldBlock))?;
            timeout(IPC_TIMEOUT, async {
                let result = self.worker.call(name, &body[1..]).await;
                drop(db_permit);
                self.write_reply(&mut io, &challenge, result).await
            })
            .await
            .map_err(|_| Error::from(ErrorKind::TimedOut))?
        }
    }
}
use std::{
    env, fs,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::UnixListener,
    sync::{Semaphore, watch},
    task::JoinSet,
    time::timeout,
};

const MAIL_QUEUE_CHANNEL: &str = "luminovia_mail_queue";
const PUSH_QUEUE_CHANNEL: &str = "luminovia_push_queue";
const WEBHOOK_QUEUE_CHANNEL: &str = "luminovia_webhook_queue";
const WAIT_QUEUE_OP: &str = "wait_queue";
const WAIT_QUEUE_MIN_MS: u64 = 100;
const WAIT_QUEUE_MAX_MS: u64 = 45_000;
const WAIT_QUEUE_SLOTS: usize = 4;
const WAIT_QUEUE_TIMEOUT: Duration = Duration::from_secs(50);

#[derive(Clone)]
pub(super) struct QueueWakeups {
    mail: watch::Sender<u64>,
    push: watch::Sender<u64>,
    webhook: watch::Sender<u64>,
}

impl QueueWakeups {
    fn new() -> Self {
        Self {
            mail: watch::channel(0u64).0,
            push: watch::channel(0u64).0,
            webhook: watch::channel(0u64).0,
        }
    }

    fn channel(&self, name: &str) -> Option<&watch::Sender<u64>> {
        match name {
            "mail" => Some(&self.mail),
            "push" => Some(&self.push),
            "webhook" => Some(&self.webhook),
            _ => None,
        }
    }

    fn notify(&self, channel: &str) {
        if let Some(tx) = self.channel(channel) {
            tx.send_modify(|value| *value = value.wrapping_add(1));
        }
    }

    fn allow_channel(family: &str, channel: &str) -> bool {
        matches!(
            (family, channel),
            ("mail", "mail" | "push") | ("webhook", "webhook")
        )
    }

    async fn wait(
        &self,
        family: &str,
        channel: &str,
        since: u64,
        wait: Duration,
    ) -> Result<(u64, bool), &'static str> {
        if !Self::allow_channel(family, channel) {
            return Err(dispatch::ACCESS);
        }
        let tx = self.channel(channel).ok_or(dispatch::ACCESS)?;
        let mut rx = tx.subscribe();
        let current = *rx.borrow_and_update();
        if current != since {
            return Ok((current, true));
        }
        let bounded = wait.clamp(
            Duration::from_millis(WAIT_QUEUE_MIN_MS),
            Duration::from_millis(WAIT_QUEUE_MAX_MS),
        );
        match timeout(bounded, rx.changed()).await {
            Ok(Ok(())) => Ok((*rx.borrow_and_update(), true)),
            Ok(Err(_)) | Err(_) => Ok((*rx.borrow(), false)),
        }
    }
}

fn listened_channels(family: &str) -> &'static [(&'static str, &'static str)] {
    match family {
        "mail" => &[(MAIL_QUEUE_CHANNEL, "mail"), (PUSH_QUEUE_CHANNEL, "push")],
        "webhook" => &[(WEBHOOK_QUEUE_CHANNEL, "webhook")],
        _ => &[],
    }
}

async fn wait_shutdown(shutdown: &mut watch::Receiver<bool>) {
    while !*shutdown.borrow_and_update() {
        if shutdown.changed().await.is_err() {
            return;
        }
    }
}

async fn wait_backoff(shutdown: &mut watch::Receiver<bool>, delay: Duration) -> bool {
    tokio::select! {
        biased;
        _ = wait_shutdown(shutdown) => true,
        _ = tokio::time::sleep(delay) => false,
    }
}

async fn run_queue_listener(
    options: sqlx::postgres::PgConnectOptions,
    channels: &'static [(&'static str, &'static str)],
    wakeups: QueueWakeups,
    mut shutdown: watch::Receiver<bool>,
) {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_lazy_with(options);
    let mut backoff = Duration::from_secs(1);
    const MAX_BACKOFF: Duration = Duration::from_secs(5);
    loop {
        if *shutdown.borrow() {
            return;
        }
        let listener = tokio::select! {
            biased;
            _ = wait_shutdown(&mut shutdown) => return,
            result = sqlx::postgres::PgListener::connect_with(&pool) => result,
        };
        let mut listener = match listener {
            Ok(listener) => listener,
            Err(_) => {
                if wait_backoff(&mut shutdown, backoff).await {
                    return;
                }
                backoff = (backoff.saturating_mul(2)).min(MAX_BACKOFF);
                continue;
            }
        };
        let mut subscribed = true;
        for (pg_channel, _) in channels {
            let listen_result = tokio::select! {
                biased;
                _ = wait_shutdown(&mut shutdown) => return,
                result = listener.listen(pg_channel) => result,
            };
            if listen_result.is_err() {
                subscribed = false;
                break;
            }
        }
        if !subscribed {
            if wait_backoff(&mut shutdown, backoff).await {
                return;
            }
            backoff = (backoff.saturating_mul(2)).min(MAX_BACKOFF);
            continue;
        }
        backoff = Duration::from_secs(1);
        // Wake waiters on every connect/reconnect so notifications missed during
        // startup or disconnect trigger an immediate sweep.
        for (_, local_channel) in channels {
            wakeups.notify(local_channel);
        }
        loop {
            let message = tokio::select! {
                biased;
                _ = wait_shutdown(&mut shutdown) => return,
                result = listener.recv() => result,
            };
            match message {
                Ok(notification) => {
                    for (pg_channel, local_channel) in channels {
                        if notification.channel() == *pg_channel {
                            wakeups.notify(local_channel);
                        }
                    }
                }
                Err(_) => break,
            }
        }
        if wait_backoff(&mut shutdown, backoff).await {
            return;
        }
        backoff = (backoff.saturating_mul(2)).min(MAX_BACKOFF);
    }
}

fn drain_budget(family: &str) -> Duration {
    match family {
        // Stay below TimeoutStopSec=75 on files/platform, 30 on launch, 55 on deletions-http,
        // 78 on invite-http, and 18 on the default luminovia-worker@.service template.
        "files" | "platform" => Duration::from_secs(65),
        "launch" => Duration::from_secs(24),
        "deletions-http" => Duration::from_secs(48),
        "invite-http" => Duration::from_secs(68),
        _ => Duration::from_secs(14),
    }
}

async fn drain_join_set<T: 'static>(tasks: &mut JoinSet<T>, budget: Duration) {
    if timeout(budget, async { while tasks.join_next().await.is_some() {} })
        .await
        .is_err()
    {
        tasks.abort_all();
        let _ = timeout(Duration::from_secs(2), async {
            while tasks.join_next().await.is_some() {}
        })
        .await;
    }
}

// Restrict the socket directory to the operator-created worker directory.
// systemd removes the instance directory on stop. Never unlink a path on startup.
pub async fn run() -> Result<(), &'static str> {
    const SOCKET: &str = "invalid private socket";
    let family = env::var("LUMINOVIA_WORKER").map_err(|_| "missing worker family")?;
    if family == "deletions-http" {
        return deletion_service::run().await;
    }
    if family == "invite-http" {
        return run_invitations().await;
    }
    let secret = env::var_os("LUMINOVIA_WORKER_KEY_FILE").ok_or("missing worker key")?;
    let worker = dispatch::Worker::load(family).await?;
    let branding = switch(worker.family(), "platform", "LUMINOVIA_BRANDING_HTTP")?;
    let documents = switch(worker.family(), "files", "LUMINOVIA_DOCUMENTS_HTTP")?;
    let integration = switch(worker.family(), "integration", "LUMINOVIA_INTEGRATION_HTTP")?;
    let login = switch(worker.family(), "entry", "LUMINOVIA_LOGIN_HTTP")?;
    let lti = switch(worker.family(), "launch", "LUMINOVIA_LTI_HTTP")?;
    let full = switch(worker.family(), "launch", "LUMINOVIA_LTI_FULL_HTTP")?;
    if full && !lti {
        return Err("missing LTI service listener");
    }
    let lti_base = lti
        .then(|| lti_http::Service::load(full))
        .transpose()?
        .map(Arc::new);
    let runtime = env::var_os("RUNTIME_DIRECTORY");
    let dir = runtime
        .as_deref()
        .map_or_else(|| Path::new("/run/luminovia"), Path::new);
    let removal = Path::new("/run/luminovia-edge/removal");
    if (worker.family() == "removal" && dir != removal)
        || (worker.family() != "removal" && dir.starts_with(removal))
        || (matches!(worker.family(), "mail" | "webhook") && dir.starts_with("/run/luminovia-edge"))
        || worker.family() != "mail" && dir.starts_with("/run/luminovia-mail")
        || worker.family() != "webhook" && dir.starts_with("/run/luminovia-webhook")
    {
        return Err(SOCKET);
    }
    if (login || integration || lti || documents || branding)
        && dir != Path::new("/run/luminovia-edge").join(worker.family())
    {
        return Err(SOCKET);
    }
    if !dir.is_absolute() {
        return Err(SOCKET);
    }
    let meta = fs::symlink_metadata(dir).map_err(|_| SOCKET)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o027 != 0 {
        return Err(SOCKET);
    }
    let socket = dir.join(format!("{}.sock", worker.family()));
    let worker = Arc::new(worker);
    let (listener_stop_tx, listener_stop_rx) = watch::channel(false);
    let wakeups = QueueWakeups::new();
    let listener_task = {
        let channels = listened_channels(worker.family());
        if channels.is_empty() {
            None
        } else {
            let options = dispatch::db("WORKER")?;
            let wakeups = wakeups.clone();
            let stop_rx = listener_stop_rx.clone();
            Some(tokio::spawn(run_queue_listener(
                options, channels, wakeups, stop_rx,
            )))
        }
    };
    // Keep room for private IPC even if password exchanges are waiting on Auth.
    let public_capacity = Arc::new(Semaphore::new(if documents || branding {
        8
    } else if login || lti {
        4
    } else {
        6
    }));
    let db_slots = if documents || branding { 12 } else { 6 };
    let limit = Arc::new(Semaphore::new(db_slots));
    let wait_limit = Arc::new(Semaphore::new(WAIT_QUEUE_SLOTS));
    let ipc_limit = Arc::new(Semaphore::new(db_slots + WAIT_QUEUE_SLOTS));
    let peer = Arc::new(
        transport::Peer::new(
            worker.clone(),
            Path::new(&secret),
            wakeups,
            limit.clone(),
            wait_limit,
            listener_stop_rx,
        )
        .map_err(|_| "invalid worker key")?,
    );
    let auth = login
        .then(login_auth::Auth::load)
        .transpose()?
        .map(Arc::new);
    let login_limiter = login.then(|| Arc::new(login_http::LoginRateLimiter::from_env()));
    let branding_service = branding
        .then(|| branding_http::Service::load(worker.clone()))
        .transpose()?
        .map(Arc::new);
    let documents_service = documents
        .then(|| document_http::Service::load(worker.clone()))
        .transpose()?
        .map(Arc::new);
    let listener = Bound::bind(socket)?;
    let http = (login || integration || lti || documents || branding)
        .then(|| Bound::bind(dir.join("http.sock")))
        .transpose()?;
    let mut tasks = JoinSet::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|_| "signal unavailable")?;
    loop {
        tokio::select! {
            _=terminate.recv()=>break,
            _=tokio::signal::ctrl_c()=>break,
            Some(_)=tasks.join_next(),if !tasks.is_empty()=>{},
            connection=listener.listener.accept()=>{
                let (stream,_)=connection.map_err(|_|SOCKET)?;
                let Ok(permit)=ipc_limit.clone().try_acquire_owned() else {continue};
                let auth=peer.clone();
                tasks.spawn(async move{
                    let _permit=permit;
                    let _=auth.serve(stream).await;
                });
            }
            connection=async { match &http { Some(socket) => socket.listener.accept().await, None => std::future::pending().await } }, if public_capacity.available_permits()>0 =>{
                let (stream,_) = connection.map_err(|_| SOCKET)?;
                let Ok(slot)=public_capacity.clone().try_acquire_owned() else {continue};
                let shared = worker.clone();
                let auth = auth.clone();
                let login_limiter = login_limiter.clone();
                let base=lti_base.clone();
                let documents=documents_service.clone();
                let branding=branding_service.clone();
                tasks.spawn(async move {
                    let _slot=slot;
                    if let Some(service)=branding {
                        let _=timeout(Duration::from_secs(45), branding_http::serve(stream,service)).await;
                        return;
                    }
                    if let Some(service)=documents {
                        let _=timeout(Duration::from_secs(210), document_http::serve(stream,service)).await;
                        return;
                    }
                    let budget_secs = if auth.is_some() {
                        25
                    } else if base.is_some() {
                        22
                    } else {
                        12
                    };
                    let _=timeout(Duration::from_secs(budget_secs), async move {
                        match (auth, login_limiter, base) {
                            (Some(auth), Some(limiter), _) => {
                                login_http::serve(stream, shared, auth, limiter).await
                            }
                            (None, _, Some(base)) => lti_http::serve(stream, shared, base).await,
                            _ => company_http::serve(stream, shared).await,
                        }
                    }).await;
                });
            }
        }
    }
    let _ = listener_stop_tx.send(true);
    drop(http);
    drop(listener);
    drain_join_set(&mut tasks, drain_budget(worker.family())).await;
    if let Some(task) = listener_task {
        let _ = timeout(Duration::from_secs(2), task).await;
    }
    Ok(())
}

fn switch(family: &str, expected: &str, setting: &str) -> Result<bool, &'static str> {
    match env::var(setting).as_deref() {
        Err(env::VarError::NotPresent) => Ok(false),
        Ok("0") if family == expected => Ok(false),
        Ok("1") if family == expected => Ok(true),
        _ => Err("invalid worker HTTP setting"),
    }
}

// Remove only the inode we bound, including on partial startup failures.
struct Bound {
    listener: UnixListener,
    path: std::path::PathBuf,
    own: fs::Metadata,
}
impl Bound {
    fn remove_stale_socket(path: &Path) -> bool {
        if path.extension() != Some(std::ffi::OsStr::new("sock")) {
            return false;
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if !meta.file_type().is_socket() || meta.nlink() != 1 {
            return false;
        }
        match std::os::unix::net::UnixStream::connect(path) {
            Err(err) if err.kind() == std::io::ErrorKind::ConnectionRefused => {}
            _ => return false,
        }
        let Ok(current) = fs::symlink_metadata(path) else {
            return false;
        };
        if !current.file_type().is_socket()
            || current.nlink() != 1
            || current.dev() != meta.dev()
            || current.ino() != meta.ino()
        {
            return false;
        }
        fs::remove_file(path).is_ok()
    }

    fn bind(path: std::path::PathBuf) -> Result<Self, &'static str> {
        const ERROR: &str = "invalid private socket";
        let listener = match UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(err)
                if err.kind() == std::io::ErrorKind::AddrInUse
                    && Self::remove_stale_socket(&path) =>
            {
                UnixListener::bind(&path).map_err(|_| ERROR)?
            }
            Err(_) => return Err(ERROR),
        };
        let own = fs::symlink_metadata(&path).map_err(|_| ERROR)?;
        if !own.file_type().is_socket() || own.nlink() != 1 {
            return Err(ERROR);
        }
        let socket = Self {
            listener,
            path,
            own,
        };
        fs::set_permissions(&socket.path, fs::Permissions::from_mode(0o660)).map_err(|_| ERROR)?;
        Ok(socket)
    }
}
impl Drop for Bound {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path).is_ok_and(|m| {
            m.file_type().is_socket() && m.dev() == self.own.dev() && m.ino() == self.own.ino()
        }) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

// This process speaks HTTP only. It never binds an IPC dispatcher or opens a
// database connection. Its account can contact Auth and the identity worker.
async fn run_invitations() -> Result<(), &'static str> {
    const ERROR: &str = "invalid invitation service";
    const LIMIT: u32 = 6;
    let dir = Path::new("/run/luminovia-invite-http");
    if env::var_os("RUNTIME_DIRECTORY").as_deref() != Some(dir.as_os_str())
        || env::var_os("LUMINOVIA_WORKER_KEY_FILE").is_some()
    {
        return Err(ERROR);
    }
    let meta = fs::symlink_metadata(dir).map_err(|_| ERROR)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o027 != 0 {
        return Err(ERROR);
    }
    let enabled = match env::var("PORTAL_INVITES_ENABLED").as_deref() {
        Ok("true") => true,
        Ok("false") => false,
        _ => return Err(ERROR),
    };

    let accounts = switch(
        "invite-http",
        "invite-http",
        "LUMINOVIA_INVITE_ACCOUNTS_HTTP",
    )?;
    let create = switch("invite-http", "invite-http", "LUMINOVIA_INVITE_CREATE_HTTP")?;
    if create && !accounts {
        return Err(ERROR);
    }
    let store = Arc::new(invite_store::InviteStore::load(create)?);
    let auth = Arc::new(invite_auth::InviteAuth::load(accounts)?);
    let delivery = Arc::new(Semaphore::new(LIMIT as usize));
    let listener = Bound::bind(dir.join("http.sock"))?;
    let mut tasks = JoinSet::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .map_err(|_| "signal unavailable")?;
    let result = loop {
        tokio::select! {
            _ = terminate.recv() => break Ok(()),
            _ = tokio::signal::ctrl_c() => break Ok(()),
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {},
            connection = listener.listener.accept(), if tasks.len() < 12 => {
                let Ok((stream, _)) = connection else { break Err(ERROR) };
                let request = invite_http::serve(stream, store.clone(), auth.clone(), delivery.clone(), enabled,accounts);
                tasks.spawn(timeout(Duration::from_secs(if accounts {63}else{44}), request));
            }
        }
    };
    drop(listener);
    let drain_deadline = tokio::time::Instant::now() + drain_budget("invite-http");
    drain_join_set(&mut tasks, drain_budget("invite-http")).await;
    // Hyper can drop a response future on disconnect. The detached delivery
    // still owns its permit until the identity worker has recorded the result.
    let remaining = drain_deadline.saturating_duration_since(tokio::time::Instant::now());
    if !remaining.is_zero() {
        let _ = timeout(remaining, delivery.acquire_many(LIMIT)).await;
    }
    result
}

use http_common::is_uuid as uuid;

#[cfg(test)]
mod header_tests {
    use super::http_common::{owned_header, single_header};
    #[test]
    fn ambiguous_and_invalid_headers_are_never_forwarded() {
        let mut headers = hyper::HeaderMap::new();
        for name in ["origin", "authorization", "content-type"] {
            assert_eq!(single_header(&headers, name), None);
            headers.insert(name, hyper::header::HeaderValue::from_static("first"));
            assert_eq!(single_header(&headers, name), Some("first"));
            headers.append(name, hyper::header::HeaderValue::from_static("second"));
            assert_eq!(owned_header(&headers, name), None);
            headers.insert(
                name,
                hyper::header::HeaderValue::from_bytes(&[0xff]).unwrap(),
            );
            assert_eq!(single_header(&headers, name), None);
        }
    }
}

#[cfg(test)]
mod identifier_tests {
    #[test]
    fn wire_uuid_accepts_both_cases_and_requires_all_separators() {
        let id = "e47665a1-a823-4a05-ac77-729327b03923";
        assert!(super::uuid(id));
        assert!(super::uuid(&id.to_uppercase()));
        for invalid in [
            id.replace('-', ""),
            id.replace('-', "_"),
            format!("{id}0"),
            id.replace('e', "g"),
        ] {
            assert!(!super::uuid(&invalid));
        }
    }
}

#[cfg(test)]
mod wakeup_tests {
    use super::{QueueWakeups, dispatch, transport::parse_wait_request};
    use std::time::Duration;

    #[test]
    fn family_isolation_and_invalid_channel_are_enforced() {
        assert!(QueueWakeups::allow_channel("mail", "mail"));
        assert!(QueueWakeups::allow_channel("mail", "push"));
        assert!(!QueueWakeups::allow_channel("mail", "webhook"));
        assert!(!QueueWakeups::allow_channel("mail", "other"));

        assert!(QueueWakeups::allow_channel("webhook", "webhook"));
        assert!(!QueueWakeups::allow_channel("webhook", "mail"));
        assert!(!QueueWakeups::allow_channel("webhook", "push"));

        for family in [
            "entry",
            "files",
            "identity",
            "integration",
            "launch",
            "platform",
            "removal",
        ] {
            for channel in ["mail", "push", "webhook"] {
                assert!(!QueueWakeups::allow_channel(family, channel));
            }
        }
    }

    #[test]
    fn wait_request_validation_rejects_unknown_fields_and_out_of_bounds_timeout() {
        let valid =
            parse_wait_request(br#"{"channel":"mail","since":7,"timeout_ms":100}"#).unwrap();
        assert_eq!(valid.channel, "mail");
        assert_eq!(valid.since, 7);
        assert_eq!(valid.timeout_ms, 100);
        assert!(parse_wait_request(br#"{"channel":"push","since":0,"timeout_ms":45000}"#).is_ok());

        for bad in [
            br#"{"channel":"mail","since":0,"timeout_ms":99}"#.as_slice(),
            br#"{"channel":"mail","since":0,"timeout_ms":45001}"#.as_slice(),
            br#"{"channel":"mail","since":0,"timeout_ms":1000,"extra":true}"#.as_slice(),
            br#"{"channel":"mail","since":0}"#.as_slice(),
        ] {
            assert_eq!(parse_wait_request(bad).err(), Some("22023"));
        }
    }

    #[tokio::test]
    async fn wait_handles_immediate_change_timeout_live_notify_and_access_control() {
        let wakeups = QueueWakeups::new();
        assert_eq!(
            wakeups
                .wait("mail", "webhook", 0, Duration::from_millis(100))
                .await,
            Err(dispatch::ACCESS)
        );
        assert_eq!(
            wakeups
                .wait("mail", "unknown", 0, Duration::from_millis(100))
                .await,
            Err(dispatch::ACCESS)
        );

        assert_eq!(
            wakeups
                .wait("mail", "mail", 0, Duration::from_millis(100))
                .await,
            Ok((0, false))
        );

        wakeups.notify("mail");
        assert_eq!(
            wakeups
                .wait("mail", "mail", 0, Duration::from_millis(100))
                .await,
            Ok((1, true))
        );
        // Client ahead of a restarted worker also wakes immediately to sweep.
        assert_eq!(
            wakeups
                .wait("mail", "mail", 9, Duration::from_millis(100))
                .await,
            Ok((1, true))
        );

        let notifier = wakeups.clone();
        let notify_task = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(25)).await;
            notifier.notify("push");
        });
        assert_eq!(
            wakeups
                .wait("mail", "push", 0, Duration::from_secs(2))
                .await,
            Ok((1, true))
        );
        notify_task.await.unwrap();
    }
}

#[cfg(test)]
mod drain_tests {
    use super::{drain_budget, drain_join_set};
    use std::time::Duration;
    use tokio::task::JoinSet;

    #[test]
    fn drain_budgets_stay_below_systemd_timeout_stop_sec() {
        assert!(drain_budget("files") < Duration::from_secs(75));
        assert!(drain_budget("platform") < Duration::from_secs(75));
        assert!(drain_budget("launch") < Duration::from_secs(30));
        assert!(drain_budget("deletions-http") < Duration::from_secs(55));
        assert!(drain_budget("invite-http") < Duration::from_secs(78));
        assert!(drain_budget("entry") < Duration::from_secs(18));
        assert!(drain_budget("mail") < Duration::from_secs(18));
        assert!(drain_budget("webhook") < Duration::from_secs(18));
    }

    #[tokio::test]
    async fn drain_join_set_aborts_tasks_exceeding_budget() {
        let mut tasks = JoinSet::new();
        tasks.spawn(std::future::pending::<()>());
        let started = tokio::time::Instant::now();
        tokio::time::timeout(
            Duration::from_secs(1),
            drain_join_set(&mut tasks, Duration::from_millis(30)),
        )
        .await
        .unwrap();
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(tasks.is_empty());
    }
}

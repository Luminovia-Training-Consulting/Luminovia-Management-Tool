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
            Err((code, message)) => luminovia_backend::problem::ApiError::from_slug(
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
    use luminovia_backend::invoice_repository::BrandUpload;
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
#[path = "../common/clamd.rs"]
mod clamd;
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
        let templates_only =
            luminovia_backend::invoice_repository::removal::configured_templates_only()
                .map_err(|_| CONFIG)?;
        let service = Arc::new(Service {
            root,
            key,
            templates_only,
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
        while tasks.join_next().await.is_some() {}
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
                luminovia_backend::invoice_repository::removal::account_operation(
                    self.templates_only,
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
            "PT409" => (409, "version_superseded"),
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
        super::clamd::scan(endpoint()?, bytes).await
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

    use super::uuid as valid_uuid;
    use axum::{
        body::Body,
        http::{HeaderValue, StatusCode, header},
        response::{IntoResponse, Response},
    };
    use serde_json::Value;

    pub(super) async fn handle(
        service: &Service,
        token: &str,
        actor: &str,
        input: &Value,
    ) -> Response {
        match super::file_download_flow::handle(service, token, actor, input).await {
            Ok((bytes, mime, filename_or_version)) => {
                if input["action"] == "job_source_available" && bytes.is_empty() {
                    return (StatusCode::NO_CONTENT, Body::empty()).into_response();
                }
                let avatar = input["action"] == "avatar";
                let disposition = if avatar {
                    "inline; filename=\"avatar.png\"".to_owned()
                } else {
                    filename_or_version.clone()
                };
                let (Ok(mime), Ok(disposition)) = (
                    HeaderValue::from_str(&mime),
                    HeaderValue::from_str(&disposition),
                ) else {
                    return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
                };
                let mut response = Response::new(Body::from(bytes));
                *response.status_mut() = StatusCode::OK;
                let headers = response.headers_mut();
                headers.insert(header::CONTENT_TYPE, mime);
                headers.insert(header::CONTENT_DISPOSITION, disposition);
                headers.insert(
                    header::HeaderName::from_static("content-security-policy"),
                    HeaderValue::from_static("default-src 'none'; sandbox"),
                );
                if avatar {
                    if !valid_uuid(&filename_or_version) {
                        return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
                    }
                    let Ok(version) = HeaderValue::from_str(&filename_or_version) else {
                        return error(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
                    };
                    headers.insert(header::HeaderName::from_static("x-avatar-version"), version);
                }
                response
            }
            Err((status, message)) => error(
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                message,
            ),
        }
    }

    fn error(status: StatusCode, message: &str) -> Response {
        luminovia_backend::problem::ApiError::from_slug(status, message).into_response()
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
    use super::dispatch::Worker;
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;
    use std::{
        fs,
        io::{self, Error, ErrorKind},
        path::Path,
        sync::Arc,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
    };
    use zeroize::Zeroizing;

    const MAX_REQUEST: usize = 4 * 1024 * 1024;
    const MAX_RESPONSE: usize = 8 * 1024 * 1024;
    const AUTH: usize = 32;
    pub struct Peer {
        key: Zeroizing<Vec<u8>>,
        worker: Arc<Worker>,
    }
    impl Peer {
        pub fn new(worker: Arc<Worker>, secret: &Path) -> io::Result<Self> {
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
            Ok(Self { worker, key })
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
        pub async fn serve(self: Arc<Self>, mut io: UnixStream) -> io::Result<()> {
            let mut challenge = [0u8; 32];
            getrandom::fill(&mut challenge).map_err(|_| Error::other("challenge unavailable"))?;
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
            let (name, body) = bytes.split_at(
                bytes
                    .iter()
                    .position(|v| *v == 0)
                    .ok_or(ErrorKind::InvalidInput)?,
            );
            if !(1..=80).contains(&name.len())
                || !name
                    .iter()
                    .all(|v| v.is_ascii_lowercase() || v.is_ascii_digit() || *v == b'_')
                || body.get(1) != Some(&b'{')
            {
                return Err(ErrorKind::InvalidInput.into());
            }
            let name = std::str::from_utf8(name).map_err(|_| ErrorKind::InvalidInput)?;
            let reply = match self.worker.call(name, &body[1..]).await {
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
            io.write_all(&self.mac(2, &challenge, &payload).finalize().into_bytes())
                .await?;
            io.write_all(&payload).await?;
            io.shutdown().await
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
use tokio::{net::UnixListener, sync::Semaphore, task::JoinSet, time::timeout};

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
    let peer = Arc::new(
        transport::Peer::new(worker.clone(), Path::new(&secret))
            .map_err(|_| "invalid worker key")?,
    );
    let auth = login
        .then(login_auth::Auth::load)
        .transpose()?
        .map(Arc::new);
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
    // Keep room for private IPC even if password exchanges are waiting on Auth.
    let public_capacity = Arc::new(Semaphore::new(if documents || branding {
        8
    } else if login || lti {
        4
    } else {
        6
    }));
    let limit = Arc::new(Semaphore::new(if documents || branding { 12 } else { 6 }));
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
                let Ok(permit)=limit.clone().try_acquire_owned() else {continue};
                let auth=peer.clone();
                tasks.spawn(async move{
                    let _permit=permit;
                    let _=timeout(Duration::from_secs(12),auth.serve(stream)).await;
                });
            }
            connection=async { match &http { Some(socket) => socket.listener.accept().await, None => std::future::pending().await } }, if !(documents || branding) || (public_capacity.available_permits()>0 && limit.available_permits()>0) =>{
                let (stream,_) = connection.map_err(|_| SOCKET)?;
                let Ok(slot)=public_capacity.clone().try_acquire_owned() else {continue};
                let Ok(permit)=limit.clone().try_acquire_owned() else {continue};
                let shared = worker.clone();
                let auth = auth.clone();
                let base=lti_base.clone();
                let documents=documents_service.clone();
                let branding=branding_service.clone();
                tasks.spawn(async move {
                    let _permits=(slot,permit);
                    if let Some(service)=branding {
                        let _=timeout(Duration::from_secs(45), branding_http::serve(stream,service)).await;
                        return;
                    }
                    if let Some(service)=documents {
                        let _=timeout(Duration::from_secs(210), document_http::serve(stream,service)).await;
                        return;
                    }
                    let _=timeout(Duration::from_secs(if base.is_some(){22}else{12}), async move {
                        match (auth,base) {
                            (Some(auth),_)=>login_http::serve(stream,shared,auth).await,
                            (None,Some(base))=>lti_http::serve(stream,shared,base).await,
                            (None,None)=>company_http::serve(stream,shared).await,
                        }
                    }).await;
                });
            }
        }
    }
    drop(http);
    drop(listener);
    while tasks.join_next().await.is_some() {}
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
    fn bind(path: std::path::PathBuf) -> Result<Self, &'static str> {
        const ERROR: &str = "invalid private socket";
        let listener = UnixListener::bind(&path).map_err(|_| ERROR)?;
        let own = fs::symlink_metadata(&path).map_err(|_| ERROR)?;
        if !own.file_type().is_socket() {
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
    while tasks.join_next().await.is_some() {}
    // Hyper can drop a response future on disconnect. The detached delivery
    // still owns its permit until the identity worker has recorded the result.
    let _drained = delivery.acquire_many(LIMIT).await.map_err(|_| ERROR)?;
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

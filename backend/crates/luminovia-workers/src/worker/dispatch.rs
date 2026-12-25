//! Each process serves one explicit set of service operations and one
//! installation. No request parameter can change the selected login.
use luminovia_db::invoice_repository::{
    InvoiceRepository, ReadError, billing_worker, entry_worker, file_worker, identity_worker,
    integration_worker, launch_worker, learning_worker,
};
use luminovia_db::invoice_repository::{file_worker::FileInput, mail_worker};
use serde_json::Value;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{env, time::Duration};

pub(super) static PDF_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
pub(super) type Reply = Result<Value, &'static str>;
pub(super) const ACCESS: &str = "42501";
pub(super) const STORAGE: &str = "08006";
mod role_dao;
pub(super) fn code(e: ReadError) -> &'static str {
    match e {
        ReadError::Denied => ACCESS,
        ReadError::Conflict => "40001",
        ReadError::RateLimited => "PT429",
        ReadError::TooLarge => "54000",
        ReadError::BadRequest => "22023",
        ReadError::AcademySeatLimit
        | ReadError::AcademyCourseUnpublished
        | ReadError::AcademyCourseCapacityReached => "PT409",
        _ => STORAGE,
    }
}
pub(super) fn db(prefix: &str) -> Result<PgConnectOptions, &'static str> {
    luminovia_db::storage::options(
        [
            env::var_os("LUMINOVIA_INVOICE_DB_SOCKET"),
            env::var_os("LUMINOVIA_INVOICE_DB_DATABASE"),
            env::var_os(format!("LUMINOVIA_{prefix}_DB_LOGIN")),
            env::var_os(format!("LUMINOVIA_{prefix}_DB_PASSWORD_FILE")),
        ],
        "invalid worker database settings",
    )
}
enum Store {
    Queue(PgPool),
    Mail(PgPool, InvoiceRepository),
    Portal(InvoiceRepository),
    Removal(Box<super::removal::Worker>),
}
pub struct Worker {
    store: Store,
    installation: String,
    family: String,
}

// Each typed LTI command uses a fresh launch transaction. In particular,
// verifying an assertion cannot carry its session settings into token issuance.
macro_rules! launch_commands {
    ($($method:ident($input:ident) => $handler:ident,)+) => {
        $(
            pub(super) async fn $method(&self, request: launch_worker::$input) -> Reply {
                let mut tx = self.queue("launch").await?;
                let reply = launch_worker::$handler(&mut tx, &self.installation, request)
                    .await
                    .map_err(|error| error.code());
                Self::finish(tx, reply).await
            }
        )+
    };
}

impl Worker {
    pub fn family(&self) -> &str {
        &self.family
    }
    pub async fn load(family: String) -> Result<Self, &'static str> {
        let installation =
            env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
        if installation
            .parse::<luminovia_domain::identifiers::UserId>()
            .is_err()
        {
            return Err("invalid installation");
        }
        let store = match family.as_str() {
            "removal" => {
                Store::Removal(Box::new(super::removal::Worker::load(&installation).await?))
            }
            "platform" => {
                if env::var_os("LUMINOVIA_INVOICE_DB_LOGIN")
                    == env::var_os("LUMINOVIA_COMMAND_DB_LOGIN")
                {
                    return Err("separate command login required");
                }
                let read = InvoiceRepository::connect(db("INVOICE")?, 1)
                    .await
                    .map_err(|_| STORAGE)?;
                let command = InvoiceRepository::connect(db("COMMAND")?, 2)
                    .await
                    .map_err(|_| STORAGE)?;
                Store::Portal(read.with_commands(command))
            }
            "entry" | "integration" | "launch" | "files" | "identity" | "mail" | "webhook" => {
                let role = !matches!(family.as_str(), "identity" | "webhook");
                let pool = PgPoolOptions::new()
                    .max_connections(2)
                    .acquire_timeout(Duration::from_secs(2))
                    .idle_timeout(Some(Duration::from_secs(60)))
                    .max_lifetime(Some(Duration::from_secs(900)))
                    .test_before_acquire(false)
                    .after_connect(move |conn, _| {
                        Box::pin(async move {
                            let ok = role_dao::valid(conn, role).await?;
                            if !ok {
                                return Err(sqlx::Error::Protocol(
                                    "invalid worker identity".into(),
                                ));
                            }
                            Ok(())
                        })
                    })
                    .connect_with(db("WORKER")?)
                    .await
                    .map_err(|_| STORAGE)?;
                if family == "mail" {
                    Store::Mail(
                        pool,
                        InvoiceRepository::connect(db("INVOICE")?, 2)
                            .await
                            .map_err(|_| STORAGE)?,
                    )
                } else {
                    Store::Queue(pool)
                }
            }
            _ => return Err("invalid worker family"),
        };
        Ok(Self {
            store,
            installation,
            family,
        })
    }
    pub(super) async fn publish_brand(
        &self,
        actor: &str,
        version: i32,
        upload: luminovia_db::invoice_repository::BrandUpload,
    ) -> Reply {
        let Store::Portal(repository) = &self.store else {
            return Err(ACCESS);
        };
        repository
            .publish_brand_upload(&self.installation, actor, version, upload)
            .await
            .map_err(code)
    }

    pub async fn call(&self, name: &str, body: &[u8]) -> Reply {
        if self.family == "integration" {
            // The socket adapter always sends the HTTP envelope. Never accept
            // pre-hashed legacy SQL arguments in place of that route check.
            if name != "company_integration_http" {
                return Err(ACCESS);
            }
            return match serde_json::from_slice(body) {
                Ok(request) => self.company(request).await,
                Err(_) => Ok(serde_json::json!({"status":400,"body":{"error":"invalid_request"}})),
            };
        }
        self.dispatch(name, body).await
    }
    async fn begin(
        &self,
        pool: &PgPool,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, &'static str> {
        role_dao::begin(pool, &self.family).await
    }
    async fn queue(
        &self,
        family: &str,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, &'static str> {
        let Store::Queue(pool) = &self.store else {
            return Err(ACCESS);
        };
        if self.family != family {
            return Err(ACCESS);
        }
        self.begin(pool).await
    }
    async fn finish(tx: sqlx::Transaction<'static, sqlx::Postgres>, result: Reply) -> Reply {
        let value = result?;
        tx.commit().await.map_err(|e| code(e.into()))?;
        Ok(value)
    }

    pub(super) async fn reserve_login(&self, attempt: entry_worker::LoginAttempt) -> Reply {
        let mut tx = self.queue("entry").await?;
        let reply = attempt
            .reserve(&mut tx, &self.installation)
            .await
            .map_err(|e| e.code());
        Self::finish(tx, reply).await
    }
    pub(super) async fn profile_active(&self, user_id: String) -> Reply {
        let mut tx = self.queue("entry").await?;
        let reply =
            entry_worker::human_login_profile_active_user(&mut tx, &self.installation, &user_id)
                .await
                .map(Value::Bool)
                .map_err(|e| e.code());
        Self::finish(tx, reply).await
    }
    launch_commands! {
        ags(AgsRequest) => execute_ags,
        resource_memberships(ResourceMemberships) => lti_resource_memberships_typed,
        registration(Registration) => registration,
        issue(Issue) => issue,
        register(Register) => register,
        receive(Receive) => receive,
    }

    pub(super) async fn company(&self, request: integration_worker::http::Envelope) -> Reply {
        if self.family != "integration" {
            return Err(ACCESS);
        }
        let command = match integration_worker::http::prepare(request) {
            Ok(command) => command,
            Err(response) => return Ok(response),
        };
        let mut tx = self.queue("integration").await?;
        let reply = integration_worker::http::execute(&mut tx, &self.installation, command)
            .await
            .map_err(code);
        Self::finish(tx, reply).await
    }

    pub(super) async fn download_plan(&self, request: &Value, facts: &Value) -> Reply {
        if self.family != "files" {
            return Err(ACCESS);
        }
        let plan =
            file_worker::DownloadPlan::prepare_values(request, facts).map_err(|e| e.code())?;
        self.resolve_download(plan).await
    }

    async fn resolve_download(&self, plan: file_worker::DownloadPlan) -> Reply {
        let pending = match plan.direct() {
            Ok(ready) => return Ok(ready),
            Err(pending) => pending,
        };
        let mut tx = self.queue("files").await?;
        let result = pending
            .resolve(&mut tx, &self.installation)
            .await
            .map_err(|e| e.code());
        Self::finish(tx, result).await
    }

    pub(super) async fn file_command(&self, name: &str, body: &Value) -> Reply {
        self.files(name, FileInput::Native(body)).await
    }

    async fn files(&self, name: &str, body: FileInput<'_>) -> Reply {
        let route = format!("/rest/v1/rpc/{name}");
        let path = route.as_str();
        let tenant = &self.installation;
        // Only allow compiled file commands. Neither adapter can select a
        // different database role, installation or worker family.
        enum Service {
            Documents,
            Learning,
            Billing,
        }
        let service = if file_worker::FILE_WORKER_ROUTES.contains(&path) {
            Service::Documents
        } else if learning_worker::LEARNING_WORKER_ROUTES.contains(&path) {
            Service::Learning
        } else if billing_worker::BILLING_WORKER_ROUTES.contains(&path) {
            Service::Billing
        } else {
            return Err(ACCESS);
        };
        let mut tx = self.queue("files").await?;
        let reply = match service {
            Service::Documents => file_worker::execute(&mut tx, tenant, path, body)
                .await
                .map_err(|e| e.code()),
            Service::Learning => learning_worker::execute(&mut tx, tenant, path, body)
                .await
                .map_err(code),
            Service::Billing => billing_worker::execute(&mut tx, tenant, path, body)
                .await
                .map_err(code),
        };
        Self::finish(tx, reply).await
    }

    async fn dispatch(&self, name: &str, body: &[u8]) -> Reply {
        let tenant = &self.installation;
        // Pure request projections never acquire a database connection.
        match (self.family.as_str(), name) {
            ("files", "academy_public_asset") => {
                return Ok(file_worker::academy_public_asset(body));
            }
            ("files", "academy_asset_input") => return Ok(file_worker::academy_asset_input(body)),
            ("files", "document_input") => return Ok(file_worker::document_input(body)),
            ("files", "upload_input") => return Ok(file_worker::upload_input(body)),
            ("files", "validate_avatar") => return Ok(file_worker::validate_avatar(body)),
            ("files", "render_pdf") => {
                // Keep CPU-bound font shaping off the async executor. A timed-out
                // request holds its permit until the blocking work really ends.

                let permit =
                    tokio::time::timeout(std::time::Duration::from_secs(15), PDF_SLOTS.acquire())
                        .await
                        .map_err(|_| STORAGE)?
                        .map_err(|_| STORAGE)?;
                let input = body.to_owned();
                return tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    file_worker::render_pdf(&input)
                })
                .await
                .map_err(|_| STORAGE);
            }
            ("files", "scanner_policy") => return Ok(file_worker::scanner_policy(body)),
            ("files", "scanner_receipt") => return Ok(file_worker::scanner_receipt(body)),
            ("files", "file_request") => return Ok(file_worker::file_request(body)),
            ("identity", "account_creation_input") => {
                return Ok(identity_worker::account_creation_input(body));
            }
            ("identity", "invitation_rejection") => {
                return Ok(identity_worker::invitation_rejection(body));
            }
            ("identity", "mail_test_input") => return Ok(identity_worker::mail_test_input(body)),
            ("identity", "normalize_invitation") => {
                return Ok(identity_worker::normalize_invitation(body));
            }
            ("identity", "role_command") => return Ok(identity_worker::role_command(body)),
            ("launch", "project_lti_protocol") => return Ok(launch_worker::project_protocol(body)),
            ("launch", "roster_input") => return Ok(launch_worker::roster_input(body)),
            ("platform", "portal_route") => {
                return Ok(luminovia_db::portal_route::resolve(body));
            }
            _ => {}
        }
        if self.family == "files" {
            if name == "document_download" {
                let plan = file_worker::DownloadPlan::prepare(body).map_err(|e| e.code())?;
                return self.resolve_download(plan).await;
            }
            return self.files(name, FileInput::Wire(body)).await;
        }
        let pool = match &self.store {
            Store::Removal(worker) => return worker.call(tenant, name, body).await,
            Store::Portal(repository) => {
                return match name {
                    "use_account_api_token" => repository.use_account_api_token(tenant, body).await,
                    "publish_academy_scanned_logo" => {
                        repository.publish_academy_scanned_logo(tenant, body).await
                    }
                    "publish_academy_scanned_pwa_icon" => {
                        repository
                            .publish_academy_scanned_pwa_icon(tenant, body)
                            .await
                    }
                    _ => return Err(ACCESS),
                }
                .map_err(code);
            }
            Store::Queue(pool) | Store::Mail(pool, _) => pool,
        };
        let mut tx = self.begin(pool).await?;
        let route = format!("/rest/v1/rpc/{name}");
        let path = route.as_str();
        macro_rules! invoke {
 ($module:ident:$($op:ident),+)=>{match name{
 $(stringify!($op)=>$module::$op(&mut tx,tenant,body).await.map_err(|e|e.code()),)+ _=>Err(ACCESS)
 }};
 }
        let result = match self.family.as_str() {
            "webhook" => luminovia_db::invoice_repository::webhook_worker::execute(
                &mut tx, tenant, name, body,
            )
            .await
            .map_err(code),
            "mail" => {
                let Store::Mail(_, reader) = &self.store else {
                    return Err(ACCESS);
                };
                mail_worker::execute(&mut tx, tenant, path, body, reader)
                    .await
                    .map_err(code)
            }
            "entry" => {
                invoke!(entry_worker:human_login_profile_active,reserve_human_login,reserve_login_attempt,receive_website_enquiry,receive_website_form,_record_account_access_mail)
            }
            "launch" => {
                invoke!(launch_worker:lti_ags_service,lti_complete_dynamic_registration,lti_issue_service_token,lti_resource_memberships,lti_service_registration,receive_lti_deep_link,lti_course_memberships)
            }
            "identity" if identity_worker::IDENTITY_WORKER_ROUTES.contains(&path) => {
                identity_worker::execute(&mut tx, tenant, path, body)
                    .await
                    .map_err(code)
            }
            _ => Err(ACCESS),
        };
        Self::finish(tx, result).await
    }
}

#[cfg(test)]
mod storage_tests {
    //! Exercise the real Storage adapter against an isolated HTTP peer. No DB
    //! connection or Supabase service key is needed to verify object integrity.
    use super::super::document_http::Service;
    use super::{PgConnectOptions, PgPoolOptions, Store, Worker};
    use sha2::{Digest, Sha256};
    use std::{sync::Arc, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        time::timeout,
    };

    async fn storage(reply: &'static [u8]) -> (Service, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root = format!("http://{}/", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                assert!(request.len() < 4096);
                request.push(socket.read_u8().await.unwrap());
            }
            socket.write_all(reply).await.unwrap();
            if reply.ends_with(b"pending\r\n") {
                // No terminating chunk. The native reader must abort on overflow.
                let mut end = [0; 1];
                assert_eq!(socket.read(&mut end).await.unwrap(), 0);
            }
            String::from_utf8(request).unwrap()
        });
        let worker = Worker {
            store: Store::Queue(PgPoolOptions::new().connect_lazy_with(PgConnectOptions::new())),
            installation: "test".into(),
            family: "files".into(),
        };
        (
            Service {
                worker: Arc::new(worker),
                root,
                client: reqwest::Client::builder().no_proxy().build().unwrap(),
                secret: "local-fixture".to_owned().into(),
            },
            handle,
        )
    }

    #[tokio::test]
    async fn only_the_requested_range_and_matching_digest_are_released() {
        let selected = &b"prefixabcsuffix"[6..9];
        let hash = luminovia_domain::hex::encode_lower(&Sha256::digest(selected));
        const REPLY: &[u8] =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n2\r\nbc\r\n0\r\n\r\n";
        let (service, peer) = storage(REPLY).await;
        assert_eq!(
            service
                .download("folder/file", Some(3), &hash)
                .await
                .unwrap(),
            selected
        );
        assert!(
            peer.await
                .unwrap()
                .starts_with("GET /backend/storage/v1/object/portal-clean/folder/file HTTP/1.1")
        );
        for (size, digest, expected) in [
            (3, hash.clone(), Ok(true)),
            (4, hash.clone(), Err(409)),
            (2, hash, Err(409)),
            (
                3,
                luminovia_domain::hex::encode_lower(&Sha256::digest(b"abd")),
                Err(409),
            ),
        ] {
            let (service, peer) = storage(REPLY).await;
            assert_eq!(
                service.quarantine_matches("file", size, &digest).await,
                expected
            );
            assert!(peer.await.unwrap().contains("/portal-quarantine/file "));
        }
    }

    #[tokio::test]
    async fn overflow_aborts_an_unfinished_transfer_and_truncation_is_never_success() {
        let hash = luminovia_domain::hex::encode_lower(&Sha256::digest(b"abc"));
        for (reply, status) in [
            (
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n7\r\npending\r\n"
                    .as_slice(),
                409,
            ),
            (b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nab", 503),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: 1000000000\r\n\r\n",
                409,
            ),
        ] {
            let (service, peer) = storage(reply).await;
            timeout(Duration::from_secs(3), async {
                assert_eq!(service.clean_matches("file", 3, &hash).await, Err(status));
                peer.await.unwrap();
            })
            .await
            .unwrap();
        }
    }

    #[tokio::test]
    async fn retries_distinguish_missing_objects_from_bad_routes() {
        let hash = "0".repeat(64);
        for (reply, expected) in [
        (
            b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n{\"code\":\"NoSuchKey\"}"
                .as_slice(),
            Ok(false),
        ),
        (
            b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n{\"statusCode\":\"404\",\"error\":\"not_found\",\"code\":\"NoSuchKey\"}",
            Ok(false),
        ),
        (
            b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n{\"code\":\"BadRequest\"}",
            Err(503),
        ),
        (
            b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n{\"code\":\"NotFound\"}",
            Err(503),
        ),
        (
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 5000\r\n\r\n",
            Err(503),
        ),
    ] {
        let (service, peer) = storage(reply).await;
        assert_eq!(service.clean_matches("file", 3, &hash).await, expected);
        peer.await.unwrap();
    }
    }
}

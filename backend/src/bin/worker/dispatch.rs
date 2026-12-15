//! Each process serves one explicit set of service operations and one
//! installation. No request parameter can change the selected login.
use luminovia_backend::invoice_repository::mail_worker;
use luminovia_backend::invoice_repository::{
    InvoiceRepository, ReadError, billing_worker, entry_worker, file_worker, identity_worker,
    integration_worker, launch_worker, learning_worker,
};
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
const ROLE:&str="select current_user=session_user and r.rolcanlogin
 and not (r.rolsuper or r.rolinherit or r.rolcreatedb or r.rolcreaterole or r.rolreplication or r.rolbypassrls)
 and r.rolname not in ('authenticated','service_role','authenticator','anon','supabase_admin')
 and not exists(select from pg_catalog.pg_auth_members m where m.roleid=r.oid or (m.member=r.oid
 and (m.roleid<>'service_role'::regrole or m.admin_option or m.inherit_option)))
 and pg_has_role(r.oid,'service_role','SET')=$1 from pg_catalog.pg_roles r where r.rolname=session_user";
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
    crate::storage::options(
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
impl Worker {
    pub fn family(&self) -> &str {
        &self.family
    }
    pub async fn load(family: String) -> Result<Self, &'static str> {
        let installation =
            env::var("LUMINOVIA_INSTALLATION_ID").map_err(|_| "missing installation")?;
        if installation
            .parse::<luminovia_backend::identifiers::UserId>()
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
                    .after_connect(move |conn, _| {
                        Box::pin(async move {
                            let ok: bool =
                                sqlx::query_scalar(ROLE).bind(role).fetch_one(conn).await?;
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
        upload: luminovia_backend::invoice_repository::BrandUpload,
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
        self.dispatch(name, body, None, None).await
    }

    pub(super) async fn reserve_login(&self, identifier: String, password_length: usize) -> Reply {
        if self.family != "entry" {
            return Err(ACCESS);
        }
        self.dispatch(
            "reserve_human_login",
            &[],
            None,
            Some((identifier, password_length)),
        )
        .await
    }

    pub(super) async fn company(&self, request: integration_worker::http::Envelope) -> Reply {
        if self.family != "integration" {
            return Err(ACCESS);
        }
        match integration_worker::http::prepare(request) {
            Ok(command) => {
                self.dispatch("company_integration_http", &[], Some(command), None)
                    .await
            }
            Err(response) => Ok(response),
        }
    }

    async fn dispatch(
        &self,
        name: &str,
        body: &[u8],
        company: Option<integration_worker::http::Prepared>,
        login: Option<(String, usize)>,
    ) -> Reply {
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

                let permit = PDF_SLOTS.acquire().await.map_err(|_| STORAGE)?;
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
                return Ok(luminovia_backend::portal_route::resolve(body));
            }
            _ => {}
        }
        let download = if self.family == "files" && name == "document_download" {
            match file_worker::DownloadPlan::prepare(body)
                .map_err(|e| e.code())?
                .direct()
            {
                Ok(ready) => return Ok(ready),
                Err(pending) => Some(pending),
            }
        } else {
            None
        };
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
        let mut tx = pool.begin().await.map_err(|_| STORAGE)?;
        let identity = self.family == "identity";
        let mode = if identity {
            "set transaction isolation level serializable, read write"
        } else {
            "set transaction isolation level read committed, read write"
        };
        sqlx::query(mode)
            .execute(&mut *tx)
            .await
            .map_err(|_| STORAGE)?;
        if !identity && self.family != "webhook" {
            sqlx::query("set local role service_role")
                .execute(&mut *tx)
                .await
                .map_err(|_| STORAGE)?;
        }
        for q in [
            "set local statement_timeout='5s'",
            "set local lock_timeout='2s'",
            "set local datestyle='ISO, YMD'",
            "set local time zone 'UTC'",
            "set local search_path=pg_catalog",
        ] {
            sqlx::query(q)
                .execute(&mut *tx)
                .await
                .map_err(|_| STORAGE)?;
        }
        let route = format!("/rest/v1/rpc/{name}");
        let path = route.as_str();
        macro_rules! invoke {
 ($module:ident:$($op:ident),+)=>{match name{
 $(stringify!($op)=>$module::$op(&mut tx,tenant,body).await.map_err(|e|e.code()),)+ _=>Err(ACCESS)
 }};
 }
        let result = match self.family.as_str() {
            "webhook" => luminovia_backend::invoice_repository::webhook_worker::execute(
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
                if let Some((identifier, password_length)) = login {
                    entry_worker::reserve_human_login_fields(
                        &mut tx,
                        tenant,
                        identifier,
                        password_length,
                    )
                    .await
                    .map_err(|error| error.code())
                } else {
                    invoke!(entry_worker:human_login_profile_active,reserve_human_login,reserve_login_attempt,receive_website_enquiry,receive_website_form,_record_account_access_mail)
                }
            }
            "integration" => {
                integration_worker::http::execute(&mut tx, tenant, company.ok_or(ACCESS)?)
                    .await
                    .map_err(code)
            }
            "launch" => {
                invoke!(launch_worker:lti_ags_service,lti_complete_dynamic_registration,lti_issue_service_token,lti_resource_memberships,lti_service_registration,receive_lti_deep_link,lti_course_memberships)
            }
            "files" if name == "document_download" => download
                .ok_or(ACCESS)?
                .resolve(&mut tx, tenant)
                .await
                .map_err(|e| e.code()),
            "files" if file_worker::FILE_WORKER_ROUTES.contains(&path) => {
                file_worker::execute(&mut tx, tenant, path, body)
                    .await
                    .map_err(|e| e.code())
            }
            "files" if learning_worker::LEARNING_WORKER_ROUTES.contains(&path) => {
                learning_worker::execute(&mut tx, tenant, path, body)
                    .await
                    .map_err(code)
            }
            "files" if billing_worker::BILLING_WORKER_ROUTES.contains(&path) => {
                billing_worker::execute(&mut tx, tenant, path, body)
                    .await
                    .map_err(code)
            }
            "identity" if identity_worker::IDENTITY_WORKER_ROUTES.contains(&path) => {
                identity_worker::execute(&mut tx, tenant, path, body)
                    .await
                    .map_err(code)
            }
            _ => Err(ACCESS),
        }?;
        tx.commit().await.map_err(|e| code(e.into()))?;
        Ok(result)
    }
}

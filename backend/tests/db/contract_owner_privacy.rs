//! Ported from `scripts/contract-owner-privacy-db-tests.mjs`.
//! Disposable PostgreSQL/RLS checks for personal contract privacy and registration.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{container_sql, execute_url_sql, q, replay_fixture_history};
use crate::qa::util::{QaError, random_uuid};

struct ContractDbGuard {
    container: String,
    database: String,
    database_url: Option<String>,
    dropped: bool,
}

impl ContractDbGuard {
    fn new(container: String, database: String, database_url: Option<String>) -> Self {
        Self {
            container,
            database,
            database_url,
            dropped: false,
        }
    }

    async fn sql_on(&self, target: &str, text: &str) -> Result<String, QaError> {
        match self.database_url.as_deref() {
            Some(url) => execute_url_sql(url, target, text).await,
            None => container_sql(&self.container, target, text, false).await,
        }
    }

    async fn sql(&self, text: &str) -> Result<String, QaError> {
        self.sql_on(&self.database, text).await
    }

    /// Executes the check as a specific identity so administrative fixture privileges cannot mask the tested access.
    async fn actor(&self, id: &str, statement: &str, aal: &str) -> Result<String, QaError> {
        let claims = json!({
            "sub": id,
            "aal": aal,
            "role": "authenticated",
        })
        .to_string();
        self.sql(&format!(
            "begin;set local role authenticated;set local request.jwt.claims={};{};commit;",
            q(&claims),
            statement
        ))
        .await
    }

    async fn cleanup(mut self) -> Result<(), QaError> {
        self.dropped = true;
        self.sql_on(
            "postgres",
            &format!("drop database if exists {} with(force)", self.database),
        )
        .await?;
        Ok(())
    }
}

impl Drop for ContractDbGuard {
    fn drop(&mut self) {
        if self.dropped {
            return;
        }
        let drop_stmt = format!("drop database if exists {} with(force)", self.database);
        if let Some(url) = self.database_url.clone() {
            let handle = std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    let _ = rt.block_on(execute_url_sql(&url, "postgres", &drop_stmt));
                }
            });
            let _ = handle.join();
        } else {
            let _ = std::process::Command::new("docker")
                .args([
                    "exec",
                    "-i",
                    &self.container,
                    "psql",
                    "-U",
                    "postgres",
                    "-d",
                    "postgres",
                    "-X",
                    "-qAt",
                    "-v",
                    "ON_ERROR_STOP=1",
                    "-c",
                    &drop_stmt,
                ])
                .output();
        }
    }
}

struct ReserveOpts<'a> {
    subject: Option<&'a str>,
    size: i64,
    key: Option<String>,
    replace: Option<&'a str>,
    name: &'a str,
    aal: &'a str,
}

impl<'a> Default for ReserveOpts<'a> {
    fn default() -> Self {
        Self {
            subject: None,
            size: 256,
            key: None,
            replace: None,
            name: "Fictional.pdf",
            aal: "aal1",
        }
    }
}

/// Reserves a document version with controlled owner, size and retry context.
async fn reserve(db: &ContractDbGuard, who: &str, opts: ReserveOpts<'_>) -> Result<Value, QaError> {
    let subject = opts.subject.unwrap_or(who);
    let key = opts.key.unwrap_or_else(random_uuid);
    let replace_sql = match opts.replace {
        Some(target) => q(target),
        None => "null".to_owned(),
    };
    let raw = db
        .actor(
            who,
            &format!(
                "select public.reserve_document({},'application/pdf',{},'personal','contract',null,null,{},{replace_sql},{})",
                q(opts.name),
                opts.size,
                q(&key),
                q(subject),
            ),
            opts.aal,
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn str_field<'a>(value: &'a Value, field: &str) -> Result<&'a str, QaError> {
    value
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| QaError::new(format!("missing string field '{field}' in {value}")))
}

async fn run_contract_owner_privacy_suite() -> Result<(), QaError> {
    let container = std::env::var("PORTAL_DB_CONTAINER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "supabase_db_luminovia-portal".to_owned());
    let database = format!("documents_test_{}", random_uuid().replace('-', ""));
    let database_url = std::env::var("PORTAL_TEST_DATABASE_URL")
        .ok()
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .filter(|s| !s.trim().is_empty());

    let db = ContractDbGuard::new(container.clone(), database.clone(), database_url);

    let owner = random_uuid();
    let other_owner = random_uuid();
    let manager = random_uuid();
    let manager2 = random_uuid();

    let res: Result<(), QaError> = async {
        db.sql_on("postgres", &format!("create database {database}"))
            .await?;
        db.sql(
            "create schema auth;create schema extensions;create schema storage;create table storage.buckets(id text primary key,name text,public boolean,file_size_limit bigint,allowed_mime_types text[]);create table auth.users(id uuid primary key,email text,email_confirmed_at timestamptz default now(),created_at timestamptz default clock_timestamp());\n create function auth.uid() returns uuid language sql stable as $$select (nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub')::uuid$$;\n create function auth.jwt() returns jsonb language sql stable as $$select coalesce(nullif(current_setting('request.jwt.claims',true),'')::jsonb,'{}'::jsonb)$$;\n grant usage on schema auth to authenticated,anon,service_role;grant execute on all functions in schema auth to authenticated,anon,service_role;",
        )
        .await?;
        replay_fixture_history(&container, &database, None, None, None).await?;

        let user_values = [&owner, &other_owner, &manager, &manager2]
            .iter()
            .map(|id| format!("('{id}')"))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id) values {user_values};insert into public.user_roles(user_id,role) values('{owner}','lecturer'),('{other_owner}','lecturer'),('{manager}','admin'),('{manager2}','management');",
        ))
        .await?;

        let mut checks = 0_usize;

        // 1. Owner-only contract records and restricted manager registration metadata
        {
            let contract = reserve(&db, &owner, ReserveOpts::default()).await?;
            let contract_version_id = str_field(&contract, "version_id")?;
            let contract_document_id = str_field(&contract, "document_id")?;
            db.sql(&format!(
                "update public.document_versions set status='clean',sha256='{}' where id='{contract_version_id}'; update public.documents set status='clean' where id='{contract_document_id}'",
                "a".repeat(64),
            ))
            .await?;

            for (who, aal, expected) in [
                (&owner, "aal1", "1"),
                (&other_owner, "aal1", "0"),
                (&manager, "aal1", "0"),
                (&manager2, "aal1", "0"),
            ] {
                assert_eq!(
                    db.actor(
                        who,
                        &format!("select count(*) from public.documents where id='{contract_document_id}'"),
                        aal,
                    )
                    .await?,
                    expected,
                );
                assert_eq!(
                    db.actor(
                        who,
                        &format!(
                            "select count(*) from public.document_versions where id='{contract_version_id}'"
                        ),
                        aal,
                    )
                    .await?,
                    expected,
                );
            }

            assert_eq!(
                db.actor(
                    &manager,
                    &format!(
                        "select count(*) from public.contract_registration_candidates('{owner}') where version_id='{contract_version_id}'"
                    ),
                    "aal1",
                )
                .await?,
                "1",
            );

            let err = db
                .actor(
                    &other_owner,
                    &format!("select * from public.contract_registration_candidates('{owner}')"),
                    "aal1",
                )
                .await
                .expect_err("expected required error");
            assert!(
                err.message.to_ascii_lowercase().contains("required"),
                "expected /required/i, got: {err}"
            );

            let err = db
                .actor(
                    &manager,
                    &format!(
                        "select private.reserve_document_before_contract_owner('x.pdf','application/pdf',1,'personal','contract',null,null,'{}',null,'{owner}')",
                        random_uuid()
                    ),
                    "aal1",
                )
                .await
                .expect_err("expected permission denied");
            assert!(
                err.matches("permission denied"),
                "expected permission denied, got: {err}"
            );

            let legacy = random_uuid();
            let legacy_version = random_uuid();
            let client = random_uuid();
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{legacy}','{owner}','{manager2}','personal','contract','Legacy.pdf','application/pdf',1,'clean','{client}');insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values('{legacy_version}','{legacy}','{manager2}','{client}',1,'{owner}/{legacy_version}','Legacy.pdf','application/pdf',1,'clean','{}');update public.documents set current_version_id='{legacy_version}' where id='{legacy}'",
                "b".repeat(64),
            ))
            .await?;

            assert_eq!(
                db.actor(
                    &manager,
                    &format!("select count(*) from public.documents where id='{legacy}'"),
                    "aal1",
                )
                .await?,
                "0",
            );
            assert_eq!(
                db.actor(
                    &owner,
                    &format!("select count(*) from public.documents where id='{legacy}'"),
                    "aal1",
                )
                .await?,
                "1",
            );

            // A confirmed owner deletion must hide the candidate even from a
            // privileged registration query that intentionally bypasses table RLS.
            let preview_raw = db
                .actor(
                    &owner,
                    &format!("select public.deletion_preview('document','{contract_document_id}')"),
                    "aal1",
                )
                .await?;
            let preview: Value = serde_json::from_str(&preview_raw)?;
            let plan_id = str_field(&preview, "plan_id")?;
            db.actor(
                &owner,
                &format!(
                    "select public.deletion_confirm('{plan_id}','{}','DELETE')",
                    random_uuid()
                ),
                "aal1",
            )
            .await?;

            assert_eq!(
                db.actor(
                    &manager,
                    &format!(
                        "select count(*) from public.contract_registration_candidates('{owner}') where version_id='{contract_version_id}'"
                    ),
                    "aal1",
                )
                .await?,
                "0",
            );
            assert_eq!(
                db.actor(
                    &owner,
                    &format!("select private.can_access_document('{contract_document_id}')"),
                    "aal1",
                )
                .await?,
                "f",
            );
            let err = db
                .actor(
                    &manager,
                    &format!(
                        "select private.can_access_document_before_contract_owner('{contract_document_id}')"
                    ),
                    "aal1",
                )
                .await
                .expect_err("expected permission denied");
            assert!(
                err.matches("permission denied"),
                "expected permission denied, got: {err}"
            );

            let admin_upload = reserve(
                &db,
                &manager,
                ReserveOpts {
                    subject: Some(&owner),
                    name: "Fictional admin uploaded.pdf",
                    size: 512,
                    aal: "aal1",
                    ..Default::default()
                },
            )
            .await?;
            let admin_upload_ver = str_field(&admin_upload, "version_id")?;
            let admin_upload_doc = str_field(&admin_upload, "document_id")?;

            let management_upload = reserve(
                &db,
                &manager2,
                ReserveOpts {
                    subject: Some(&owner),
                    name: "Fictional management uploaded.pdf",
                    size: 768,
                    aal: "aal1",
                    ..Default::default()
                },
            )
            .await?;
            let management_upload_ver = str_field(&management_upload, "version_id")?;
            let management_upload_doc = str_field(&management_upload, "document_id")?;

            db.sql(&format!(
                "update public.document_versions set status='clean',sha256='{}' where id='{admin_upload_ver}';update public.documents set status='clean' where id='{admin_upload_doc}';update public.document_versions set status='clean',sha256='{}' where id='{management_upload_ver}';update public.documents set status='clean' where id='{management_upload_doc}'",
                "c".repeat(64),
                "d".repeat(64),
            ))
            .await?;

            assert_eq!(
                db.actor(
                    &manager,
                    &format!("select count(*) from public.documents where id='{admin_upload_doc}'"),
                    "aal1",
                )
                .await?,
                "1",
            );
            assert_eq!(
                db.actor(
                    &manager2,
                    &format!("select count(*) from public.documents where id='{admin_upload_doc}'"),
                    "aal1",
                )
                .await?,
                "0",
            );
            assert_eq!(
                db.actor(
                    &manager2,
                    &format!(
                        "select count(*) from public.documents where id='{management_upload_doc}'"
                    ),
                    "aal1",
                )
                .await?,
                "1",
            );
            assert_eq!(
                db.actor(
                    &owner,
                    &format!(
                        "select count(*) from public.document_versions where id='{admin_upload_ver}' or id='{management_upload_ver}'"
                    ),
                    "aal1",
                )
                .await?,
                "2",
            );
            assert_eq!(
                db.actor(
                    &other_owner,
                    &format!(
                        "select count(*) from public.documents where id in ('{admin_upload_doc}','{management_upload_doc}')"
                    ),
                    "aal1",
                )
                .await?,
                "0",
            );
            assert_eq!(
                db.actor(
                    &manager,
                    &format!(
                        "select count(*) from public.contract_registration_candidates('{owner}') where version_id='{admin_upload_ver}' or version_id='{management_upload_ver}'"
                    ),
                    "aal1",
                )
                .await?,
                "2",
            );

            let err = reserve(
                &db,
                &other_owner,
                ReserveOpts {
                    subject: Some(&owner),
                    aal: "aal1",
                    ..Default::default()
                },
            )
            .await
            .expect_err("expected Contract management required");
            assert!(
                err.matches("Contract management required"),
                "expected Contract management required, got: {err}"
            );

            let registered = db
                .actor(
                    &manager,
                    &format!(
                        "select public.register_executed_contract('{owner}','Fictional agreement registered by staff','{admin_upload_ver}',timestamptz '2026-01-01 00:00:00+00',null,'master',null,'{}')",
                        random_uuid()
                    ),
                    "aal1",
                )
                .await?;
            assert!(
                registered.len() == 36
                    && registered
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() || b == b'-'),
                "expected UUID string, got: {registered}"
            );

            let registered_owner = db
                .sql(&format!(
                    "select user_id from public.contracts where id='{registered}' and document_version_id='{admin_upload_ver}' and registered_by='{manager}'"
                ))
                .await?;
            assert_eq!(registered_owner, owner);

            let on_behalf_audit = db
                .sql(&format!(
                    "select count(*) from public.audit_events where actor_id='{manager}' and action='document.contract_uploaded_on_behalf' and resource_id='{admin_upload_doc}'"
                ))
                .await?;
            assert_eq!(on_behalf_audit, "1");

            checks += 1;
            println!("PASS Owner-only contract records and restricted manager registration metadata");
        }

        // 2. Personal upload requires staff activation and leaves the queue exactly once
        {
            let file = reserve(&db, &other_owner, ReserveOpts::default()).await?;
            let file_ver = str_field(&file, "version_id")?;
            let file_doc = str_field(&file, "document_id")?;
            db.sql(&format!(
                "update public.document_versions set status='clean',sha256='{}' where id='{file_ver}';update public.documents set status='clean' where id='{file_doc}'",
                "c".repeat(64),
            ))
            .await?;

            let activate = |key: &str| {
                format!(
                    "select public.register_executed_contract('{other_owner}','Reviewed agreement','{file_ver}',timestamptz '2026-01-01 00:00:00+00',null,'master',null,'{key}')"
                )
            };
            let current = format!(
                "select private.current_contract_for_interval('{other_owner}',timestamptz '2027-01-01',timestamptz '2027-01-02') is not null"
            );

            let err = db
                .actor(&other_owner, &activate(&random_uuid()), "aal1")
                .await
                .expect_err("expected permission required");
            assert!(
                err.matches("permission required"),
                "expected permission required, got: {err}"
            );
            assert_eq!(db.sql(&current).await?, "f");

            let key = random_uuid();
            let id = db.actor(&manager2, &activate(&key), "aal1").await?;
            assert_eq!(db.actor(&manager2, &activate(&key), "aal1").await?, id);
            assert_eq!(db.sql(&current).await?, "t");
            assert_eq!(
                db.actor(
                    &manager,
                    &format!(
                        "select count(*) from public.contract_registration_candidates('{other_owner}') where version_id='{file_ver}'"
                    ),
                    "aal1",
                )
                .await?,
                "0",
            );

            let err = db
                .actor(&manager, &activate(&random_uuid()), "aal1")
                .await
                .expect_err("expected clean executed-contract PDF error");
            assert!(
                err.matches("clean executed-contract PDF"),
                "expected clean executed-contract PDF, got: {err}"
            );

            checks += 1;
            println!(
                "PASS Personal upload requires staff activation and leaves the queue exactly once"
            );
        }

        println!("\n{checks} contract privacy database checks passed.");
        Ok(())
    }
    .await;

    let cleanup_res = db.cleanup().await;
    res?;
    cleanup_res?;
    Ok(())
}

#[tokio::test]
async fn db_contract_owner_privacy() {
    if !qa::require_portal_test_mode("db_contract_owner_privacy") {
        return;
    }

    run_contract_owner_privacy_suite()
        .await
        .expect("db_contract_owner_privacy failed");
}

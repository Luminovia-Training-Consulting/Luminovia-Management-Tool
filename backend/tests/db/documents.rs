//! Real disposable PostgreSQL/RLS checks for document reservation identity and quotas.
//! The separate documents-api-check exercises actual Auth, Storage and file format validation.
//!
//! Ported from `scripts/documents-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{container_sql, execute_url_sql, q, replay_fixture_history};
use crate::qa::util::{QaError, random_uuid};

struct DocumentDbGuard {
    container: String,
    database: String,
    database_url: Option<String>,
    dropped: bool,
}

impl DocumentDbGuard {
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

impl Drop for DocumentDbGuard {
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

async fn reserve(db: &DocumentDbGuard, who: &str, opts: ReserveOpts<'_>) -> Result<Value, QaError> {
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
                "select public.reserve_document({},'application/pdf',{},'personal','invoice',null,null,{},{replace_sql},{})",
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

async fn seed_ninety_mib(db: &DocumentDbGuard, subject: &str) -> Result<(), QaError> {
    for _ in 0..9 {
        let id = random_uuid();
        let version = random_uuid();
        let key = random_uuid();
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,client_id) \
             values('{id}','{subject}','{subject}','personal','material','Fixture.txt','text/plain',10485760,'{key}');\
             insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes) \
             values('{version}','{id}','{subject}','{key}',1,'{subject}/{version}','Fixture.txt','text/plain',10485760);\
             update public.documents set current_version_id='{version}' where id='{id}';"
        ))
        .await?;
    }
    Ok(())
}

async fn run_documents_db_suite() -> Result<(), QaError> {
    let container = std::env::var("PORTAL_DB_CONTAINER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "supabase_db_luminovia-portal".to_owned());
    let database = format!("documents_test_{}", random_uuid().replace('-', ""));
    let database_url = std::env::var("PORTAL_TEST_DATABASE_URL")
        .ok()
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .filter(|s| !s.trim().is_empty());

    let db = DocumentDbGuard::new(container.clone(), database.clone(), database_url);

    let owner = random_uuid();
    let other_owner = random_uuid();
    let quota_owner = random_uuid();
    let self_quota_owner = random_uuid();
    let manager = random_uuid();
    let manager2 = random_uuid();
    let large_owner = random_uuid();
    let version_owner = random_uuid();
    let global_owner1 = random_uuid();
    let global_owner2 = random_uuid();

    let res: Result<(), QaError> = async {
        db.sql_on("postgres", &format!("create database {database}"))
            .await?;
        db.sql(
            "create schema auth;create schema extensions;create schema storage;\
             create table storage.buckets(id text primary key,name text,public boolean,file_size_limit bigint,allowed_mime_types text[]);\
             create table auth.users(id uuid primary key,email text,email_confirmed_at timestamptz default now(),created_at timestamptz default clock_timestamp());\
             create function auth.uid() returns uuid language sql stable as $$select (nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub')::uuid$$;\
             create function auth.jwt() returns jsonb language sql stable as $$select coalesce(nullif(current_setting('request.jwt.claims',true),'')::jsonb,'{}'::jsonb)$$; \
             grant usage on schema auth to authenticated,anon,service_role;grant execute on all functions in schema auth to authenticated,anon,service_role;",
        )
        .await?;
        replay_fixture_history(&container, &database, None, None, None).await?;

        let user_ids = [
            &owner,
            &other_owner,
            &quota_owner,
            &self_quota_owner,
            &manager,
            &manager2,
            &large_owner,
            &version_owner,
            &global_owner1,
            &global_owner2,
        ];
        let users_sql = user_ids
            .iter()
            .map(|id| format!("('{id}')"))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id) values {users_sql};\
             insert into public.user_roles(user_id,role) values\
             ('{owner}','lecturer'),('{other_owner}','lecturer'),('{quota_owner}','lecturer'),\
             ('{self_quota_owner}','lecturer'),('{manager}','admin'),('{manager2}','management'),\
             ('{large_owner}','lecturer'),('{version_owner}','lecturer'),\
             ('{global_owner1}','lecturer'),('{global_owner2}','lecturer');",
        ))
        .await?;

        let mut checks = 0_usize;

        // 1. Capacity defaults and both Storage bucket ceilings agree; browser roles cannot view or change limits
        {
            assert_eq!(
                db.sql("select total_quota_bytes||':'||owner_quota_bytes from private.document_storage_limits")
                    .await?,
                "107374182400:10737418240"
            );
            assert_eq!(
                db.sql("select count(*) from storage.buckets where id in ('portal-clean','portal-quarantine') and not public and file_size_limit=104857600")
                    .await?,
                "2"
            );
            let err = db
                .actor(
                    &manager,
                    "select * from private.document_storage_limits",
                    "aal1",
                )
                .await
                .expect_err("manager cannot select document_storage_limits");
            assert!(err.matches("permission denied"), "{err}");

            let err = db
                .actor(
                    &manager,
                    "update private.document_storage_limits set total_quota_bytes=1",
                    "aal1",
                )
                .await
                .expect_err("manager cannot update document_storage_limits");
            assert!(err.matches("permission denied"), "{err}");

            let err = db
                .sql("set role anon;select * from private.document_storage_limits")
                .await
                .expect_err("anon cannot select document_storage_limits");
            assert!(err.matches("permission denied"), "{err}");

            checks += 1;
            println!("PASS Capacity defaults and both Storage bucket ceilings agree; browser roles cannot view or change limits");
        }

        // 2. The exact 100MiB file boundary reserves metadata without allocating bytes; larger requests are rejected
        {
            let large = reserve(
                &db,
                &large_owner,
                ReserveOpts {
                    size: 104_857_600,
                    ..Default::default()
                },
            )
            .await?;
            let large_ver = large["version_id"].as_str().expect("version_id");
            assert_eq!(
                db.sql(&format!(
                    "select size_bytes from public.document_versions where id='{large_ver}'"
                ))
                .await?,
                "104857600"
            );
            let err = reserve(
                &db,
                &large_owner,
                ReserveOpts {
                    size: 104_857_601,
                    ..Default::default()
                },
            )
            .await
            .expect_err("size > 100MiB must be rejected");
            assert!(err.matches("Invalid file metadata"), "{err}");

            checks += 1;
            println!("PASS The exact 100MiB file boundary reserves metadata without allocating bytes; larger requests are rejected");
        }

        let create_key = random_uuid();
        let replacement_key = random_uuid();
        let initial: Value;
        let replacement: Value;
        let alternate: Value;

        // 3. Creation retries return the same document/version without consuming another reservation
        {
            initial = reserve(
                &db,
                &owner,
                ReserveOpts {
                    key: Some(create_key.clone()),
                    ..Default::default()
                },
            )
            .await?;
            assert_eq!(
                reserve(
                    &db,
                    &owner,
                    ReserveOpts {
                        key: Some(create_key.clone()),
                        ..Default::default()
                    },
                )
                .await?,
                initial
            );
            let doc_id = initial["document_id"].as_str().expect("document_id");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where document_id='{doc_id}'"
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!("PASS Creation retries return the same document/version without consuming another reservation");
        }

        let initial_doc_id = initial["document_id"]
            .as_str()
            .expect("initial document_id")
            .to_owned();

        // 4. A creation retry cannot be reinterpreted as replacement even of the same document
        {
            let err = reserve(
                &db,
                &owner,
                ReserveOpts {
                    key: Some(create_key.clone()),
                    replace: Some(&initial_doc_id),
                    ..Default::default()
                },
            )
            .await
            .expect_err("creation retry cannot replace");
            assert!(err.matches("replacement target conflict"), "{err}");
            checks += 1;
            println!("PASS A creation retry cannot be reinterpreted as replacement even of the same document");
        }

        // 5. Replacement retries preserve the precise target and version
        {
            replacement = reserve(
                &db,
                &owner,
                ReserveOpts {
                    key: Some(replacement_key.clone()),
                    replace: Some(&initial_doc_id),
                    ..Default::default()
                },
            )
            .await?;
            assert_eq!(replacement["document_id"], initial["document_id"]);
            assert_ne!(replacement["version_id"], initial["version_id"]);
            assert_eq!(
                reserve(
                    &db,
                    &owner,
                    ReserveOpts {
                        key: Some(replacement_key.clone()),
                        replace: Some(&initial_doc_id),
                        ..Default::default()
                    },
                )
                .await?,
                replacement
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where document_id='{initial_doc_id}'"
                ))
                .await?,
                "2"
            );
            checks += 1;
            println!("PASS Replacement retries preserve the precise target and version");
        }

        // 6. A replacement retry rejects omitted or different document targets
        {
            alternate = reserve(&db, &owner, ReserveOpts::default()).await?;
            let err = reserve(
                &db,
                &owner,
                ReserveOpts {
                    key: Some(replacement_key.clone()),
                    ..Default::default()
                },
            )
            .await
            .expect_err("replacement retry without target must fail");
            assert!(err.matches("replacement target conflict"), "{err}");

            let alt_doc_id = alternate["document_id"]
                .as_str()
                .expect("alternate document_id");
            let err = reserve(
                &db,
                &owner,
                ReserveOpts {
                    key: Some(replacement_key.clone()),
                    replace: Some(alt_doc_id),
                    ..Default::default()
                },
            )
            .await
            .expect_err("replacement retry with wrong target must fail");
            assert!(err.matches("replacement target conflict"), "{err}");

            checks += 1;
            println!("PASS A replacement retry rejects omitted or different document targets");
        }

        // 7. Mismatched metadata and unauthorized on-behalf ownership remain denied
        {
            let err = reserve(
                &db,
                &owner,
                ReserveOpts {
                    key: Some(create_key.clone()),
                    size: 257,
                    ..Default::default()
                },
            )
            .await
            .expect_err("mismatched metadata must fail");
            assert!(err.matches("Idempotency conflict"), "{err}");

            let err = reserve(
                &db,
                &owner,
                ReserveOpts {
                    subject: Some(&other_owner),
                    ..Default::default()
                },
            )
            .await
            .expect_err("unauthorized on-behalf ownership must fail");
            assert!(
                err.matches("Current lecturer invoice upload authority required"),
                "{err}"
            );

            let delegated = reserve(
                &db,
                &manager,
                ReserveOpts {
                    subject: Some(&other_owner),
                    aal: "aal1",
                    ..Default::default()
                },
            )
            .await?;
            let delegated_doc_id = delegated["document_id"]
                .as_str()
                .expect("delegated document_id");
            assert_eq!(
                db.sql(&format!(
                    "select owner_id||':'||uploaded_by from public.documents where id='{delegated_doc_id}'"
                ))
                .await?,
                format!("{other_owner}:{manager}")
            );
            checks += 1;
            println!("PASS Mismatched metadata and unauthorized on-behalf ownership remain denied");
        }

        seed_ninety_mib(&db, &quota_owner).await?;
        seed_ninety_mib(&db, &self_quota_owner).await?;
        // Scale operator-configurable owner capacity down only inside this disposable
        // database, keeping existing race regressions meaningful without 10GiB fixtures.
        db.sql("update private.document_storage_limits set owner_quota_bytes=104857600")
            .await?;
        // A slow INSERT makes both old actor-only implementations pass the quota check
        // before either commits. The owner lock must make the losing caller recheck 100MiB.
        db.sql(
            "create function private.document_quota_race_delay() returns trigger language plpgsql set search_path='' as $$begin perform pg_catalog.pg_sleep(0.7);return new;end;$$;\
             create trigger document_quota_race_delay before insert on public.documents for each row execute function private.document_quota_race_delay();",
        )
        .await?;

        // 8. Two different permission managers serialize one owner quota: exactly one 10MiB reservation wins at 90MiB
        {
            let (r1, r2) = tokio::join!(
                reserve(
                    &db,
                    &manager,
                    ReserveOpts {
                        subject: Some(&quota_owner),
                        size: 10_485_760,
                        aal: "aal1",
                        ..Default::default()
                    }
                ),
                reserve(
                    &db,
                    &manager2,
                    ReserveOpts {
                        subject: Some(&quota_owner),
                        size: 10_485_760,
                        aal: "aal1",
                        ..Default::default()
                    }
                ),
            );
            let (ok_count, errs): (usize, Vec<QaError>) = match (r1, r2) {
                (Ok(_), Err(e)) | (Err(e), Ok(_)) => (1, vec![e]),
                (Ok(_), Ok(_)) => (2, vec![]),
                (Err(e1), Err(e2)) => (0, vec![e1, e2]),
            };
            assert_eq!(ok_count, 1, "expected 1 winner; errs={errs:?}");
            assert_eq!(errs.len(), 1);
            assert!(errs[0].matches("Upload quota reached"), "{}", errs[0]);
            assert_eq!(
                db.sql(&format!(
                    "select sum(v.size_bytes) from public.document_versions v join public.documents d on d.id=v.document_id where d.owner_id='{quota_owner}'"
                ))
                .await?,
                "104857600"
            );
            checks += 1;
            println!("PASS Two different permission managers serialize one owner quota: exactly one 10MiB reservation wins at 90MiB");
        }

        // 9. Self-upload and permission on-behalf upload share the same owner quota lock
        {
            let (r1, r2) = tokio::join!(
                reserve(
                    &db,
                    &self_quota_owner,
                    ReserveOpts {
                        size: 10_485_760,
                        ..Default::default()
                    }
                ),
                reserve(
                    &db,
                    &manager2,
                    ReserveOpts {
                        subject: Some(&self_quota_owner),
                        size: 10_485_760,
                        aal: "aal1",
                        ..Default::default()
                    }
                ),
            );
            let (ok_count, errs): (usize, Vec<QaError>) = match (r1, r2) {
                (Ok(_), Err(e)) | (Err(e), Ok(_)) => (1, vec![e]),
                (Ok(_), Ok(_)) => (2, vec![]),
                (Err(e1), Err(e2)) => (0, vec![e1, e2]),
            };
            assert_eq!(ok_count, 1, "expected 1 winner; errs={errs:?}");
            assert_eq!(errs.len(), 1);
            assert!(errs[0].matches("Upload quota reached"), "{}", errs[0]);
            assert_eq!(
                db.sql(&format!(
                    "select sum(v.size_bytes) from public.document_versions v join public.documents d on d.id=v.document_id where d.owner_id='{self_quota_owner}'"
                ))
                .await?,
                "104857600"
            );
            checks += 1;
            println!("PASS Self-upload and permission on-behalf upload share the same owner quota lock");
        }

        // 10. All immutable versions retain capacity, including failed/archived files, while precise retries consume none
        {
            db.sql("update private.document_storage_limits set owner_quota_bytes=800")
                .await?;
            let first = reserve(
                &db,
                &version_owner,
                ReserveOpts {
                    size: 400,
                    ..Default::default()
                },
            )
            .await?;
            let first_doc_id = first["document_id"].as_str().expect("first document_id");
            let key = random_uuid();
            let next = reserve(
                &db,
                &version_owner,
                ReserveOpts {
                    size: 400,
                    replace: Some(first_doc_id),
                    key: Some(key.clone()),
                    ..Default::default()
                },
            )
            .await?;
            assert_eq!(
                reserve(
                    &db,
                    &version_owner,
                    ReserveOpts {
                        size: 400,
                        replace: Some(first_doc_id),
                        key: Some(key),
                        ..Default::default()
                    },
                )
                .await?,
                next
            );
            let err = reserve(
                &db,
                &version_owner,
                ReserveOpts {
                    size: 1,
                    ..Default::default()
                },
            )
            .await
            .expect_err("quota reached after 800 bytes");
            assert!(err.matches("Upload quota reached"), "{err}");

            db.sql(&format!(
                "update public.document_versions set status='rejected' where document_id='{first_doc_id}';\
                 update public.documents set deleted_at=now() where id='{first_doc_id}'"
            ))
            .await?;
            let err = reserve(
                &db,
                &version_owner,
                ReserveOpts {
                    size: 1,
                    ..Default::default()
                },
            )
            .await
            .expect_err("rejected/deleted still counts toward quota");
            assert!(err.matches("Upload quota reached"), "{err}");

            assert_eq!(
                db.sql(&format!(
                    "select sum(size_bytes) from public.document_versions where document_id='{first_doc_id}'"
                ))
                .await?,
                "800"
            );
            db.sql("update private.document_storage_limits set owner_quota_bytes=104857600")
                .await?;
            checks += 1;
            println!("PASS All immutable versions retain capacity, including failed/archived files, while precise retries consume none");
        }

        // 11. Ordinary scan promotion atomically records the exact leased version and audit
        {
            let as_service = |statement: String| {
                let db = &db;
                async move {
                    db.sql(&format!("begin; set local role service_role; {statement}; commit;"))
                        .await
                }
            };
            let reserve_material = |replacement: Option<String>| {
                let db = &db;
                let other_owner = other_owner.clone();
                async move {
                    let repl_sql = match replacement {
                        Some(r) => q(&r),
                        None => "null".to_owned(),
                    };
                    let raw = db
                        .actor(
                            &other_owner,
                            &format!(
                                "select public.reserve_document('Fictional.txt','text/plain',100,'personal','material',null,null,'{}',{repl_sql})",
                                random_uuid()
                            ),
                            "aal1",
                        )
                        .await?;
                    Ok::<Value, QaError>(serde_json::from_str(&raw)?)
                }
            };

            let original = reserve_material(None).await?;
            let document = original["document_id"]
                .as_str()
                .expect("original document_id")
                .to_owned();
            let orig_version_id = original["version_id"]
                .as_str()
                .expect("original version_id")
                .to_owned();

            let acquire = |version: &str| {
                as_service(format!(
                    "select public.deletion_upload_begin('{document}','{version}')"
                ))
            };
            let mark_scanning = |version: &str, lease: &str| {
                format!("select public.start_document_upload_scan('{document}','{version}','{lease}')")
            };
            let hash = "a".repeat(64);
            let scanner = "Luminovia file format validation v1";
            let finish = |version: &str, lease: &str, receipt: &str| {
                format!(
                    "select public.complete_document_upload('{document}','{version}','{lease}','{hash}',{})",
                    q(receipt)
                )
            };
            let fail = |version: &str,
                        lease: &str,
                        outcome: &str,
                        digest: Option<&str>,
                        receipt: Option<&str>| {
                let digest_sql = digest.map(q).unwrap_or_else(|| "null".to_owned());
                let receipt_sql = receipt.map(q).unwrap_or_else(|| "null".to_owned());
                format!(
                    "select public.record_document_upload_scan_failure('{document}','{version}','{lease}',{},{digest_sql},{receipt_sql})",
                    q(outcome)
                )
            };

            let old_lease = acquire(&orig_version_id).await?;
            as_service(mark_scanning(&orig_version_id, &old_lease)).await?;

            let current_val = reserve_material(Some(document.clone())).await?;
            let current = current_val["version_id"]
                .as_str()
                .expect("current version_id")
                .to_owned();
            let lease = acquire(&current).await?;
            as_service(mark_scanning(&current, &lease)).await?;

            let err = as_service(finish(&orig_version_id, &old_lease, scanner))
                .await
                .expect_err("stale version finish must fail");
            assert!(err.matches("Upload version is no longer current"), "{err}");

            let err = as_service(finish(&current, &old_lease, scanner))
                .await
                .expect_err("wrong lease finish must fail");
            assert!(err.matches("insufficient_privilege"), "{err}");

            let err = db
                .actor(&other_owner, &finish(&current, &lease, scanner), "aal1")
                .await
                .expect_err("actor cannot finish scan");
            assert!(err.matches("permission denied"), "{err}");

            let err = as_service(finish(
                &current,
                &lease,
                "Academy file validation v1 (no malware scan)",
            ))
            .await
            .expect_err("invalid scanner receipt must fail");
            assert!(
                err.matches("22023") || err.matches("invalid_parameter_value"),
                "{err}"
            );

            // Fail after both metadata writes. The whole verdict must roll back
            // while the exact same lease remains available for a clean retry.
            let status_sql = format!(
                "\n                select concat_ws(':', document.status, version.status, coalesce(version.sha256,'-'), coalesce(version.scanner_version,'-'))\n                from public.documents document join public.document_versions version on version.id=document.current_version_id\n                where document.id='{document}'"
            );
            let audit_sql = format!(
                "select actor_id from public.audit_events where resource_id='{document}' and action='document.format_validated'"
            );

            let err = db
                .actor(
                    &other_owner,
                    &fail(&current, &lease, "scan_error", None, None),
                    "aal1",
                )
                .await
                .expect_err("actor cannot record scan failure");
            assert!(err.matches("permission denied"), "{err}");

            let err = as_service(fail(&current, &old_lease, "scan_error", None, None))
                .await
                .expect_err("old lease cannot record scan failure");
            assert!(err.matches("insufficient_privilege"), "{err}");

            let err = as_service(fail(&orig_version_id, &old_lease, "scan_error", None, None))
                .await
                .expect_err("old version cannot record scan failure");
            assert!(err.matches("Upload version is no longer current"), "{err}");

            let err = as_service(fail(
                &current,
                &lease,
                "rejected",
                Some(&hash),
                Some(scanner),
            ))
            .await
            .expect_err("rejected without malware finding must fail");
            assert!(
                err.matches("22023") || err.matches("invalid_parameter_value"),
                "{err}"
            );

            as_service(fail(&current, &lease, "scan_error", None, None)).await?;
            as_service(fail(&current, &lease, "scan_error", None, None)).await?;
            assert_eq!(db.sql(&status_sql).await?, "scan_error:scan_error:-:-");
            as_service(format!("select public.deletion_upload_end('{lease}')")).await?;

            let retry_lease = acquire(&current).await?;
            as_service(mark_scanning(&current, &retry_lease)).await?;
            db.sql(&format!(
                "create function private.fixture_reject_scan_audit() returns trigger language plpgsql as $$\n\
                 begin\n\
                     if new.resource_id = '{document}' and new.action = 'document.format_validated' then\n\
                         raise exception 'Fictional audit failure';\n\
                     end if;\n\
                     return new;\n\
                 end;\n\
                 $$;\n\
                 create trigger fixture_reject_scan_audit before insert on public.audit_events\n\
                     for each row execute function private.fixture_reject_scan_audit();"
            ))
            .await?;

            let err = as_service(finish(&current, &retry_lease, scanner))
                .await
                .expect_err("audit trigger must roll back complete_document_upload");
            assert!(err.matches("Fictional audit failure"), "{err}");
            assert_eq!(db.sql(&status_sql).await?, "scanning:scanning:-:-");
            assert_eq!(db.sql(&audit_sql).await?, "");

            db.sql("drop trigger fixture_reject_scan_audit on public.audit_events")
                .await?;
            as_service(finish(&current, &retry_lease, scanner)).await?;
            as_service(finish(&current, &retry_lease, scanner)).await?;
            assert_eq!(db.sql(&status_sql).await?, format!("clean:clean:{hash}:{scanner}"));
            assert_eq!(db.sql(&audit_sql).await?, other_owner);
            as_service(format!("select public.deletion_upload_end('{retry_lease}')")).await?;

            let delayed = acquire(&current).await?;
            let err = as_service(mark_scanning(&current, &delayed))
                .await
                .expect_err("cannot mark clean version scanning");
            assert!(err.matches("Upload scan state changed"), "{err}");
            let err = as_service(mark_scanning(&orig_version_id, &old_lease))
                .await
                .expect_err("cannot mark old version scanning");
            assert!(err.matches("Upload version is no longer current"), "{err}");
            let err = db
                .actor(&other_owner, &mark_scanning(&current, &delayed), "aal1")
                .await
                .expect_err("actor cannot mark scanning");
            assert!(err.matches("permission denied"), "{err}");
            assert_eq!(db.sql(&status_sql).await?, format!("clean:clean:{hash}:{scanner}"));
            as_service(format!("select public.deletion_upload_end('{delayed}')")).await?;
            assert_eq!(
                db.sql(&format!(
                    "select status from public.document_versions where id='{orig_version_id}'"
                ))
                .await?,
                "scanning"
            );

            let rejected = reserve_material(Some(document.clone())).await?;
            let rejected_ver = rejected["version_id"]
                .as_str()
                .expect("rejected version_id");
            let rejection_lease = acquire(rejected_ver).await?;
            as_service(mark_scanning(rejected_ver, &rejection_lease)).await?;
            let finding = "ClamAV 1.4.3/12345/Sun Dec  6 10:00:00 2026";
            as_service(fail(
                rejected_ver,
                &rejection_lease,
                "rejected",
                Some(&hash),
                Some(finding),
            ))
            .await?;
            as_service(fail(
                rejected_ver,
                &rejection_lease,
                "rejected",
                Some(&hash),
                Some(finding),
            ))
            .await?;
            assert_eq!(
                db.sql(&status_sql).await?,
                format!("rejected:rejected:{hash}:{finding}")
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where resource_id='{document}' and action='document.scan_rejected'"
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select status from public.document_versions where id='{current}'"
                ))
                .await?,
                "clean"
            );
            let err = as_service(finish(rejected_ver, &rejection_lease, finding))
                .await
                .expect_err("cannot complete rejected upload");
            assert!(err.matches("Upload scan state changed"), "{err}");
            as_service(format!(
                "select public.deletion_upload_end('{rejection_lease}'); select public.deletion_upload_end('{retry_lease}'); select public.deletion_upload_end('{old_lease}')"
            ))
            .await?;

            checks += 1;
            println!("PASS Ordinary scan promotion atomically records the exact leased version and audit");
        }

        // 12. Different owners cannot race beyond shared capacity, and the winning retry remains idempotent at full capacity
        {
            let before: i64 = db
                .sql("select coalesce(sum(size_bytes),0) from public.document_versions")
                .await?
                .parse()
                .map_err(|e| QaError::new(format!("parse before sum: {e}")))?;
            db.sql(&format!(
                "update private.document_storage_limits set total_quota_bytes={}",
                before + 256
            ))
            .await?;
            let reqs = [
                (global_owner1.clone(), random_uuid()),
                (global_owner2.clone(), random_uuid()),
            ];
            let (r1, r2) = tokio::join!(
                reserve(
                    &db,
                    &reqs[0].0,
                    ReserveOpts {
                        key: Some(reqs[0].1.clone()),
                        size: 256,
                        ..Default::default()
                    }
                ),
                reserve(
                    &db,
                    &reqs[1].0,
                    ReserveOpts {
                        key: Some(reqs[1].1.clone()),
                        size: 256,
                        ..Default::default()
                    }
                ),
            );
            let (winner_idx, winner_val, loser_err) = match (r1, r2) {
                (Ok(v), Err(e)) => (0_usize, v, e),
                (Err(e), Ok(v)) => (1_usize, v, e),
                (Ok(_), Ok(_)) => {
                    return Err(QaError::new("expected only 1 global quota winner"));
                }
                (Err(e1), Err(e2)) => {
                    return Err(QaError::new(format!(
                        "expected 1 global quota winner, got two errors: {e1}; {e2}"
                    )));
                }
            };
            assert!(
                loser_err.matches("Global upload quota reached"),
                "{loser_err}"
            );
            assert_eq!(
                reserve(
                    &db,
                    &reqs[winner_idx].0,
                    ReserveOpts {
                        key: Some(reqs[winner_idx].1.clone()),
                        size: 256,
                        ..Default::default()
                    }
                )
                .await?,
                winner_val
            );
            let after: i64 = db
                .sql("select sum(size_bytes) from public.document_versions")
                .await?
                .parse()
                .map_err(|e| QaError::new(format!("parse after sum: {e}")))?;
            assert_eq!(after, before + 256);

            checks += 1;
            println!("PASS Different owners cannot race beyond shared capacity, and the winning retry remains idempotent at full capacity");
        }

        // 13. File details read current authorized metadata and never expose private versions to other actors
        {
            let id = random_uuid();
            let version = random_uuid();
            let key = random_uuid();
            db.sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,client_id) \
                 values('{id}','{owner}','{owner}','personal','material','Details.pdf','application/pdf',1234,'{key}');\
                 insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes) \
                 values('{version}','{id}','{owner}','{key}',2,'{owner}/{version}','Details.pdf','application/pdf',1234);\
                 update public.documents set current_version_id='{version}' where id='{id}';"
            ))
            .await?;
            let detail = format!(
                "select original_name||':'||mime_type||':'||size_bytes from public.documents where id='{id}'"
            );
            let current = format!(
                "select version from public.document_versions where document_id='{id}' and id='{version}'"
            );
            assert_eq!(
                db.actor(&owner, &detail, "aal1").await?,
                "Details.pdf:application/pdf:1234"
            );
            assert_eq!(db.actor(&owner, &current, "aal1").await?, "2");
            for other in [&other_owner, &manager] {
                assert_eq!(db.actor(other, &detail, "aal2").await?, "");
                assert_eq!(db.actor(other, &current, "aal2").await?, "");
            }
            db.sql(&format!("update public.profiles set active=false where id='{owner}'"))
                .await?;
            assert_eq!(db.actor(&owner, &detail, "aal1").await?, "");
            assert_eq!(db.actor(&owner, &current, "aal1").await?, "");
            db.sql(&format!("update public.profiles set active=true where id='{owner}'"))
                .await?;

            checks += 1;
            println!("PASS File details read current authorized metadata and never expose private versions to other actors");
        }

        // 14. Document metadata/version writes stay RPC-only and suspended actors cannot retry
        {
            let err = db
                .actor(
                    &owner,
                    &format!("update public.documents set status='clean' where id='{initial_doc_id}'"),
                    "aal1",
                )
                .await
                .expect_err("direct documents update must fail");
            assert!(err.matches("permission denied"), "{err}");

            assert_eq!(
                db.actor(
                    &other_owner,
                    &format!("select count(*) from public.documents where id='{initial_doc_id}'"),
                    "aal1",
                )
                .await?,
                "0"
            );
            db.sql(&format!("update public.profiles set active=false where id='{owner}'"))
                .await?;
            let err = reserve(
                &db,
                &owner,
                ReserveOpts {
                    key: Some(create_key),
                    ..Default::default()
                },
            )
            .await
            .expect_err("suspended actor retry must fail");
            assert!(err.matches("insufficient_privilege"), "{err}");

            checks += 1;
            println!("PASS Document metadata/version writes stay RPC-only and suspended actors cannot retry");
        }

        println!(
            "\n{checks} document PostgreSQL checks passed (retry target identity and real concurrent owner quotas)."
        );
        Ok(())
    }
    .await;

    let cleanup_res = db.cleanup().await;
    res?;
    cleanup_res?;
    Ok(())
}

#[test]
fn db_documents() {
    if !qa::require_portal_test_mode("db_documents") {
        return;
    }

    const STACK_SIZE: usize = 16 * 1024 * 1024;
    let handle = std::thread::Builder::new()
        .name("db_documents".to_owned())
        .stack_size(STACK_SIZE)
        .spawn(|| {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("failed to build tokio runtime for db_documents");
            rt.block_on(async {
                run_documents_db_suite().await.expect("db_documents failed");
            });
        })
        .expect("failed to spawn db_documents thread");

    if let Err(payload) = handle.join() {
        std::panic::resume_unwind(payload);
    }
}

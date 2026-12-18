//! Upgrade the actual predecessor schema and exercise company PDF access, scan
//! completion and reviewed retention in a disposable database in the CI cluster.
//! The test harness emulates JWT claims; it does not exercise Edge or Storage.
//!
//! Ported from `scripts/organisation-contracts-db-tests.mjs`.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{random_uuid, read_migration_text};

const MIGRATION: &str = "20261125150001_private_organisation_contracts.sql";
const PREDECESSOR: &str = "20261125150000";

fn quoted_id() -> String {
    q(&random_uuid())
}

fn parse_json(value: &str) -> Result<Value, QaError> {
    if value.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(value)?)
    }
}

fn assert_sql_state(err: &QaError, code: &str) {
    assert!(
        err.sqlstate.as_deref() == Some(code) || err.matches(code),
        "expected SQLSTATE {code}, got: {err}"
    );
}

fn reservation_ids(reservation: &Value) -> Result<(String, String), QaError> {
    let doc = reservation["document_id"]
        .as_str()
        .ok_or_else(|| QaError::new("reservation missing document_id"))?;
    let ver = reservation["version_id"]
        .as_str()
        .ok_or_else(|| QaError::new("reservation missing version_id"))?;
    Ok((q(doc), q(ver)))
}

async fn read(db: &TestDatabase, who: &str, call_expr: &str) -> Result<Value, QaError> {
    let raw = db.actor(who, &format!("select {call_expr}")).await?;
    parse_json(&raw)
}

async fn service(db: &TestDatabase, query: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin; set local role service_role; {query}; commit;"
    ))
    .await
}

async fn begin_lease(db: &TestDatabase, doc: &str, ver: &str) -> Result<String, QaError> {
    let raw = service(
        db,
        &format!("select public.deletion_upload_begin({doc},{ver})"),
    )
    .await?;
    Ok(q(&raw))
}

async fn end_lease(db: &TestDatabase, lease: &str) -> Result<(), QaError> {
    service(db, &format!("select public.deletion_upload_end({lease})")).await?;
    Ok(())
}

async fn scanning(db: &TestDatabase, doc: &str, ver: &str) -> Result<(), QaError> {
    service(
        db,
        &format!(
            "update public.document_versions set status='scanning' where id={ver};\n\
             update public.documents set status='scanning' where id={doc}"
        ),
    )
    .await?;
    Ok(())
}

fn complete_expr(doc: &str, ver: &str, lease: &str, hash: &str, scanner: &str) -> String {
    format!(
        "public.complete_document_upload({doc},{ver},{lease},{},{})",
        q(hash),
        q(scanner)
    )
}

async fn promote(
    db: &TestDatabase,
    doc: &str,
    ver: &str,
    digest: &str,
    scanner: &str,
) -> Result<(), QaError> {
    let lease = begin_lease(db, doc, ver).await?;
    scanning(db, doc, ver).await?;
    service(
        db,
        &format!(
            "select {}",
            complete_expr(doc, ver, &lease, digest, scanner)
        ),
    )
    .await?;
    end_lease(db, &lease).await?;
    Ok(())
}

#[tokio::test]
async fn db_organisation_contracts() {
    if !qa::require_portal_test_mode("db_organisation_contracts") {
        return;
    }

    // The runtime runner uses an 8-digit hex project ID and PR SQL uses 32.
    // Refuse the shared development cluster instead of using the helper's default.
    let container = std::env::var("PORTAL_DB_CONTAINER").unwrap_or_default();
    let container_ok = container
        .strip_prefix("supabase_db_luminovia-portal-test-")
        .is_some_and(|hex| {
            (hex.len() == 8 || hex.len() == 32)
                && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
    assert!(
        container_ok,
        "Use the canonical runtime or PR SQL test container."
    );

    with_test_database(
        "org_contracts",
        TestDatabaseOptions::migrations_through(PREDECESSOR),
        |db| async move {
            let company = quoted_id();
            let other_company = quoted_id();
            let cleanup_company = quoted_id();
            let abandoned_company = quoted_id();
            let manager = random_uuid();
            let admin = random_uuid();
            let inactive = random_uuid();
            let client = random_uuid();
            let org_only = random_uuid();
            let contract_only = random_uuid();
            let uploader = random_uuid();
            let page_actors: Vec<String> = (0..4).map(|_| random_uuid()).collect();

            let mut roles: Vec<(&str, &str)> = vec![
                (&manager, "management"),
                (&admin, "admin"),
                (&inactive, "management"),
                (&client, "client"),
                (&org_only, "lecturer"),
                (&contract_only, "senior_lecturer"),
                (&uploader, "management"),
            ];
            for who in &page_actors {
                roles.push((who.as_str(), "management"));
            }

            let user_values = roles
                .iter()
                .map(|(who, _)| {
                    format!("({},{},now())", q(who), q(&format!("{who}@example.invalid")))
                })
                .collect::<Vec<_>>()
                .join(",");
            let role_values = roles
                .iter()
                .map(|(who, role)| format!("({},{})", q(who), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values\n\
                   {user_values};\n\
                 insert into public.user_roles(user_id,role) values {role_values} on conflict do nothing;\n\
                 update public.profiles set active=false where id={};\n\
                 insert into public.organisations(id,name) values\n\
                   ({company},'Fictional Amber Company'),({other_company},'Fictional Birch Company'),\n\
                   ({cleanup_company},'Fictional Cedar Company'),({abandoned_company},'Fictional Dune Company');\n\
                 insert into public.client_organisation_memberships(user_id,organisation_id) values({},{company});\n\
                 insert into public.role_permissions(role,permission) values ('lecturer','organisations.manage'),\n\
                   ('senior_lecturer','contracts.manage'),('client','organisations.manage'),('client','contracts.manage') on conflict do nothing;",
                q(&inactive),
                q(&client),
            ))
            .await?;

            // This suite starts from the actual pre-contract predecessor and must
            // keep a historical scanner receipt for its upload compatibility gate.
            let digest = "a".repeat(64);
            let wrong_digest = "b".repeat(64);
            let scanner = "ClamAV Fictional Test";
            let request = quoted_id();
            let filename = "Fictional Amber Contract.pdf";

            let reserve = |org: &str, key: &str, hash: &str, file: &str, size: &str| {
                format!(
                    "public.reserve_organisation_contract({org},{},{size},{key},{})",
                    q(file),
                    q(hash)
                )
            };
            let generic = |key: &str, kind: &str, replace: &str| {
                format!(
                    "public.reserve_document({},'application/pdf',120,'personal',{},null,null,{key},{replace})",
                    q(filename),
                    q(kind)
                )
            };
            let list = |who: &str, org: &str, cursor: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let expr = format!("public.organisation_contracts({org}{cursor})");
                async move { read(&db, &who, &expr).await }
            };
            let status_expr = |org: &str, doc: &str, ver: &str| {
                format!("public.organisation_contract_upload_status({org},{doc},{ver})")
            };
            let download_expr = |org: &str, doc: &str| {
                format!("public.organisation_contract_download({org},{doc})")
            };

            // Seed an ordinary personal contract before applying the new migration.
            let legacy_request = quoted_id();
            let legacy = read(&db, &manager, &generic(&legacy_request, "contract", "null")).await?;
            let err = read(
                &db,
                &manager,
                &reserve(&company, &request, &digest, filename, "120"),
            )
            .await
            .expect_err("expected 42883 before migration");
            assert_sql_state(&err, "42883");

            db.sql(read_migration_text(MIGRATION)?).await?;
            let (legacy_doc, legacy_ver) = reservation_ids(&legacy)?;
            promote(&db, &legacy_doc, &legacy_ver, &digest, scanner).await?;
            assert_eq!(
                db.actor(
                    &manager,
                    &format!("select private.can_access_document({legacy_doc})")
                )
                .await?,
                "t"
            );
            assert_eq!(
                read(&db, &admin, &download_expr(&company, &legacy_doc)).await?,
                Value::Null
            );

            // Concurrent exact retries share the underlying allocator's keys.
            let reserve_default = reserve(&company, &request, &digest, filename, "120");
            let (created, replay) = tokio::try_join!(
                read(&db, &manager, &reserve_default),
                read(&db, &manager, &reserve_default)
            )?;
            assert_eq!(created, replay);
            let (doc, ver) = reservation_ids(&created)?;
            assert_eq!(created["status"], json!("quarantined"));
            let created_doc_id = created["document_id"]
                .as_str()
                .ok_or_else(|| QaError::new("created missing document_id"))?;
            let created_ver_id = created["version_id"]
                .as_str()
                .ok_or_else(|| QaError::new("created missing version_id"))?;
            assert_eq!(
                created["object_path"],
                json!(format!("{manager}/{created_doc_id}/{created_ver_id}"))
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where uploaded_by={} and client_id={request}",
                    q(&manager)
                ))
                .await?,
                "1"
            );

            // The shared allocator still charges company PDFs to the uploader.
            // At the exact owner limit, retries are free but new files are refused.
            let owner_limit = db
                .sql("select owner_quota_bytes from private.document_storage_limits")
                .await?;
            db.sql(&format!(
                "update private.document_storage_limits set owner_quota_bytes=(\n\
                   select sum(v.size_bytes) from public.document_versions v join public.documents d on d.id=v.document_id\n\
                   where d.owner_id={}\n\
                 )",
                q(&manager)
            ))
            .await?;
            let quota_request = quoted_id();
            let err = read(
                &db,
                &manager,
                &reserve(&company, &quota_request, &digest, filename, "120"),
            )
            .await
            .expect_err("expected 54000");
            assert_sql_state(&err, "54000");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where client_id={quota_request}"
                ))
                .await?,
                "0"
            );
            assert_eq!(read(&db, &manager, &reserve_default).await?, created);
            db.sql(&format!(
                "update private.document_storage_limits set owner_quota_bytes={}",
                q(&owner_limit)
            ))
            .await?;

            let empty = json!({ "items": [], "has_more": false });
            for who in [&manager, &admin] {
                let pending = read(&db, who, &status_expr(&company, &doc, &ver)).await?;
                assert_eq!(pending["document"]["id"], created["document_id"]);
                assert_eq!(pending["document"]["kind"], json!("organisation_contract"));
                assert_eq!(
                    pending["document"]["current_version_id"],
                    created["version_id"]
                );
                assert_eq!(pending["document"]["status"], json!("quarantined"));
                assert_eq!(pending["sha256"], Value::Null);
                assert_eq!(list(who, &company, "").await?, empty);
                assert_eq!(read(&db, who, &download_expr(&company, &doc)).await?, Value::Null);
            }
            assert_eq!(
                read(&db, &admin, &status_expr(&other_company, &doc, &ver)).await?,
                Value::Null
            );
            assert_eq!(
                read(&db, &admin, &status_expr(&company, &doc, &legacy_ver)).await?,
                Value::Null
            );

            for conflict in [
                reserve(&other_company, &request, &digest, filename, "120"),
                reserve(&company, &request, &wrong_digest, filename, "120"),
                reserve(&company, &request, &digest, "Different.pdf", "120"),
                reserve(&company, &request, &digest, filename, "121"),
                reserve(&company, &legacy_request, &digest, filename, "120"),
            ] {
                let err = read(&db, &manager, &conflict)
                    .await
                    .expect_err("expected PT409");
                assert_sql_state(&err, "PT409");
            }

            let err = read(
                &db,
                &manager,
                &reserve(&company, &quoted_id(), &digest, filename, "null"),
            )
            .await
            .expect_err("expected 22023");
            assert_sql_state(&err, "22023");
            let err = list(&manager, &company, ",now(),null")
                .await
                .expect_err("expected 22023");
            assert_sql_state(&err, "22023");
            let err = read(
                &db,
                &manager,
                &reserve(&quoted_id(), &quoted_id(), &digest, filename, "120"),
            )
            .await
            .expect_err("expected 42501");
            assert_sql_state(&err, "42501");

            let unknown_actor = random_uuid();
            for who in [
                org_only.as_str(),
                contract_only.as_str(),
                client.as_str(),
                inactive.as_str(),
                unknown_actor.as_str(),
            ] {
                for call_expr in [
                    reserve_default.as_str(),
                    &status_expr(&company, &doc, &ver),
                    &download_expr(&company, &doc),
                    &format!("public.organisation_contracts({company})"),
                ] {
                    let err = read(&db, who, call_expr)
                        .await
                        .expect_err("expected 42501");
                    assert_sql_state(&err, "42501");
                }
            }
            for role in ["anon", "service_role"] {
                let err = db
                    .sql(&format!(
                        "set role {role}; select public.organisation_contracts({company})"
                    ))
                    .await
                    .expect_err("expected 42501");
                assert_sql_state(&err, "42501");
            }

            // The actual Edge contract uses the ordinary service-only lease and
            // completion RPCs; wrong leases, versions and digests cannot publish.
            let err = read(
                &db,
                &manager,
                &format!("public.deletion_upload_begin({doc},{ver})"),
            )
            .await
            .expect_err("expected 42501");
            assert_sql_state(&err, "42501");

            let lease = begin_lease(&db, &doc, &ver).await?;
            scanning(&db, &doc, &ver).await?;
            let err = db
                .actor(
                    &manager,
                    &format!(
                        "select {}",
                        complete_expr(&doc, &ver, &lease, &digest, scanner)
                    ),
                )
                .await
                .expect_err("expected 42501");
            assert_sql_state(&err, "42501");
            let err = service(
                &db,
                &format!(
                    "select {}",
                    complete_expr(&doc, &ver, &quoted_id(), &digest, scanner)
                ),
            )
            .await
            .expect_err("expected 42501");
            assert_sql_state(&err, "42501");
            let err = service(
                &db,
                &format!(
                    "select {}",
                    complete_expr(&doc, &legacy_ver, &lease, &digest, scanner)
                ),
            )
            .await
            .expect_err("expected 42501");
            assert_sql_state(&err, "42501");
            let err = service(
                &db,
                &format!(
                    "select {}",
                    complete_expr(&doc, &ver, &lease, &wrong_digest, scanner)
                ),
            )
            .await
            .expect_err("expected PT409");
            assert_sql_state(&err, "PT409");
            assert_eq!(list(&admin, &company, "").await?, empty);

            let complete_ok = complete_expr(&doc, &ver, &lease, &digest, scanner);
            service(&db, &format!("select {complete_ok}; select {complete_ok}")).await?;
            end_lease(&db, &lease).await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where resource_id={doc} and action='document.scan_clean'"
                ))
                .await?,
                "1"
            );

            let mut expected_clean = created.clone();
            if let Some(obj) = expected_clean.as_object_mut() {
                obj.insert("status".to_owned(), json!("clean"));
            }
            assert_eq!(
                read(&db, &manager, &reserve_default).await?,
                expected_clean
            );

            let selected = json!({
                "document_id": created["document_id"],
                "version_id": created["version_id"],
                "sha256": digest,
                "file_name": filename,
            });
            for who in [&manager, &admin] {
                assert_eq!(
                    read(&db, who, &download_expr(&company, &doc)).await?,
                    selected
                );
                assert_eq!(
                    read(&db, who, &status_expr(&company, &doc, &ver)).await?["sha256"],
                    json!(digest)
                );
                assert_eq!(
                    read(&db, who, &download_expr(&other_company, &doc)).await?,
                    Value::Null
                );
                assert_eq!(list(who, &other_company, "").await?, empty);
                assert_eq!(
                    db.actor(who, &format!("select count(*) from public.documents where id={doc}"))
                        .await?,
                    "0"
                );
                assert_eq!(
                    db.actor(
                        who,
                        &format!("select count(*) from public.document_versions where id={ver}")
                    )
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.actor(who, &format!("select private.can_access_document({doc})"))
                        .await?,
                    "f"
                );
                let search = read(&db, who, "public.unified_search('Fictional Amber','files')").await?;
                assert!(
                    !search["items"]
                        .as_array()
                        .ok_or_else(|| QaError::new("search items must be array"))?
                        .iter()
                        .any(|item| item["id"] == created["document_id"])
                );
                let deletion =
                    read(&db, who, "public.deletion_resources('document','Fictional Amber')").await?;
                assert!(
                    !deletion["items"]
                        .as_array()
                        .ok_or_else(|| QaError::new("deletion items must be array"))?
                        .iter()
                        .any(|item| item["id"] == created["document_id"])
                );
            }

            for mutation in [
                generic(&quoted_id(), "organisation_contract", "null"),
                generic(&quoted_id(), "contract", &doc),
                format!("public.rename_document({doc},'Renamed.pdf')"),
                format!("public.rename_document({doc},'Deleted.pdf',true)"),
            ] {
                let err = db
                    .actor(&manager, &format!("select {mutation}"))
                    .await
                    .expect_err("expected 42501");
                assert_sql_state(&err, "42501");
            }
            let err = service(
                &db,
                &format!("update public.documents set original_name='Changed.pdf' where id={doc}"),
            )
            .await
            .expect_err("expected 23503");
            assert_sql_state(&err, "23503");
            let err = service(
                &db,
                &format!(
                    "update public.document_versions set sha256={} where id={ver}",
                    q(&wrong_digest)
                ),
            )
            .await
            .expect_err("expected 23503");
            assert_sql_state(&err, "23503");
            let err = db
                .sql(&format!(
                    "delete from private.organisation_contract_files where document_id={doc}"
                ))
                .await
                .expect_err("expected 23503");
            assert_sql_state(&err, "23503");
            let err = db
                .sql(&format!("delete from public.organisations where id={company}"))
                .await
                .expect_err("expected 23503");
            assert_sql_state(&err, "23503");

            let quoted_manager = q(&manager);
            for (kind, target) in [
                ("organisation", company.as_str()),
                ("account", quoted_manager.as_str()),
            ] {
                let plan = read(
                    &db,
                    &admin,
                    &format!("public.deletion_preview({},{target})", q(kind)),
                )
                .await?;
                assert_eq!(plan["can_confirm"], json!(false));
                assert!(
                    plan["blockers"]
                        .as_array()
                        .ok_or_else(|| QaError::new("blockers must be array"))?
                        .iter()
                        .any(|blocker| blocker["kind"] == "private.organisation_contract_files")
                );
            }
            println!("PASS predecessor upgrade, caller rights, retry conflicts, exact service promotion and retained history");

            // Scanner authority does not preserve the uploader's former rights.
            let revoked = read(
                &db,
                &manager,
                &reserve(&other_company, &quoted_id(), &digest, filename, "120"),
            )
            .await?;
            let (revoked_doc, revoked_ver) = reservation_ids(&revoked)?;
            let revoked_lease = begin_lease(&db, &revoked_doc, &revoked_ver).await?;
            scanning(&db, &revoked_doc, &revoked_ver).await?;
            db.sql(&format!(
                "delete from public.user_roles where user_id={} and role='management'",
                q(&manager)
            ))
            .await?;
            let err = read(
                &db,
                &manager,
                &status_expr(&other_company, &revoked_doc, &revoked_ver),
            )
            .await
            .expect_err("expected 42501");
            assert_sql_state(&err, "42501");
            let err = service(
                &db,
                &format!(
                    "select {}",
                    complete_expr(&revoked_doc, &revoked_ver, &revoked_lease, &digest, scanner)
                ),
            )
            .await
            .expect_err("expected 42501");
            assert_sql_state(&err, "42501");
            assert_eq!(
                read(
                    &db,
                    &admin,
                    &status_expr(&other_company, &revoked_doc, &revoked_ver)
                )
                .await?["document"]["status"],
                json!("scanning")
            );
            assert_eq!(list(&admin, &other_company, "").await?, empty);
            db.sql(&format!(
                "insert into public.user_roles(user_id,role) values ({},'management')",
                q(&manager)
            ))
            .await?;
            service(
                &db,
                &format!(
                    "select {}",
                    complete_expr(&revoked_doc, &revoked_ver, &revoked_lease, &digest, scanner)
                ),
            )
            .await?;
            end_lease(&db, &revoked_lease).await?;
            assert_eq!(
                read(&db, &admin, &download_expr(&other_company, &revoked_doc)).await?["sha256"],
                json!(digest)
            );
            println!("PASS current uploader rights required at file-validation completion");

            // Produce more than one page using actual scanner RPCs. Each actor's
            // reservations share one statement timestamp, exercising tied cursors.
            for who in &page_actors {
                let batch = (0..8)
                    .map(|i| {
                        format!(
                            "select {}",
                            reserve(
                                &company,
                                &quoted_id(),
                                &digest,
                                &format!("Fictional Batch {i}.pdf"),
                                "120"
                            )
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(";");
                let raw = db.actor(who, &batch).await?;
                let files: Vec<Value> = raw
                    .split('\n')
                    .map(parse_json)
                    .collect::<Result<Vec<_>, _>>()?;
                for file in &files {
                    let (f_doc, f_ver) = reservation_ids(file)?;
                    promote(&db, &f_doc, &f_ver, &digest, scanner).await?;
                }
            }
            let page = list(&admin, &company, "").await?;
            let page_items = page["items"]
                .as_array()
                .ok_or_else(|| QaError::new("page items must be array"))?;
            assert_eq!(page_items.len(), 30);
            assert_eq!(page["has_more"], json!(true));
            let last = page_items
                .last()
                .ok_or_else(|| QaError::new("page must have last item"))?;
            let last_created_at = last["created_at"]
                .as_str()
                .ok_or_else(|| QaError::new("last missing created_at"))?;
            let last_id = last["id"]
                .as_str()
                .ok_or_else(|| QaError::new("last missing id"))?;
            let tail = list(
                &admin,
                &company,
                &format!(",{},{}", q(last_created_at), q(last_id)),
            )
            .await?;
            let tail_items = tail["items"]
                .as_array()
                .ok_or_else(|| QaError::new("tail items must be array"))?;
            assert_eq!(tail_items.len(), 3);
            assert_eq!(tail["has_more"], json!(false));

            let combined_ids: Vec<&str> = page_items
                .iter()
                .chain(tail_items.iter())
                .map(|item| {
                    item["id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("item missing id"))
                })
                .collect::<Result<_, _>>()?;
            let sql_ids_raw = db
                .sql(&format!(
                    "select id from private.ready_organisation_contracts where organisation_id={company} order by created_at desc,id desc"
                ))
                .await?;
            let sql_ids: Vec<&str> = sql_ids_raw.split('\n').collect();
            assert_eq!(combined_ids, sql_ids);

            let mut last_keys: Vec<&str> = last
                .as_object()
                .ok_or_else(|| QaError::new("last must be object"))?
                .keys()
                .map(String::as_str)
                .collect();
            last_keys.sort_unstable();
            assert_eq!(last_keys, vec!["created_at", "file_name", "id"]);

            // Archive keeps completed reads but stops further reservation and promotion.
            let pending_res = read(
                &db,
                &admin,
                &reserve(&company, &quoted_id(), &digest, filename, "120"),
            )
            .await?;
            let (pending_doc, pending_ver) = reservation_ids(&pending_res)?;
            let pending_lease = begin_lease(&db, &pending_doc, &pending_ver).await?;
            scanning(&db, &pending_doc, &pending_ver).await?;
            db.sql(&format!(
                "update public.organisations set archived_at=now() where id={company}"
            ))
            .await?;
            assert_eq!(list(&admin, &company, "").await?, page);
            assert_eq!(
                read(&db, &admin, &download_expr(&company, &doc)).await?,
                selected
            );
            assert_eq!(
                read(
                    &db,
                    &admin,
                    &status_expr(&company, &pending_doc, &pending_ver)
                )
                .await?,
                Value::Null
            );
            let err = read(
                &db,
                &admin,
                &reserve(&company, &quoted_id(), &digest, filename, "120"),
            )
            .await
            .expect_err("expected 42501");
            assert_sql_state(&err, "42501");
            let err = service(
                &db,
                &format!(
                    "select {}",
                    complete_expr(&pending_doc, &pending_ver, &pending_lease, &digest, scanner)
                ),
            )
            .await
            .expect_err("expected 42501");
            assert_sql_state(&err, "42501");
            end_lease(&db, &pending_lease).await?;
            println!("PASS bounded tuple pagination and archived-company retention");

            // Run the actual reviewed deletion worker for rejected and abandoned
            // uploads rather than treating a lack of FK errors as proof of cleanup.
            let rejected = read(
                &db,
                &manager,
                &reserve(&cleanup_company, &quoted_id(), &digest, filename, "120"),
            )
            .await?;
            let (rejected_doc, rejected_ver) = reservation_ids(&rejected)?;
            service(
                &db,
                &format!(
                    "update public.document_versions set status='rejected',sha256={},scanner_version={} where id={rejected_ver};\n\
                     update public.documents set status='rejected' where id={rejected_doc}",
                    q(&digest),
                    q(scanner),
                ),
            )
            .await?;
            assert_eq!(
                read(
                    &db,
                    &admin,
                    &status_expr(&cleanup_company, &rejected_doc, &rejected_ver)
                )
                .await?["sha256"],
                json!(digest)
            );
            assert_eq!(list(&admin, &cleanup_company, "").await?, empty);
            let abandoned = read(
                &db,
                &uploader,
                &reserve(&abandoned_company, &quoted_id(), &digest, filename, "120"),
            )
            .await?;

            let quoted_uploader = q(&uploader);
            for (kind, target, file) in [
                ("organisation", cleanup_company.as_str(), &rejected),
                ("account", quoted_uploader.as_str(), &abandoned),
            ] {
                let plan = read(
                    &db,
                    &admin,
                    &format!("public.deletion_preview({},{target})", q(kind)),
                )
                .await?;
                assert_eq!(
                    plan["blockers"],
                    json!([]),
                    "{kind} deletion must not retain incomplete uploads"
                );
                assert_eq!(plan["counts"]["public.documents"], json!(1));
                assert_eq!(plan["counts"]["public.document_versions"], json!(1));
                assert_eq!(
                    plan["counts"]["private.organisation_contract_files"],
                    json!(1)
                );
                let plan_id = plan["plan_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("plan missing plan_id"))?;
                let confirmed = read(
                    &db,
                    &admin,
                    &format!(
                        "public.deletion_confirm({},{},'DELETE')",
                        q(plan_id),
                        quoted_id()
                    ),
                )
                .await?;
                let operation = confirmed["operation_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("confirm missing operation_id"))?;
                let execution = read(
                    &db,
                    &admin,
                    &format!("public.deletion_execution({})", q(operation)),
                )
                .await?;
                let permit = execution["permit_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("execution missing permit_id"))?;
                let work_raw = service(
                    &db,
                    &format!(
                        "select public._deletion_work({},{})",
                        q(operation),
                        q(permit)
                    ),
                )
                .await?;
                let work = parse_json(&work_raw)?;
                let object_path = file["object_path"]
                    .as_str()
                    .ok_or_else(|| QaError::new("file missing object_path"))?;
                let expected_objects = json!([
                    { "bucket": "portal-clean", "path": object_path },
                    { "bucket": "portal-quarantine", "path": object_path },
                ]);
                assert_eq!(
                    work["objects"], expected_objects,
                    "{kind} work includes both buckets"
                );
                service(
                    &db,
                    &format!(
                        "select public._deletion_apply({},{})",
                        q(operation),
                        q(permit)
                    ),
                )
                .await?;
                let (deleted_doc, deleted_ver) = reservation_ids(file)?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.documents where id={deleted_doc}"
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.document_versions where id={deleted_ver}"
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.organisation_contract_files where document_id={deleted_doc}"
                    ))
                    .await?,
                    "0"
                );
            }
            println!("PASS reviewed organisation and account cleanup for incomplete uploads");

            // This disposable DB is deliberately pinned last to exercise the same
            // grants with a non-internal edition without provisioning any tenant.
            db.sql("update private.installation_identity set edition='customer-managed' where singleton")
                .await?;
            for call_expr in [
                reserve(&other_company, &quoted_id(), &digest, filename, "120"),
                status_expr(&company, &doc, &ver),
                download_expr(&company, &doc),
                format!("public.organisation_contracts({company})"),
            ] {
                let err = read(&db, &admin, &call_expr)
                    .await
                    .expect_err("expected 42501");
                assert_sql_state(&err, "42501");
            }
            println!("PASS internal edition boundary");
            Ok(())
        },
    )
    .await
    .expect("db_organisation_contracts failed");
}

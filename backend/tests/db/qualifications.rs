//! Real PostgreSQL exact-version grants, legacy history, ownership and lock races.
//!
//! Ported from `scripts/qualifications-db-tests.mjs`.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

struct DocVersions {
    doc: String,
    v1: String,
    v2: String,
}

fn assert_err_matches(err: &QaError, pattern: &str) {
    assert!(
        err.matches(pattern),
        "expected error matching {pattern:?}, got: {err}"
    );
}

async fn make_document(
    db: &TestDatabase,
    owner: &str,
    kind: &str,
    status: &str,
) -> Result<DocVersions, QaError> {
    let doc = random_uuid();
    let v1 = random_uuid();
    let v2 = random_uuid();
    db.sql(&format!(
        "insert into public.documents(id, owner_id, uploaded_by, scope, kind, original_name, mime_type, size_bytes, status, client_id)\n             values ({}, {}, {}, 'personal', {}, 'Latest.txt', 'text/plain', 3, {}, {});\n            insert into public.document_versions(id, document_id, uploaded_by, client_id, version, object_path, original_name, mime_type, size_bytes, status, sha256)\n            values ({}, {}, {}, {}, 1, {}, 'Original.txt', 'text/plain', 3, {}, repeat('a', 64)),\n                   ({}, {}, {}, {}, 2, {}, 'Latest.txt', 'text/plain', 3, {}, repeat('b', 64));\n            update public.documents\n            set current_version_id={}\n            where id = {}",
        q(&doc),
        q(owner),
        q(owner),
        q(kind),
        q(status),
        q(&random_uuid()),
        q(&v1),
        q(&doc),
        q(owner),
        q(&random_uuid()),
        q(&format!("{doc}/v1")),
        q(status),
        q(&v2),
        q(&doc),
        q(owner),
        q(&random_uuid()),
        q(&format!("{doc}/v2")),
        q(status),
        q(&v2),
        q(&doc),
    ))
    .await?;
    Ok(DocVersions { doc, v1, v2 })
}

async fn parse_lms(name: &str, result: Result<String, QaError>) -> Result<Value, QaError> {
    let raw = result?;
    let val: Value = serde_json::from_str(&raw)?;
    assert_lms_response(name, &val)?;
    Ok(val)
}

async fn barrier(
    db: &TestDatabase,
    name: &str,
    condition: &str,
    timeout_msg: &str,
) -> Result<(), QaError> {
    for _ in 0..60 {
        let count = db
            .sql(&format!(
                "select count(*)\n                                 from pg_stat_activity\n                                 where application_name = {}\n                                   and {condition}",
                q(name),
            ))
            .await?;
        if count == "1" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err(QaError::new(timeout_msg))
}

#[tokio::test]
async fn db_qualifications() {
    if !qa::require_portal_test_mode("db_qualifications") {
        return;
    }

    with_default_test_database("qualification", |db| async move {
        let manager = random_uuid();
        let teacher = random_uuid();
        let peer = random_uuid();
        let topic = random_uuid();
        let second = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id, email)\n         values ({}, 'q-manager@example.invalid'),\n                ({}, 'q-teacher@example.invalid'),\n                ({}, 'q-peer@example.invalid');\n        insert into public.user_roles(user_id, role)\n        values ({}, 'management'),\n               ({}, 'lecturer'),\n               ({}, 'lecturer');\n        insert into public.topics(id, label_de, label_en, kind)\n        values ({}, 'Belegthema', 'Evidence topic', 'topic'),\n               ({}, 'Belegthema 2', 'Evidence topic 2', 'topic');\n        insert into public.lecturer_topics(user_id, topic_id)\n        values ({}, {}),\n               ({}, {}),\n               ({}, {})",
            q(&manager),
            q(&teacher),
            q(&peer),
            q(&manager),
            q(&teacher),
            q(&peer),
            q(&topic),
            q(&second),
            q(&teacher),
            q(&topic),
            q(&teacher),
            q(&second),
            q(&peer),
            q(&topic),
        ))
        .await?;

        let cert = make_document(&db, &teacher, "certificate", "clean").await?;
        let foreign = make_document(&db, &peer, "certificate", "clean").await?;
        let cv = make_document(&db, &teacher, "cv", "clean").await?;
        let rejected = make_document(&db, &teacher, "certificate", "rejected").await?;

        let record = |who: &str, t: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let teacher = teacher.clone();
            let t = t.to_owned();
            async move {
                parse_lms(
                    "qualification_review",
                    db.actor_with_aal(
                        &who,
                        "aal1",
                        &format!("select public.qualification_review({},{})", q(&teacher), q(&t)),
                    )
                    .await,
                )
                .await
            }
        };

        let save = |version: Option<&str>, expected: i64, key: &str, who: &str, t: &str| {
            let db = db.clone();
            let version_sql = version.map(q).unwrap_or_else(|| "null".to_owned());
            let key = key.to_owned();
            let who = who.to_owned();
            let t = t.to_owned();
            async move {
                parse_lms(
                    "save_qualification_evidence",
                    db.actor(
                        &who,
                        &format!(
                            "select public.save_qualification_evidence({},{version_sql},{expected},{})",
                            q(&t),
                            q(&key),
                        ),
                    )
                    .await,
                )
                .await
            }
        };

        let access = |id: &str, who: &str, aal: &str| {
            let db = db.clone();
            let id = id.to_owned();
            let who = who.to_owned();
            let aal = aal.to_owned();
            async move {
                let raw = db
                    .actor_with_aal(
                        &who,
                        &aal,
                        &format!("select public.qualification_evidence_access({})", q(&id)),
                    )
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };

        let attest = |evidence: Option<&str>, expected: i64, key: &str, who: &str| {
            let db = db.clone();
            let ev_sql = evidence.map(q).unwrap_or_else(|| "null".to_owned());
            let key = key.to_owned();
            let who = who.to_owned();
            let teacher = teacher.clone();
            let topic = topic.clone();
            async move {
                parse_lms(
                    "attest_qualification",
                    db.actor_with_aal(
                        &who,
                        "aal1",
                        &format!(
                            "select public.attest_qualification({},{},true,'2045-01-01T00:00Z',{ev_sql},{expected},{})",
                            q(&teacher),
                            q(&topic),
                            q(&key),
                        ),
                    )
                    .await,
                )
                .await
            }
        };

        let history = |who: &str, limit: i64, cursor: Option<(&str, &str)>| {
            let db = db.clone();
            let who = who.to_owned();
            let teacher = teacher.clone();
            let topic = topic.clone();
            let (at_sql, id_sql) = match cursor {
                Some((at, id)) => (q(at), q(id)),
                None => ("null".to_owned(), "null".to_owned()),
            };
            async move {
                parse_lms(
                    "qualification_history",
                    db.actor_with_aal(
                        &who,
                        "aal1",
                        &format!(
                            "select public.qualification_history({},{},{at_sql},{id_sql},{limit})",
                            q(&teacher),
                            q(&topic),
                        ),
                    )
                    .await,
                )
                .await
            }
        };

        let mut checks: usize = 0;

        // 1. Foreign certificate blanket removed; independent permission CV policy retained
        {
            for d in [&cert, &cv] {
                assert_eq!(
                    db.actor(
                        &peer,
                        &format!("select count(*) from public.documents where id={}", q(&d.doc)),
                    )
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.actor(
                        &peer,
                        &format!(
                            "select count(*) from public.document_versions where document_id={}",
                            q(&d.doc)
                        ),
                    )
                    .await?,
                    "0"
                );
                let err = db
                    .actor(
                        &peer,
                        &format!(
                            "select public.rename_document({},'Fictional renamed.pdf',false)",
                            q(&d.doc)
                        ),
                    )
                    .await
                    .unwrap_err();
                assert_err_matches(&err, "42501");
                let err = db
                    .actor(
                        &peer,
                        &format!("select public.rename_document({},null,true)", q(&d.doc)),
                    )
                    .await
                    .unwrap_err();
                assert_err_matches(&err, "42501");
            }
            assert_eq!(
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select count(*)\n                     from public.documents\n                     where id = {}",
                        q(&cert.doc)
                    ),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select count(*)\n                     from public.document_versions\n                     where document_id = {}",
                        q(&cert.doc)
                    ),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select count(*)\n                     from public.documents\n                     where id = {}",
                        q(&cv.doc)
                    ),
                )
                .await?,
                "1"
            );
            assert_eq!(
                db.actor(
                    &manager,
                    &format!(
                        "select count(*)\n                     from public.documents\n                     where id = {}",
                        q(&cv.doc)
                    ),
                )
                .await?,
                "1"
            );
            let page = parse_lms(
                "own_qualification_certificates",
                db.actor(
                    &teacher,
                    "select public.own_qualification_certificates('Original',null,null,1)",
                )
                .await,
            )
            .await?;
            assert_eq!(page["items"].as_array().unwrap().len(), 1);
            assert_eq!(page["items"][0]["version_id"], cert.v1);
            assert_eq!(page["has_more"], false);
            checks += 1;
            println!(
                "PASS Foreign certificate blanket removed; independent permission CV policy retained"
            );
        }

        // 2. Delegated certificates retain the lecturer owner and the authorised uploader
        {
            let request = random_uuid();
            let reserve = |owner_id: &str, client: &str| {
                format!(
                    "select public.reserve_document('Proof.txt','text/plain',3,'personal','certificate',null,null,{},null,{})",
                    q(client),
                    q(owner_id),
                )
            };
            let first: Value = serde_json::from_str(
                &db.actor_with_aal(&manager, "aal1", &reserve(&teacher, &request))
                    .await?,
            )?;
            assert_eq!(first["status"], "quarantined");
            let second_res: Value = serde_json::from_str(
                &db.actor_with_aal(&manager, "aal1", &reserve(&teacher, &request))
                    .await?,
            )?;
            assert_eq!(second_res, first);
            let doc_id = first["document_id"].as_str().unwrap();
            let ver_id = first["version_id"].as_str().unwrap();
            assert_eq!(
                db.sql(&format!(
                    "select owner_id || ':' || uploaded_by from public.documents where id={}",
                    q(doc_id)
                ))
                .await?,
                format!("{teacher}:{manager}")
            );
            assert_eq!(
                db.actor(
                    &manager,
                    &format!(
                        "select count(*) from public.document_versions where id={}",
                        q(ver_id)
                    ),
                )
                .await?,
                "1"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select count(*) from public.documents where id={}", q(doc_id)),
                )
                .await?,
                "1"
            );
            assert_eq!(
                db.actor(
                    &peer,
                    &format!("select count(*) from public.documents where id={}", q(doc_id)),
                )
                .await?,
                "0"
            );
            let err = db
                .actor(&peer, &reserve(&teacher, &random_uuid()))
                .await
                .unwrap_err();
            assert_err_matches(&err, "42501");
            let err = db
                .actor(&manager, &reserve(&random_uuid(), &random_uuid()))
                .await
                .unwrap_err();
            assert_err_matches(&err, "42501");
            checks += 1;
            println!(
                "PASS Delegated certificates retain the lecturer owner and the authorised uploader"
            );
        }

        // 3. Only own clean personal certificates for a selected topic can be shared
        {
            for id in [&foreign.v1, &cv.v1] {
                let err = save(Some(id), 0, &random_uuid(), &teacher, &topic)
                    .await
                    .unwrap_err();
                assert_err_matches(&err, "42501");
            }
            let err = save(Some(&rejected.v1), 0, &random_uuid(), &teacher, &topic)
                .await
                .unwrap_err();
            assert_err_matches(&err, "22023");
            let err = save(Some(&cert.v1), 0, &random_uuid(), &teacher, &random_uuid())
                .await
                .unwrap_err();
            assert_err_matches(&err, "22023");
            let err = db
                .actor(
                    &peer,
                    &format!(
                        "select public.qualification_review({},{})",
                        q(&teacher),
                        q(&topic)
                    ),
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "42501");
            assert_eq!(
                record(&manager, &topic).await?,
                record(&teacher, &topic).await?
            );
            checks += 1;
            println!("PASS Only own clean personal certificates for a selected topic can be shared");
        }

        // 4. Explicit binding pins V1 while document current metadata points at V2; retries deduplicate
        let mut linked = {
            let key = random_uuid();
            let linked = save(Some(&cert.v1), 0, &key, &teacher, &topic).await?;
            assert_eq!(linked["version"], 1);
            assert_eq!(linked["evidence"]["name"], "Original.txt");
            assert_eq!(linked["evidence"]["version_id"], cert.v1);
            assert_eq!(
                save(Some(&cert.v1), 0, &key, &teacher, &topic).await?,
                linked
            );
            let err = save(Some(&cert.v2), 0, &key, &teacher, &topic)
                .await
                .unwrap_err();
            assert_err_matches(&err, "22023");
            let err = save(Some(&cert.v2), 0, &random_uuid(), &teacher, &topic)
                .await
                .unwrap_err();
            assert_err_matches(&err, "40001");
            let evidence_id = linked["evidence"]["id"].as_str().unwrap();
            assert_eq!(
                access(evidence_id, &manager, "aal1").await?["version_id"],
                cert.v1
            );
            assert_eq!(
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select count(*)\n                     from public.document_versions\n                     where document_id = {}",
                        q(&cert.doc)
                    ),
                )
                .await?,
                "0"
            );
            assert_eq!(
                history(&manager, 20, None).await?["items"]
                    .as_array()
                    .unwrap()
                    .len(),
                1
            );
            checks += 1;
            println!(
                "PASS Explicit binding pins V1 while document current metadata points at V2; retries deduplicate"
            );
            linked
        };

        // 5. Legacy manual validation preserves documented expertise, expiry and target messages
        {
            let err = db
                .actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select public.verify_lecturer_topic({},{},true,null)",
                        q(&teacher),
                        q(&random_uuid())
                    ),
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "select this expertise first");
            let err = db
                .actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select public.verify_lecturer_topic({},{},true,'2020-01-01T00:00Z')",
                        q(&teacher),
                        q(&topic)
                    ),
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "in the future");
            let err = db
                .actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select public.verify_lecturer_topic({},{},true,null)",
                        q(&manager),
                        q(&topic)
                    ),
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "active lecturer");
            checks += 1;
            println!(
                "PASS Legacy manual validation preserves documented expertise, expiry and target messages"
            );
        }

        // 6. Legacy manual attestation shares the new immutable history core and keeps its signature
        {
            db.actor_with_aal(
                &manager,
                "aal1",
                &format!(
                    "select public.verify_lecturer_topic({},{},true,'2045-01-01T00:00Z')",
                    q(&teacher),
                    q(&topic)
                ),
            )
            .await?;
            let r = record(&manager, &topic).await?;
            assert_eq!(r["version"], 2);
            assert_eq!(r["verified"], true);
            assert_eq!(r["evidence"]["id"], linked["evidence"]["id"]);
            assert_eq!(
                history(&manager, 20, None).await?["items"][0]["basis"],
                "management_attestation"
            );
            let err = db
                .actor_with_aal(
                    &manager,
                    "aal1",
                    &format!(
                        "select public.verify_lecturer_topic({},{},true,'2020-01-01T00:00Z')",
                        q(&teacher),
                        q(&topic)
                    ),
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "22023");
            checks += 1;
            println!(
                "PASS Legacy manual attestation shares the new immutable history core and keeps its signature"
            );
        }

        // 7. Evidence attestation checks current binding, version, permission and active lecturer
        {
            let err = attest(Some(&random_uuid()), 2, &random_uuid(), &manager)
                .await
                .unwrap_err();
            assert_err_matches(&err, "42501");
            let evidence_id = linked["evidence"]["id"].as_str().unwrap();
            let err = attest(Some(evidence_id), 1, &random_uuid(), &manager)
                .await
                .unwrap_err();
            assert_err_matches(&err, "40001");
            let key = random_uuid();
            let verified = attest(Some(evidence_id), 2, &key, &manager).await?;
            assert_eq!(verified["version"], 3);
            assert_eq!(attest(Some(evidence_id), 2, &key, &manager).await?, verified);
            assert_eq!(
                history(&manager, 20, None).await?["items"][0]["basis"],
                "document_evidence"
            );
            assert_eq!(
                access(evidence_id, &manager, "aal1").await?["user_id"],
                teacher
            );
            let err = access(evidence_id, &peer, "aal1").await.unwrap_err();
            assert_err_matches(&err, "42501");
            checks += 1;
            println!(
                "PASS Evidence attestation checks current binding, version, permission and active lecturer"
            );
        }

        // 8. Stable bounded certificate cursor and literal search never spill other kinds/owners
        {
            let page: Value = serde_json::from_str(
                &db.actor(
                    &teacher,
                    "select public.own_qualification_certificates('',null,null,1)",
                )
                .await?,
            )?;
            assert_eq!(page["has_more"], true);
            let next: Value = serde_json::from_str(
                &db.actor(
                    &teacher,
                    &format!(
                        "select public.own_qualification_certificates('',{},{},1)",
                        q(page["next_cursor"]["at"].as_str().unwrap()),
                        q(page["next_cursor"]["id"].as_str().unwrap()),
                    ),
                )
                .await?,
            )?;
            assert_eq!(next["has_more"], false);
            let mut version_ids = BTreeSet::new();
            for item in page["items"].as_array().unwrap() {
                version_ids.insert(item["version_id"].as_str().unwrap().to_owned());
            }
            for item in next["items"].as_array().unwrap() {
                version_ids.insert(item["version_id"].as_str().unwrap().to_owned());
            }
            assert_eq!(
                version_ids,
                BTreeSet::from([cert.v1.clone(), cert.v2.clone()])
            );
            let pct: Value = serde_json::from_str(
                &db.actor(
                    &teacher,
                    "select public.own_qualification_certificates('%',null,null,20)",
                )
                .await?,
            )?;
            assert_eq!(pct["items"].as_array().unwrap().len(), 0);
            let err = db
                .actor(
                    &teacher,
                    "select public.own_qualification_certificates('',null,null,51)",
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "22023");
            checks += 1;
            println!(
                "PASS Stable bounded certificate cursor and literal search never spill other kinds/owners"
            );
        }

        // 9. Committed retry after withdrawal neither reattests nor returns historical certificate metadata
        {
            let bind_key = random_uuid();
            let attest_key = random_uuid();
            let r = save(Some(&cert.v1), 0, &bind_key, &teacher, &second).await?;
            let args = format!(
                "{},{},true,null,{},1,{}",
                q(&teacher),
                q(&second),
                q(r["evidence"]["id"].as_str().unwrap()),
                q(&attest_key),
            );
            db.actor_with_aal(
                &manager,
                "aal1",
                &format!("select public.attest_qualification({args})"),
            )
            .await?;
            let removed = save(None, 2, &random_uuid(), &teacher, &second).await?;
            assert_eq!(removed["evidence"], Value::Null);
            assert_eq!(removed["verified"], true);
            assert_eq!(
                save(Some(&cert.v1), 0, &bind_key, &teacher, &second).await?,
                removed
            );
            let replayed: Value = serde_json::from_str(
                &db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!("select public.attest_qualification({args})"),
                )
                .await?,
            )?;
            assert_eq!(replayed, removed);
            assert_eq!(
                db.sql(&format!(
                    "select count(*)\n                     from private.qualification_events\n                     where user_id = {}\n                       and topic_id = {}",
                    q(&teacher),
                    q(&second),
                ))
                .await?,
                "3"
            );
            checks += 1;
            println!(
                "PASS Committed retry after withdrawal neither reattests nor returns historical certificate metadata"
            );
        }

        let job = random_uuid();
        let snapshot = || {
            let db = db.clone();
            let job = job.clone();
            async move {
                db.sql(&format!(
                    "select jsonb_build_object('claims', (select jsonb_agg(to_jsonb(c)) from public.job_claims c where c.job_id = {}), 'allocations', (select jsonb_agg(to_jsonb(a) order by a.id)\n                                                                                                                                                      from public.assignment_sessions a\n                                                                                                                                                               join public.job_claims c on c.id = a.claim_id\n                                                                                                                                                      where c.job_id = {}))",
                    q(&job),
                    q(&job),
                ))
                .await
            }
        };
        takeover_lecturer_fixtures(&db, &[&teacher], true).await?;

        // 10. A lecturer with evidence and a valid agreement receives an immutable whole-block allocation
        let accepted = {
            db.sql(&format!(
                "insert into public.jobs(id, title, customer_name, delivery_type, time_zone, status, amount, currency, rate_unit, total_amount, terms, created_by)\n                 values ({}, 'Evidence offer', 'Fictional customer', 'online', 'Europe/Berlin', 'published', 100, 'EUR', 'fixed_total', 100, 'Fictional accepted terms', {});\n                insert into public.job_sessions(job_id, starts_at, ends_at)\n                values ({}, '2040-01-02T08:00Z', '2040-01-02T10:00Z'),\n                       ({}, '2040-01-03T08:00Z', '2040-01-03T10:00Z');\n                insert into public.job_requirements(job_id, topic_id)\n                values ({}, {})",
                q(&job),
                q(&manager),
                q(&job),
                q(&job),
                q(&job),
                q(&topic),
            ))
            .await?;
            let claim: Value = serde_json::from_str(
                &db.actor(
                    &teacher,
                    &format!(
                        "select public.claim_job({},{},1)",
                        q(&job),
                        q(&random_uuid())
                    ),
                )
                .await?,
            )?;
            assert_eq!(claim["status"], "confirmed");
            let accepted = snapshot().await?;
            let accepted_val: Value = serde_json::from_str(&accepted)?;
            assert_eq!(accepted_val["allocations"].as_array().unwrap().len(), 2);
            checks += 1;
            println!(
                "PASS A lecturer with evidence and a valid agreement receives an immutable whole-block allocation"
            );
            accepted
        };

        // 11. Withdraw/replacement revoke old-version download without changing verified expertise
        {
            let withdrawn = save(None, 3, &random_uuid(), &teacher, &topic).await?;
            assert_eq!(withdrawn["verified"], true);
            assert_eq!(withdrawn["evidence"], Value::Null);
            let old_ev_id = linked["evidence"]["id"].as_str().unwrap();
            let err = access(old_ev_id, &manager, "aal1").await.unwrap_err();
            assert_err_matches(&err, "42501");
            linked = save(Some(&cert.v2), 4, &random_uuid(), &teacher, &topic).await?;
            assert_eq!(linked["evidence"]["name"], "Latest.txt");
            assert_eq!(linked["verified"], true);
            assert_eq!(snapshot().await?, accepted);
            checks += 1;
            println!(
                "PASS Withdraw/replacement revoke old-version download without changing verified expertise"
            );
        }

        // 12. Rollback leaves no grant, event or request; bounded history cursor has no duplicates
        {
            let before = record(&teacher, &topic).await?;
            let key = random_uuid();
            let err = db
                .actor(
                    &teacher,
                    &format!(
                        "select public.save_qualification_evidence({},{},5,{});select 1/0",
                        q(&topic),
                        q(&cert.v1),
                        q(&key),
                    ),
                )
                .await
                .unwrap_err();
            assert_err_matches(&err, "22012");
            assert_eq!(record(&teacher, &topic).await?, before);
            assert_eq!(
                db.sql(&format!(
                    "select count(*)\n                     from private.qualification_requests\n                     where request_id = {}",
                    q(&key)
                ))
                .await?,
                "0"
            );
            let first = history(&manager, 2, None).await?;
            assert_eq!(first["items"].as_array().unwrap().len(), 2);
            assert_eq!(first["has_more"], true);
            let next = history(
                &manager,
                2,
                Some((
                    first["next_cursor"]["at"].as_str().unwrap(),
                    first["next_cursor"]["id"].as_str().unwrap(),
                )),
            )
            .await?;
            assert_eq!(next["items"].as_array().unwrap().len(), 2);
            let mut seen_ids = BTreeSet::new();
            for item in first["items"].as_array().unwrap() {
                seen_ids.insert(item["id"].as_str().unwrap().to_owned());
            }
            for item in next["items"].as_array().unwrap() {
                seen_ids.insert(item["id"].as_str().unwrap().to_owned());
            }
            assert_eq!(seen_ids.len(), 4);
            checks += 1;
            println!(
                "PASS Rollback leaves no grant, event or request; bounded history cursor has no duplicates"
            );
        }

        // 13. Topic removal revokes grants; re-add cannot resurrect evidence or verification
        {
            db.actor(
                &teacher,
                &format!(
                    "delete\n                 from public.lecturer_topics\n                 where user_id = {}\n                   and topic_id = {}",
                    q(&teacher),
                    q(&topic),
                ),
            )
            .await?;
            let err = access(linked["evidence"]["id"].as_str().unwrap(), &manager, "aal1")
                .await
                .unwrap_err();
            assert_err_matches(&err, "42501");
            db.actor(
                &teacher,
                &format!(
                    "insert into public.lecturer_topics(user_id, topic_id)\n                 values ({}, {})",
                    q(&teacher),
                    q(&topic),
                ),
            )
            .await?;
            let r = record(&teacher, &topic).await?;
            assert_eq!(r["evidence"], Value::Null);
            assert_eq!(r["verified"], false);
            assert_eq!(
                history(&manager, 20, None).await?["items"][0]["action"],
                "deselect"
            );
            assert_eq!(
                snapshot().await?,
                accepted,
                "Removing current qualification cannot mutate an accepted claim"
            );
            checks += 1;
            println!(
                "PASS Topic removal revokes grants; re-add cannot resurrect evidence or verification"
            );
        }

        // 14. Role withdrawal committed ahead of waiting legacy/new review denies exact42501 with unchanged history
        {
            for legacy in [true, false] {
                let before = record(&teacher, &topic).await?;
                let tag = format!("qualification_revoke_{}", random_uuid());
                let write_tag = format!("qualification_write_{}", random_uuid());

                let revoke_sql = format!(
                    "set application_name={};begin;select 1 from public.profiles where id={} for update;delete from public.user_roles where user_id={};insert into public.user_roles values({},'lecturer');select pg_sleep(2);commit;",
                    q(&tag),
                    q(&manager),
                    q(&manager),
                    q(&manager),
                );
                let revoke_handle = tokio::spawn({
                    let db = db.clone();
                    async move { db.sql(&revoke_sql).await }
                });

                let query = if legacy {
                    format!(
                        "select public.verify_lecturer_topic({},{},true,null)",
                        q(&teacher),
                        q(&topic),
                    )
                } else {
                    format!(
                        "select public.attest_qualification({},{},true,null,null,{},{})",
                        q(&teacher),
                        q(&topic),
                        before["version"].as_i64().unwrap(),
                        q(&random_uuid()),
                    )
                };

                let mut writer_handle: Option<tokio::task::JoinHandle<Result<String, QaError>>> =
                    None;
                let step_res: Result<(), QaError> = async {
                    barrier(
                        &db,
                        &tag,
                        "wait_event='PgSleep'",
                        "Actual lock barrier not observed",
                    )
                    .await?;
                    let writer_sql = format!("set local application_name={};{query}", q(&write_tag));
                    let handle = tokio::spawn({
                        let db = db.clone();
                        let manager = manager.clone();
                        async move { db.actor_with_aal(&manager, "aal1", &writer_sql).await }
                    });
                    writer_handle = Some(handle);
                    barrier(
                        &db,
                        &write_tag,
                        "wait_event_type='Lock'",
                        "Actual lock barrier not observed",
                    )
                    .await?;
                    Ok(())
                }
                .await;

                let revoke_res = revoke_handle.await;
                let writer_res = match writer_handle {
                    Some(h) => Some(h.await),
                    None => None,
                };
                step_res?;
                let _ = revoke_res
                    .map_err(|e| QaError::new(format!("revoke task panicked: {e}")))??;
                let writer_err = writer_res
                    .expect("writer was spawned")
                    .map_err(|e| QaError::new(format!("writer task panicked: {e}")))?
                    .expect_err("writer must reject with 42501");
                assert_err_matches(&writer_err, "42501");

                assert_eq!(record(&teacher, &topic).await?, before);
                db.sql(&format!(
                    "delete\n                     from public.user_roles\n                     where user_id = {};\n                    insert into public.user_roles\n                    values ({}, 'management')",
                    q(&manager),
                    q(&manager),
                ))
                .await?;
            }
            checks += 1;
            println!(
                "PASS Role withdrawal committed ahead of waiting legacy/new review denies exact42501 with unchanged history"
            );
        }

        // 15. Self-binding waits behind current-role withdrawal and cannot use its former lecturer role
        {
            let before = db
                .sql(&format!(
                    "select row_to_json(s)\n                     from private.qualification_states s\n                     where user_id = {}\n                       and topic_id = {}",
                    q(&teacher),
                    q(&second),
                ))
                .await?;
            let tag = format!("qualification_self_{}", random_uuid());
            let write_tag = format!("qualification_bind_{}", random_uuid());

            let revoke_sql = format!(
                "set application_name={};begin;select 1 from public.profiles where id={} for update;delete from public.user_roles where user_id={};insert into public.user_roles values({},'client');select pg_sleep(2);commit;",
                q(&tag),
                q(&teacher),
                q(&teacher),
                q(&teacher),
            );
            let revoke_handle = tokio::spawn({
                let db = db.clone();
                async move { db.sql(&revoke_sql).await }
            });

            let mut writer_handle: Option<tokio::task::JoinHandle<Result<String, QaError>>> = None;
            let step_res: Result<(), QaError> = async {
                barrier(
                    &db,
                    &tag,
                    "wait_event='PgSleep'",
                    "Self binding lock barrier not observed",
                )
                .await?;
                let writer_sql = format!(
                    "set local application_name={};select public.save_qualification_evidence({},{},3,{})",
                    q(&write_tag),
                    q(&second),
                    q(&cert.v1),
                    q(&random_uuid()),
                );
                let handle = tokio::spawn({
                    let db = db.clone();
                    let teacher = teacher.clone();
                    async move { db.actor(&teacher, &writer_sql).await }
                });
                writer_handle = Some(handle);
                barrier(
                    &db,
                    &write_tag,
                    "wait_event_type='Lock'",
                    "Self binding lock barrier not observed",
                )
                .await?;
                Ok(())
            }
            .await;

            let revoke_res = revoke_handle.await;
            let writer_res = match writer_handle {
                Some(h) => Some(h.await),
                None => None,
            };
            step_res?;
            let _ = revoke_res
                .map_err(|e| QaError::new(format!("revoke task panicked: {e}")))??;
            let writer_err = writer_res
                .expect("writer was spawned")
                .map_err(|e| QaError::new(format!("writer task panicked: {e}")))?
                .expect_err("writer must reject with 42501");
            assert_err_matches(&writer_err, "42501");

            assert_eq!(
                db.sql(&format!(
                    "select row_to_json(s)\n                     from private.qualification_states s\n                     where user_id = {}\n                       and topic_id = {}",
                    q(&teacher),
                    q(&second),
                ))
                .await?,
                before
            );
            db.sql(&format!(
                "delete\n                 from public.user_roles\n                 where user_id = {};\n                insert into public.user_roles\n                values ({}, 'lecturer')",
                q(&teacher),
                q(&teacher),
            ))
            .await?;
            assert_eq!(snapshot().await?, accepted);
            checks += 1;
            println!(
                "PASS Self-binding waits behind current-role withdrawal and cannot use its former lecturer role"
            );
        }

        // 16. No private table DML or helper entry for browser; service-only fixture purge remains possible
        {
            assert_eq!(
                db.sql(
                    "select has_table_privilege('authenticated','private.qualification_events','UPDATE')"
                )
                .await?,
                "f"
            );
            assert_eq!(
                db.sql(
                    "select has_function_privilege('authenticated','private.lock_qualification_actor(uuid,boolean)','EXECUTE')"
                )
                .await?,
                "f"
            );
            db.actor_with_aal(
                &manager,
                "aal1",
                &format!(
                    "select public.verify_lecturer_topic({},{},true,null)",
                    q(&peer),
                    q(&topic)
                ),
            )
            .await?;
            save(Some(&foreign.v1), 1, &random_uuid(), &peer, &topic).await?;
            db.sql(&format!(
                "delete\n                 from public.notifications\n                 where user_id = {};\n                update public.documents\n                set current_version_id=null\n                where owner_id = {};\n                delete\n                from public.document_versions\n                where document_id in (select id from public.documents where owner_id = {});\n                delete\n                from public.documents\n                where owner_id = {};\n                delete\n                from auth.users\n                where id = {}",
                q(&peer),
                q(&peer),
                q(&peer),
                q(&peer),
                q(&peer),
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*)\n                     from private.qualification_events\n                     where user_id = {}",
                    q(&peer)
                ))
                .await?,
                "0"
            );
            checks += 1;
            println!(
                "PASS No private table DML or helper entry for browser; service-only fixture purge remains possible"
            );
        }

        println!("{checks} qualification PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_qualifications failed");
}

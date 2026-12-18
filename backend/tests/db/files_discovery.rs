//! Ported from `scripts/files-discovery-db-tests.mjs`.
//! Real PostgreSQL metadata/search/CAS/privacy proofs; native REST cap separately.

use std::collections::HashSet;
use std::future::Future;

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

fn validate_metadata(name: &str, raw: &str) -> Result<Value, QaError> {
    let result: Value = serde_json::from_str(raw)?;
    assert_lms_response(name, &result)?;
    Ok(result)
}

async fn read_discovery(db: &TestDatabase, who: &str, args: &str) -> Result<Value, QaError> {
    let raw = db
        .actor(who, &format!("select public.document_discovery({args})"))
        .await?;
    validate_metadata("document_discovery", &raw)
}

async fn save_org(
    db: &TestDatabase,
    who: &str,
    id: &str,
    version: i64,
    tags: &[&str],
    folder: &str,
) -> Result<Value, QaError> {
    let payload = json!({ "tags": tags, "folder": folder }).to_string();
    let raw = db
        .actor(
            who,
            &format!(
                "select public.save_document_organisation({},{}::jsonb,{version})",
                q(id),
                q(&payload),
            ),
        )
        .await?;
    validate_metadata("save_document_organisation", &raw)
}

#[tokio::test]
async fn db_files_discovery() {
    if !qa::require_portal_test_mode("db_files_discovery") {
        return;
    }

    with_default_test_database("files_discovery", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email) values({t},'files-discovery-teacher@example.invalid'),({p},'files-discovery-peer@example.invalid'),({a},'files-discovery-admin@example.invalid');insert into public.user_roles(user_id,role) values({t},'lecturer'),({p},'lecturer'),({a},'admin')",
            t = q(&teacher),
            p = q(&peer),
            a = q(&admin),
        ))
        .await?;

        let mut checks = 0_usize;
        let oldest = random_uuid();
        let foreign = random_uuid();
        db.sql(&format!(
            "insert into public.documents(owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,client_id,created_at) select {t},{t},'personal','material','Recent-'||n||'.txt','text/plain',100,gen_random_uuid(),now()-n*interval '1 second' from generate_series(1,1004)n;insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,client_id,created_at) values({o},{t},{t},'personal','material','Old-needle-%_handout.txt','text/plain',100,gen_random_uuid(),now()-interval '1 day'),({f},{p},{p},'personal','material','PRIVATE foreign material.txt','text/plain',100,gen_random_uuid(),now())",
            t = q(&teacher),
            o = q(&oldest),
            f = q(&foreign),
            p = q(&peer),
        ))
        .await?;

        check(
            "Legacy capped response demonstrably omits an old file; literal server search finds it beyond 1000 rows",
            &mut checks,
            || async {
                let legacy = db
                    .actor_json(
                        &teacher,
                        "select jsonb_agg(id) from (select id from public.documents where deleted_at is null order by created_at desc limit 1000)x",
                    )
                    .await?;
                let legacy_arr = legacy
                    .as_array()
                    .ok_or_else(|| QaError::new("legacy must be array"))?;
                assert_eq!(legacy_arr.len(), 1000);
                assert!(!legacy_arr.iter().any(|v| v.as_str() == Some(oldest.as_str())));
                assert_eq!(
                    read_discovery(&db, &teacher, "'Old-needle-%_'").await?["items"][0]["id"],
                    oldest
                );
                assert_eq!(
                    read_discovery(&db, &teacher, "'%_'").await?["items"]
                        .as_array()
                        .map(Vec::len),
                    Some(1)
                );
                assert_eq!(
                    read_discovery(&db, &teacher, "'does not exist'").await?["items"]
                        .as_array()
                        .map(Vec::len),
                    Some(0)
                );
                assert_eq!(
                    read_discovery(&db, &teacher, &format!("'Old-needle','','',{}", q(&peer)))
                        .await?["items"]
                        .as_array()
                        .map(Vec::len),
                    Some(0)
                );
                assert_eq!(
                    read_discovery(&db, &teacher, "'Old-needle','','',null,'certificate'")
                        .await?["items"]
                        .as_array()
                        .map(Vec::len),
                    Some(0)
                );
                assert_eq!(
                    read_discovery(&db, &peer, "'Old-needle'").await?["items"]
                        .as_array()
                        .map(Vec::len),
                    Some(0)
                );
                assert_eq!(
                    read_discovery(&db, &admin, "'Old-needle'").await?["items"]
                        .as_array()
                        .map(Vec::len),
                    Some(0)
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Bounded tuple pages cover all authorized records without duplicate IDs or foreign metadata",
            &mut checks,
            || async {
                let mut page =
                    read_discovery(&db, &teacher, "'','','',null,'',null,null,null,100").await?;
                let mut seen: Vec<String> = Vec::new();
                loop {
                    let items = page["items"]
                        .as_array()
                        .ok_or_else(|| QaError::new("items must be array"))?;
                    for item in items {
                        let id = item["id"]
                            .as_str()
                            .ok_or_else(|| QaError::new("item.id must be string"))?;
                        seen.push(id.to_owned());
                    }
                    if page["has_more"].as_bool() != Some(true) {
                        break;
                    }
                    let next_at = page["next_cursor"]["at"]
                        .as_str()
                        .ok_or_else(|| QaError::new("next_cursor.at missing"))?;
                    let next_id = page["next_cursor"]["id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("next_cursor.id missing"))?;
                    page = read_discovery(
                        &db,
                        &teacher,
                        &format!("'','','',null,'',null,{},{},100", q(next_at), q(next_id)),
                    )
                    .await?;
                }
                assert_eq!(seen.len(), 1005);
                assert_eq!(seen.iter().collect::<HashSet<_>>().len(), 1005);
                assert!(!seen.contains(&foreign));
                assert!(page["next_cursor"].is_null());

                let same: Vec<String> = (0..45).map(|_| random_uuid()).collect();
                let at = "2044-01-01T00:00:00Z";
                let insert_part = |part: &[String]| {
                    let values = part
                        .iter()
                        .map(|id| {
                            format!(
                                "({},{t},{t},'personal','material','Same timestamp.txt','text/plain',100,gen_random_uuid(),{at})",
                                q(id),
                                t = q(&teacher),
                                at = q(at),
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(",");
                    format!(
                        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,client_id,created_at) values {values}"
                    )
                };
                let sql1 = insert_part(&same[..22]);
                let sql2 = insert_part(&same[22..]);
                let (r1, r2) = tokio::join!(db.sql(&sql1), db.sql(&sql2));
                r1?;
                r2?;

                let mut page =
                    read_discovery(&db, &teacher, "'Same timestamp','','',null,'',null,null,null,20")
                        .await?;
                let mut seen: Vec<String> = Vec::new();
                loop {
                    let items = page["items"]
                        .as_array()
                        .ok_or_else(|| QaError::new("items must be array"))?;
                    for item in items {
                        let id = item["id"]
                            .as_str()
                            .ok_or_else(|| QaError::new("item.id must be string"))?;
                        seen.push(id.to_owned());
                    }
                    if page["has_more"].as_bool() != Some(true) {
                        break;
                    }
                    let next_at = page["next_cursor"]["at"]
                        .as_str()
                        .ok_or_else(|| QaError::new("next_cursor.at missing"))?;
                    let next_id = page["next_cursor"]["id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("next_cursor.id missing"))?;
                    page = read_discovery(
                        &db,
                        &teacher,
                        &format!(
                            "'Same timestamp','','',null,'',null,{},{},20",
                            q(next_at),
                            q(next_id)
                        ),
                    )
                    .await?;
                }
                let mut expected_same = same.clone();
                expected_same.sort();
                expected_same.reverse();
                assert_eq!(seen, expected_same);
                Ok(())
            },
        )
        .await?;

        check(
            "Filename search matches case-insensitive Unicode and literal punctuation across visible file states",
            &mut checks,
            || async {
                let name = r"Readme !%_\  Résumé.txt";
                let states = ["clean", "quarantined", "scan_error"];
                let matches = [random_uuid(), random_uuid(), random_uuid()];
                // Identical foreign and archived names and a wildcard near match
                // must stay outside the page, regardless of the index's candidates.
                let mut documents = vec![
                    (matches[0].clone(), teacher.as_str(), name, states[0], "null"),
                    (matches[1].clone(), teacher.as_str(), name, states[1], "null"),
                    (matches[2].clone(), teacher.as_str(), name, states[2], "null"),
                    (random_uuid(), teacher.as_str(), name, "clean", "now()"),
                    (random_uuid(), peer.as_str(), name, "clean", "null"),
                    (
                        random_uuid(),
                        teacher.as_str(),
                        r"Readme !XXW\  Résumé.txt",
                        "clean",
                        "null",
                    ),
                ];
                let rows: Vec<String> = documents
                    .drain(..)
                    .map(|(id, owner, filename, status, deleted_at)| {
                        format!(
                            "({},{o},{o},'personal','material',{},'text/plain',100,gen_random_uuid(),{},{})",
                            q(&id),
                            q(filename),
                            q(status),
                            deleted_at,
                            o = q(owner),
                        )
                    })
                    .collect();
                db.sql(&format!(
                    "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,client_id,status,deleted_at)
                values {}",
                    rows.join(",")
                ))
                .await?;

                let term = r"!%_\  RÉSUMÉ";
                let page = read_discovery(&db, &teacher, &q(term)).await?;
                let items = page["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("items must be array"))?;
                let mut got_ids: Vec<String> = items
                    .iter()
                    .filter_map(|item| item["id"].as_str().map(str::to_owned))
                    .collect();
                got_ids.sort();
                let mut expected_ids = matches.to_vec();
                expected_ids.sort();
                assert_eq!(got_ids, expected_ids);

                let mut got_states: Vec<String> = items
                    .iter()
                    .filter_map(|item| item["status"].as_str().map(str::to_owned))
                    .collect();
                got_states.sort();
                let mut expected_states: Vec<String> =
                    states.iter().map(|s| (*s).to_owned()).collect();
                expected_states.sort();
                assert_eq!(got_states, expected_states);

                assert_eq!(
                    read_discovery(&db, &teacher, &q(r"!%_\ RÉSUMÉ")).await?["items"],
                    json!([])
                );
                let nfd_term: String = term.nfd().collect();
                assert_eq!(
                    read_discovery(&db, &teacher, &q(&nfd_term)).await?["items"],
                    json!([])
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Filters and cursors are validated; no client may call anonymously or mutate the organisation table",
            &mut checks,
            || async {
                let bad_args = [
                    "null".to_owned(),
                    "'x','','',null,'forged'".to_owned(),
                    "'','','',null,'',null,null,null,0".to_owned(),
                    "'','','',null,'',null,null,null,101".to_owned(),
                    format!("'','','',null,'',null,null,{}", q(&oldest)),
                    format!("'','','',null,'',null,'infinity',{}", q(&oldest)),
                    q(&"x".repeat(161)),
                ];
                for args in &bad_args {
                    let err = read_discovery(&db, &teacher, args)
                        .await
                        .expect_err(&format!("expected 22023 for args: {args}"));
                    assert!(err.matches("22023"), "{err}");
                }
                for signature in [
                    "public.document_discovery(text,text,text,uuid,text,uuid,timestamp with time zone,uuid,integer)",
                    "private.document_discovery(text,text,text,uuid,text,uuid,timestamp with time zone,uuid,integer)",
                    "public.save_document_organisation(uuid,jsonb,integer)",
                    "private.save_document_organisation(uuid,jsonb,integer)",
                ] {
                    assert_eq!(
                        db.sql(&format!(
                            "select has_function_privilege('anon',{},'execute')",
                            q(signature)
                        ))
                        .await?,
                        "f"
                    );
                }
                let err = db
                    .actor(&teacher, "select * from private.document_organisation")
                    .await
                    .expect_err("teacher cannot select private.document_organisation");
                assert!(
                    err.message.to_ascii_lowercase().contains("permission denied"),
                    "{err}"
                );
                let err = save_org(&db, &admin, &oldest, 0, &["Forged"], "Forged")
                    .await
                    .expect_err("admin cannot save organisation for teacher document");
                assert!(err.matches("42501"), "{err}");
                Ok(())
            },
        )
        .await?;

        check(
            "Own tags and virtual folders persist, filter the complete catalogue and never alter document bytes or scope",
            &mut checks,
            || async {
                let before = db
                    .sql(&format!(
                        "select to_jsonb(d) from public.documents d where id={}",
                        q(&oldest)
                    ))
                    .await?;
                // Case-insensitive duplicates keep a stable display spelling
                // across database locales.
                assert_eq!(
                    save_org(
                        &db,
                        &teacher,
                        &oldest,
                        0,
                        &[" Linux ", "linux", "%_"],
                        " Preparation "
                    )
                    .await?,
                    json!({ "tags": ["%_", "Linux"], "folder": "Preparation", "version": 1 })
                );
                let page = read_discovery(&db, &teacher, "'','linux','preparation'").await?;
                let row = &page["items"][0];
                assert_eq!(row["id"], oldest);
                assert_eq!(row["personal_version"], 1);
                assert_eq!(row["personal_tags"], json!(["%_", "Linux"]));
                assert_eq!(row["personal_folder"], "Preparation");
                assert_eq!(
                    read_discovery(&db, &teacher, "'','%_'").await?["items"][0]["id"],
                    oldest
                );
                assert_eq!(
                    read_discovery(&db, &peer, "'','linux','Preparation'").await?["items"]
                        .as_array()
                        .map(Vec::len),
                    Some(0)
                );
                assert_eq!(
                    read_discovery(&db, &admin, "'','linux','Preparation'").await?["items"]
                        .as_array()
                        .map(Vec::len),
                    Some(0)
                );
                assert_eq!(
                    db.sql(&format!(
                        "select to_jsonb(d) from public.documents d where id={}",
                        q(&oldest)
                    ))
                    .await?,
                    before
                );
                Ok(())
            },
        )
        .await?;

        check(
            "CAS concurrent writers have exactly one winner and stale drafts cannot overwrite the private row",
            &mut checks,
            || async {
                let (r1, r2) = tokio::join!(
                    save_org(&db, &teacher, &oldest, 1, &["Winner A"], "A"),
                    save_org(&db, &teacher, &oldest, 1, &["Winner B"], "B"),
                );
                let (ok_count, err) = match (r1, r2) {
                    (Ok(_), Err(e)) | (Err(e), Ok(_)) => (1_usize, e),
                    (Ok(_), Ok(_)) => panic!("expected exactly one CAS winner, both succeeded"),
                    (Err(e1), Err(e2)) => {
                        panic!("expected one CAS winner, both failed: {e1}; {e2}")
                    }
                };
                assert_eq!(ok_count, 1);
                assert!(err.matches("PT409"), "expected PT409, got {err}");

                let err = save_org(&db, &teacher, &oldest, 1, &["Stale"], "Stale")
                    .await
                    .expect_err("stale CAS version rejected");
                assert!(err.matches("PT409"), "{err}");

                let long_tag = "x".repeat(61);
                let long_folder = "x".repeat(81);
                let invalid_payloads = [
                    json!({ "tags": ["x"], "folder": "x", "user_id": peer }),
                    json!({ "tags": [long_tag], "folder": "" }),
                    json!({ "tags": [], "folder": long_folder }),
                    json!({ "tags": [], "folder": "bad\nfolder" }),
                    json!({ "tags": "forged", "folder": "" }),
                ];
                for payload in invalid_payloads {
                    db.actor(
                        &teacher,
                        &format!(
                            "select public.save_document_organisation({},{}::jsonb,2)",
                            q(&oldest),
                            q(&payload.to_string()),
                        ),
                    )
                    .await
                    .expect_err("invalid save_document_organisation payload must reject");
                }
                assert_eq!(
                    save_org(&db, &teacher, &oldest, 2, &[], "").await?["version"],
                    3
                );
                assert_eq!(
                    read_discovery(&db, &teacher, "'Old-needle','',''").await?["items"][0]["id"],
                    oldest
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Two readers of one shared file have independent private organisation; revoked access fails closed",
            &mut checks,
            || async {
                let job = random_uuid();
                let shared = random_uuid();
                db.sql(&format!(
                    "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values({},'Fictional shared metadata job','Fictional client','online','published',100,'EUR','fixed_total',100,'Fictional terms');insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,client_id) values({},{t},{t},'job_before','material',{},'Shared course.txt','text/plain',100,gen_random_uuid())",
                    q(&job),
                    q(&shared),
                    q(&job),
                    t = q(&teacher),
                ))
                .await?;
                save_org(&db, &teacher, &shared, 0, &["PRIVATE-A"], "Teacher A").await?;
                save_org(&db, &peer, &shared, 0, &["PRIVATE-B"], "Teacher B").await?;
                assert_eq!(
                    read_discovery(&db, &peer, &format!("'','',null,null,'',{}", q(&job))).await?
                        ["items"][0]["id"],
                    shared
                );
                assert_eq!(
                    read_discovery(&db, &teacher, "'Shared course'").await?["items"][0]
                        ["personal_folder"],
                    "Teacher A"
                );
                assert_eq!(
                    read_discovery(&db, &peer, "'Shared course'").await?["items"][0]
                        ["personal_folder"],
                    "Teacher B"
                );
                assert_eq!(
                    read_discovery(&db, &admin, "'Shared course'").await?["items"][0]
                        ["personal_tags"],
                    json!([])
                );
                db.sql(&format!("update public.jobs set status='draft' where id={}", q(&job)))
                    .await?;
                assert_eq!(
                    read_discovery(&db, &peer, "'','PRIVATE-B','Teacher B'").await?["items"],
                    json!([])
                );
                assert_eq!(
                    read_discovery(&db, &peer, "'Shared course'").await?["items"],
                    json!([])
                );
                let err = save_org(&db, &peer, &shared, 1, &["Still private"], "Teacher B")
                    .await
                    .expect_err("revoked access must fail closed on save");
                assert!(err.matches("42501"), "{err}");

                db.actor(
                    &teacher,
                    &format!(
                        "select public.rename_document({},'Renamed-handout.txt',false)",
                        q(&oldest)
                    ),
                )
                .await?;
                db.actor(
                    &teacher,
                    &format!(
                        "select public.rename_document({},'Old-needle-%_handout.txt',true)",
                        q(&oldest)
                    ),
                )
                .await?;
                assert_eq!(
                    read_discovery(&db, &teacher, "'Renamed-handout'").await?["items"],
                    json!([])
                );
                assert_eq!(
                    db.sql(&format!(
                        "select original_name from public.documents where id={}",
                        q(&oldest)
                    ))
                    .await?,
                    "Renamed-handout.txt"
                );
                let err = save_org(&db, &teacher, &oldest, 3, &[], "Archive")
                    .await
                    .expect_err("deleted document cannot save organisation");
                assert!(err.matches("42501"), "{err}");
                db.sql(&format!(
                    "update public.profiles set active=false where id={}",
                    q(&peer)
                ))
                .await?;
                let err = read_discovery(&db, &peer, "")
                    .await
                    .expect_err("inactive profile cannot call document_discovery");
                assert!(err.matches("42501"), "{err}");
                Ok(())
            },
        )
        .await?;

        println!("{checks} file discovery PostgreSQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_files_discovery failed");
}

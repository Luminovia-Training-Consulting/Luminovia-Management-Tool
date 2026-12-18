//! Ported from `scripts/operational-forward-db-tests.mjs`.
//! Verifies notification composition, grants and upgrades against the installed course registry.

use serde_json::{Value, json};

use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{QaError, migration_names, random_uuid};

const SUFFIX: &str = "_operational_module_notification_handover_integration.sql";

fn migration_sources() -> Result<(Vec<&'static str>, &'static str), QaError> {
    let files: Vec<&'static str> = migration_names()?
        .into_iter()
        .filter(|name| name.ends_with(".sql"))
        .collect();
    let integration: Vec<&'static str> = files
        .iter()
        .copied()
        .filter(|name| name.ends_with(SUFFIX))
        .collect();
    assert_eq!(integration.len(), 1);
    Ok((files, integration[0]))
}

async fn resolve_notification(
    db: &TestDatabase,
    who: &str,
    kind: &str,
    id: &str,
    aal: &str,
) -> Result<(Value, Value), QaError> {
    db.sql(&format!(
        "insert into public.notifications(user_id,kind,resource_id) values({},{},{}) on conflict do nothing",
        q(who),
        q(kind),
        q(id),
    ))
    .await?;
    let notice = db
        .sql(&format!(
            "select id from public.notifications where user_id={} and kind={} and resource_id={}",
            q(who),
            q(kind),
            q(id),
        ))
        .await?;
    let inbox_raw = db
        .actor_with_aal(
            who,
            aal,
            "select public.notification_inbox(false,null,null,100)",
        )
        .await?;
    let inbox: Value = serde_json::from_str(&inbox_raw)?;
    let item = inbox["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|entry| entry["id"].as_str() == Some(&notice))
        })
        .expect("The caller's actual inbox row must be returned");
    Ok((item["href"].clone(), item["title"].clone()))
}

#[tokio::test]
async fn db_operational_forward() {
    if !crate::qa::require_portal_test_mode("db_operational_forward") {
        return;
    }

    let (files, integration) = migration_sources().expect("migration sources");
    let mut checks: usize = 0;

    for upgrade in [false, true] {
        let before = files
            .iter()
            .copied()
            .rfind(|name| *name < integration)
            .expect("preceding migration before integration");
        let prefix = if upgrade {
            "operational_forward_upgrade"
        } else {
            "operational_forward_fresh"
        };
        let options = if upgrade {
            TestDatabaseOptions::migrations_through(&before[..14])
        } else {
            TestDatabaseOptions::default()
        };

        let delta = with_test_database(prefix, options, |db| async move {
            let mut local_checks: usize = 0;
            let combined = db
                .sql("select to_regprocedure('private.course_notification_target(text,uuid)') is not null")
                .await?
                == "t";
            let mode = format!(
                "{}/{}",
                if upgrade { "upgrade" } else { "fresh" },
                if combined {
                    "course-registry"
                } else {
                    "independent"
                }
            );
            let owner = random_uuid();
            let target = random_uuid();
            let outsider = random_uuid();
            let admin = random_uuid();

            let users_values = [&owner, &target, &outsider, &admin]
                .iter()
                .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            let user_ids_q = [&owner, &target, &outsider, &admin]
                .iter()
                .map(|id| q(id))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into auth.users(id,email) values {users_values};insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'client'),({},'admin');update public.profiles set active=true where id in ({user_ids_q});",
                q(&owner),
                q(&target),
                q(&outsider),
                q(&admin),
            ))
            .await?;

            let organisation = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let job = random_uuid();
            let claim = random_uuid();
            let session = random_uuid();
            let allocation = random_uuid();

            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional notification organisation');insert into public.course_templates(id,title) values({},'Fictional composed course');insert into public.course_runs(id,template_id,organisation_id,published,delivery_type,venue) values({},{},{},true,'online','https://meeting.example.invalid/class');insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,amount,total_amount,currency,rate_unit,terms) values({},{},'Fictional composed assignment','Fictional notification organisation','online','filled','https://meeting.example.invalid/class',100.01,100.01,'EUR','fixed_total','Fictional accepted terms');insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values({},{},'2048-01-02T08:00Z','2048-01-02T09:00Z');insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at) values({},{},'2048-01-02T08:00Z','2048-01-02T09:00Z');insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version) values({},{},{},{},100.01,100.01,'EUR','fixed_total','Fictional accepted terms',1);insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values({},{},{},'2048-01-02T08:00Z','2048-01-02T09:00Z');",
                q(&organisation),
                q(&template),
                q(&run),
                q(&template),
                q(&organisation),
                q(&job),
                q(&run),
                q(&session),
                q(&run),
                q(&job),
                q(&session),
                q(&claim),
                q(&job),
                q(&owner),
                q(&random_uuid()),
                q(&allocation),
                q(&claim),
                q(&owner),
            ))
            .await?;

            let task = random_uuid();
            let ticket = random_uuid();
            let event = random_uuid();
            let submission = random_uuid();
            let offer = random_uuid();

            db.sql(&format!(
                "insert into private.course_readiness_tasks(id,course_run_id,title,responsible_user_id) values({},{},'Fictional preparation task',{});insert into private.support_tickets(id,requester_id,category,title,description) values({},{},'technical','Fictional support question','Fictional isolated support context');insert into private.delivery_records(session_id,status,version) values({},'submitted',2);insert into private.delivery_submissions(id,session_id,revision,lecturer_id,outcome,time_zone,notes,correction_reason,scheduled_start,scheduled_end) values({},{},1,{},'cancelled','Europe/Berlin','Fictional cancellation evidence','','2048-01-02T08:00Z','2048-01-02T09:00Z');update private.delivery_records set latest_submission_id={} where session_id={};insert into private.delivery_events(id,session_id,submission_id,actor_id,action) values({},{},{},{},'submitted');insert into private.replacement_offers(id,original_claim_id,requested_by,reason,mode,job_version) select {},{},{},'Fictional replacement request','open',lifecycle_version from public.jobs where id={};",
                q(&task),
                q(&run),
                q(&owner),
                q(&ticket),
                q(&owner),
                q(&allocation),
                q(&submission),
                q(&allocation),
                q(&owner),
                q(&submission),
                q(&allocation),
                q(&event),
                q(&allocation),
                q(&submission),
                q(&owner),
                q(&offer),
                q(&claim),
                q(&owner),
                q(&job),
            ))
            .await?;

            let targets: [(&str, &str, String); 5] = [
                ("readiness_task", &task, format!("/readiness/{run}")),
                ("support_update", &ticket, format!("/support/{ticket}")),
                (
                    "delivery_submitted",
                    &event,
                    format!("/delivery?session={allocation}"),
                ),
                ("replacement_available", &offer, "/replacements".to_owned()),
                ("claim_confirmed", &claim, format!("/jobs/{job}")),
            ];

            let mut accepted: Option<(String, String)> = None;
            if combined {
                let replacement = random_uuid();
                let substitution = random_uuid();
                let quote_json =
                    serde_json::to_string(&json!({"title": "Fictional composed assignment"}))?;
                db.sql(&format!(
                    "insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,status) values({},{},{},{},100.01,100.01,'EUR','fixed_total','Fictional accepted terms',1,'cancelled');insert into private.job_substitutions(id,original_claim_id,job_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,expires_at,status) values({},{},{},{},{},{},'Fictional complete directed transfer',{}::jsonb,'fictional',now()+interval '1 day','pending');",
                    q(&replacement),
                    q(&job),
                    q(&target),
                    q(&random_uuid()),
                    q(&substitution),
                    q(&claim),
                    q(&job),
                    q(&target),
                    q(&owner),
                    q(&random_uuid()),
                    q(&quote_json),
                ))
                .await?;
                accepted = Some((substitution.clone(), replacement.clone()));
                if upgrade {
                    db.sql(&format!(
                        "update public.job_claims set status='cancelled' where id={};update private.job_substitutions set status='accepted',accepted_claim_id={},resolved_at=clock_timestamp() where id={};",
                        q(&claim),
                        q(&replacement),
                        q(&substitution),
                    ))
                    .await?;
                    assert_eq!(
                        db.sql(&format!(
                            "select status from private.replacement_offers where id={}",
                            q(&offer),
                        ))
                        .await?,
                        "open",
                        "The pre-integration mismatch must actually exist"
                    );
                }
            }

            if upgrade {
                // P2 histories can be delivered after the independent root forward
                // migration. Apply all remaining actual files in chronological order.
                db.upgrade_to_latest().await?;
            }

            // Check 1
            {
                for (kind, id, href) in &targets {
                    let (dest_href, dest_title) =
                        resolve_notification(&db, &owner, kind, id, "aal1").await?;
                    if combined && upgrade && *kind == "readiness_task" {
                        assert_eq!(dest_href, Value::Null);
                        assert_eq!(dest_title, json!(""));
                    } else {
                        assert_eq!(dest_href, json!(href), "{kind}");
                        assert!(
                            !dest_title.as_str().unwrap_or("").is_empty(),
                            "{kind}: expected non-empty title"
                        );
                    }
                    let eligible_for_public_offer = *kind == "replacement_available"
                        && db.sql(&format!(
                            "select private.replacement_eligible({},{})",
                            q(id),
                            q(&outsider),
                        ))
                        .await?
                            == "t";
                    let outsider_res =
                        resolve_notification(&db, &outsider, kind, id, "aal1").await?;
                    if eligible_for_public_offer {
                        assert_eq!(
                            outsider_res,
                            (json!("/replacements"), json!("Fictional composed assignment"))
                        );
                    } else {
                        assert_eq!(outsider_res, (Value::Null, json!("")));
                    }
                }
                for (kind, id, _) in &targets {
                    db.sql(&format!(
                        "insert into public.notifications(user_id,kind,resource_id) values({},{},{}) on conflict do nothing",
                        q(&owner),
                        q(kind),
                        q(id),
                    ))
                    .await?;
                }
                let inbox = db
                    .actor_json(&owner, "select public.notification_inbox()")
                    .await?;
                for (kind, _, href) in targets.iter().filter(|(k, _, _)| *k != "claim_confirmed") {
                    let item = inbox["items"]
                        .as_array()
                        .and_then(|items| items.iter().find(|n| n["kind"].as_str() == Some(*kind)))
                        .expect("inbox item for kind");
                    let expected_href = if combined && upgrade && *kind == "readiness_task" {
                        Value::Null
                    } else {
                        json!(href)
                    };
                    assert_eq!(item["href"], expected_href);
                }
                local_checks += 1;
                println!("PASS {mode}: all root targets and base fallback survive");
            }

            // Check 2
            {
                for (table, kind) in [
                    ("private.website_enquiries", "website_enquiry"),
                    ("private.assignment_change_requests", "assignment_change"),
                ] {
                    let id = random_uuid();
                    let installed = db
                        .sql(&format!("select to_regclass({}) is not null", q(table)))
                        .await?
                        == "t";
                    if !installed {
                        assert_eq!(
                            resolve_notification(&db, &admin, kind, &id, "aal1").await?,
                            (Value::Null, json!(""))
                        );
                        println!("  ABSENT {table}: exact-signature denial verified");
                        continue;
                    }
                    if kind == "website_enquiry" {
                        db.sql(&format!(
                            "insert into private.website_enquiries(id,sender_hash,submission_id,payload) values({},repeat('a',64),{},'{{}}'::jsonb)",
                            q(&id),
                            q(&random_uuid()),
                        ))
                        .await?;
                    } else {
                        let original_json =
                            serde_json::to_string(&json!({"title": "Fictional formal request"}))?;
                        db.sql(&format!(
                            "insert into private.assignment_change_requests(id,claim_id,requester_id,lecturer_id,reason,original,proposed,source_hash) values({},{},{},{},'Fictional formal request',{}::jsonb,'{{}}'::jsonb,'fictional')",
                            q(&id),
                            q(&claim),
                            q(&admin),
                            q(&owner),
                            q(&original_json),
                        ))
                        .await?;
                    }
                    let prefix_path = if kind == "website_enquiry" {
                        "/enquiries/"
                    } else {
                        "/changes/"
                    };
                    let expected_href = format!("{prefix_path}{id}");
                    assert_eq!(
                        resolve_notification(&db, &admin, kind, &id, "aal2").await?.0,
                        expected_href
                    );
                    assert_eq!(
                        resolve_notification(&db, &admin, kind, &id, "aal1").await?.0,
                        expected_href,
                        "Current permission grants the scoped link without an MFA assurance level"
                    );
                    assert_eq!(
                        resolve_notification(&db, &outsider, kind, &id, "aal1").await?,
                        (Value::Null, json!(""))
                    );
                }
                local_checks += 1;
                println!("PASS {mode}: optional P2 targets resolve or fail closed explicitly");
            }

            // Check 3
            {
                let functions = [
                    "private.notification_target(text,uuid)",
                    "private.notification_target_integrated_fallback(text,uuid)",
                    "private.reconcile_directed_marketplace_offer(uuid)",
                ];
                db.sql("create extension plpgsql_check with schema extensions")
                    .await?;
                for name in functions {
                    let language = db
                        .sql(&format!(
                            "select l.lanname from pg_catalog.pg_proc p join pg_catalog.pg_language l on l.oid=p.prolang where p.oid={}::regprocedure",
                            q(name),
                        ))
                        .await?;
                    if name == "private.notification_target(text,uuid)" {
                        assert!(
                            language == "sql" || language == "plpgsql",
                            "{name} must use SQL or PL/pgSQL"
                        );
                        if language == "sql" {
                            continue;
                        }
                    }
                    assert_eq!(language, "plpgsql", "{name}");
                    let diagnostics = db
                        .sql_json(&format!(
                            "select coalesce(jsonb_agg(to_jsonb(t)),'[]'::jsonb) from extensions.plpgsql_check_function_tb({}::regprocedure)t",
                            q(name),
                        ))
                        .await?;
                    assert_eq!(diagnostics, json!([]), "{name}");
                }
                for name in functions {
                    for role in ["anon", "authenticated", "service_role"] {
                        assert_eq!(
                            db.sql(&format!(
                                "select has_function_privilege({},{},'execute')",
                                q(role),
                                q(name),
                            ))
                            .await?,
                            "f"
                        );
                    }
                }
                if combined {
                    let diagnostics = db
                        .sql_json("select coalesce(jsonb_agg(to_jsonb(t)),'[]'::jsonb) from extensions.plpgsql_check_function_tb('private.reconcile_directed_marketplace_offer_trigger()'::regprocedure,relid=>'private.job_substitutions'::regclass)t")
                        .await?;
                    assert_eq!(diagnostics, json!([]));
                } else {
                    assert_eq!(
                        db.sql("select count(*) from pg_trigger where tgname='reconcile_directed_marketplace_offer'")
                            .await?,
                        "0"
                    );
                }
                local_checks += 1;
                println!(
                    "PASS {mode}: resolver language, fallback and reconciliation helpers are owner-only and PL/pgSQL implementations lint clean"
                );
            }

            // Check 4 (combined only)
            if combined {
                let (substitution, replacement) =
                    accepted.expect("combined fixture must initialize accepted substitution");
                if db
                    .sql("select to_regprocedure('public.set_company_premium(uuid,boolean,integer,uuid)') is not null")
                    .await?
                    == "t"
                {
                    db.actor(
                        &admin,
                        &format!(
                            "select public.set_company_premium({},true,0,{})",
                            q(&organisation),
                            q(&random_uuid()),
                        ),
                    )
                    .await?;
                }
                let work = random_uuid();
                let preparation = random_uuid();
                db.sql(&format!(
                    "insert into private.work_tasks(id,creator_id,assignee_id,scope,title,client_id,request_payload) values({},{},{},'private','Fictional smart task',{},'{{}}'::jsonb);insert into private.course_preparation_items(id,run_id,label,updated_by) values({},{},'Fictional course preparation',{});",
                    q(&work),
                    q(&owner),
                    q(&owner),
                    q(&random_uuid()),
                    q(&preparation),
                    q(&run),
                    q(&owner),
                ))
                .await?;
                assert_eq!(
                    resolve_notification(&db, &owner, "task_assigned", &work, "aal1")
                        .await?
                        .0,
                    format!("/workbench?task={work}")
                );
                assert_eq!(
                    resolve_notification(
                        &db,
                        &admin,
                        "course_preparation_updated",
                        &preparation,
                        "aal1",
                    )
                    .await?
                    .0,
                    format!("/courses/{run}/workspace")
                );
                assert_eq!(
                    resolve_notification(&db, &outsider, "task_assigned", &work, "aal1").await?,
                    (Value::Null, json!(""))
                );
                if !upgrade {
                    let claims = json!({
                        "sub": target,
                        "aal": "aal1",
                        "role": "authenticated",
                    })
                    .to_string();
                    db.sql(&format!(
                        "begin;set local request.jwt.claims={};update public.job_claims set status='cancelled' where id={};do $test$begin if (select status from private.replacement_offers where id={})<>'open' then raise exception 'Source cancellation prematurely closed marketplace';end if;end;$test$;update private.job_substitutions set status='accepted',accepted_claim_id={},resolved_at=clock_timestamp() where id={};rollback;",
                        q(&claims),
                        q(&claim),
                        q(&offer),
                        q(&replacement),
                        q(&substitution),
                    ))
                    .await?;
                    assert_eq!(
                        db.sql(&format!(
                            "select status||':'||version from private.replacement_offers where id={}",
                            q(&offer),
                        ))
                        .await?,
                        "open:1"
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*) from public.audit_events where action='replacement.superseded_by_directed_handover' and resource_id={}",
                            q(&offer),
                        ))
                        .await?,
                        "0"
                    );
                    db.sql(&format!(
                        "begin;set local request.jwt.claims={};update public.job_claims set status='cancelled' where id={};update private.job_substitutions set status='accepted',accepted_claim_id={},resolved_at=clock_timestamp() where id={};commit;",
                        q(&claims),
                        q(&claim),
                        q(&replacement),
                        q(&substitution),
                    ))
                    .await?;
                }
                assert_eq!(
                    db.sql(&format!(
                        "select status||':'||version from private.replacement_offers where id={}",
                        q(&offer),
                    ))
                    .await?,
                    "cancelled:2"
                );
                let audit = db
                    .sql_json(&format!(
                        "select jsonb_agg(to_jsonb(a)) from public.audit_events a where action='replacement.superseded_by_directed_handover' and resource_id={}",
                        q(&offer),
                    ))
                    .await?;
                let audit_arr = audit.as_array().expect("audit jsonb array");
                assert_eq!(audit_arr.len(), 1);
                assert_eq!(audit_arr[0]["actor_id"], target);
                assert_eq!(audit_arr[0]["details"]["migration_reconciliation"], upgrade);
                db.sql(&format!(
                    "select private.reconcile_directed_marketplace_offer({})",
                    q(&substitution),
                ))
                .await?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.audit_events where action='replacement.superseded_by_directed_handover' and resource_id={}",
                        q(&offer),
                    ))
                    .await?,
                    "1"
                );
                local_checks += 1;
                println!("PASS {mode}: smart targets and terminal directed reconciliation compose");
            }

            // Check 5
            {
                db.sql(&format!(
                    "update public.profiles set active=false where id={}",
                    q(&owner),
                ))
                .await?;
                for (kind, id, _) in &targets {
                    let err = resolve_notification(&db, &owner, kind, id, "aal1")
                        .await
                        .expect_err("expected 42501 after suspension");
                    assert!(err.matches("42501"), "expected 42501, got {err}");
                }
                if db
                    .sql("select to_regprocedure('private.email_category_enabled(uuid,text)') is not null")
                    .await?
                    == "t"
                {
                    for kind in [
                        "readiness_task",
                        "support_update",
                        "delivery_submitted",
                        "replacement_available",
                        "website_enquiry",
                        "assignment_change",
                    ] {
                        assert_eq!(
                            db.sql(&format!(
                                "select private.email_category_enabled({},{})",
                                q(&target),
                                q(kind),
                            ))
                            .await?,
                            if kind == "assignment_change" {
                                "t"
                            } else {
                                "f"
                            },
                            "{kind}"
                        );
                    }
                }
                local_checks += 1;
                println!(
                    "PASS {mode}: suspension denies inbox access and only assignment changes enable email among these events"
                );
            }

            Ok(local_checks)
        })
        .await
        .expect("db_operational_forward failed");
        checks += delta;
    }

    println!("\n{checks} operational forward-integration SQL groups passed.");
}

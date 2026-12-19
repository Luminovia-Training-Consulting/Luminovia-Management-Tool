//! Ported from `scripts/partial-replacement-db-tests.mjs`.
//! Historical cover and multi-lecturer rows remain readable after closing the old workflows.

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{random_uuid, read_migration_text};

#[allow(clippy::too_many_arguments)]
async fn replace_sessions(
    db: &TestDatabase,
    who: &str,
    claim: &str,
    version: &str,
    ids: &[&str],
    target: &str,
    fee: &str,
    key: &str,
) -> Result<Value, QaError> {
    let array_sql = format!(
        "array[{}]::uuid[]",
        ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",")
    );
    let args = [
        q(claim),
        version.to_owned(),
        array_sql,
        q(target),
        q(fee),
        q("Fictional reviewed cover agreement"),
        q("Fictional operational handover"),
        q(key),
    ]
    .join(",");
    db.actor_json(
        who,
        &format!("select public.replace_teaching_sessions({args})"),
    )
    .await
}

#[tokio::test]
async fn db_partial_replacement() {
    if !qa::require_portal_test_mode("db_partial_replacement") {
        return;
    }

    with_test_database(
        "partial_replacement",
        TestDatabaseOptions::migrations_through("20261207084557"),
        |db| async move {
            let manager = random_uuid();
            let owner = random_uuid();
            let target = random_uuid();
            let unrelated = random_uuid();
            let contract = random_uuid();
            let approval = random_uuid();
            let job = random_uuid();
            let claim = random_uuid();
            let already_past = random_uuid();
            let selected = random_uuid();
            let remaining = random_uuid();
            let organisation = random_uuid();
            let template = random_uuid();
            let course = random_uuid();
            let selected_course_slot = random_uuid();

            let identities = [
                (&manager, "management"),
                (&owner, "lecturer"),
                (&target, "lecturer"),
                (&unrelated, "lecturer"),
            ];
            let users_values = identities
                .iter()
                .map(|(id, _)| {
                    format!(
                        "({},{},now())",
                        q(id),
                        q(&format!("{id}@example.invalid"))
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            let roles_values = identities
                .iter()
                .map(|(id, role)| format!("({},{})", q(id), q(role)))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id,email,email_confirmed_at) values {users_values}; \
                 insert into public.user_roles(user_id,role) values {roles_values} on conflict do nothing;\n      \
                 insert into public.organisations(id,name) values ({org},'Fictional cover customer');\n      \
                 insert into public.course_templates(id,title) values ({tpl},'Fictional cover curriculum');\n      \
                 insert into public.course_runs(id,template_id,organisation_id,time_zone) values ({course},{tpl},{org},'Europe/Berlin');\
                 insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values ({job},{course},'Fictional mixed date course','Fictional customer','online','filled',600.00,'EUR','fixed_total',600.00,'Fictional source contract terms');\
                 insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values ({claim},{job},{owner},{idem},600.00,'EUR','fixed_total',600.00,'Fictional source contract terms',1);",
                org = q(&organisation),
                tpl = q(&template),
                course = q(&course),
                job = q(&job),
                claim = q(&claim),
                owner = q(&owner),
                idem = q(&random_uuid()),
            ))
            .await?;

            takeover_lecturer_fixtures(&db, &[&target], true).await?;

            let slots = [
                (&already_past, random_uuid(), -1_i64),
                (&selected, selected_course_slot.clone(), 10_i64),
                (&remaining, random_uuid(), 12_i64),
            ];
            for (slot, course_slot, days) in slots {
                let start = format!("now() + interval {}", q(&format!("{days} days")));
                db.sql(&format!(
                    "insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n      \
                     values ({cs},{course},{start},{start} + interval '3 hours');\
                     insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)\n          \
                     select {slot},{claim},{owner},starts_at,ends_at from public.course_sessions where id={cs};\
                     insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at) select {job},{cs},starts_at,ends_at from public.assignment_sessions where id={slot};",
                    cs = q(&course_slot),
                    course = q(&course),
                    start = start,
                    slot = q(slot),
                    claim = q(&claim),
                    owner = q(&owner),
                    job = q(&job),
                ))
                .await?;
            }

            let version = db
                .sql(&format!(
                    "select lifecycle_version from public.jobs where id={}",
                    q(&job)
                ))
                .await?;
            let options = db
                .actor_json(
                    &manager,
                    &format!("select public.partial_replacement_options({})", q(&claim)),
                )
                .await?;
            assert_eq!(options["currency"], "EUR");
            let session_ids: Vec<&str> = options["sessions"]
                .as_array()
                .ok_or_else(|| QaError::new("missing sessions array"))?
                .iter()
                .map(|slot| {
                    slot["id"]
                        .as_str()
                        .ok_or_else(|| QaError::new("missing slot id"))
                })
                .collect::<Result<_, _>>()?;
            assert_eq!(session_ids, vec![selected.as_str(), remaining.as_str()]);

            let err = db
                .actor(
                    &owner,
                    &format!("select public.partial_replacement_options({})", q(&claim)),
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                replace_sessions(
                    &db,
                    &manager,
                    &claim,
                    &version,
                    &[&already_past],
                    &target,
                    "220.42",
                    &random_uuid(),
                )
                .await?["status"],
                "unavailable"
            );
            let random_slot = random_uuid();
            assert_eq!(
                replace_sessions(
                    &db,
                    &manager,
                    &claim,
                    &version,
                    &[&random_slot],
                    &target,
                    "220.42",
                    &random_uuid(),
                )
                .await?["status"],
                "unavailable"
            );
            let err = replace_sessions(
                &db,
                &owner,
                &claim,
                &version,
                &[&selected],
                &target,
                "220.42",
                &random_uuid(),
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "insert into public.contracts(id,user_id,status,effective_from,version) values ({contract},{owner},'draft',now(),1);\n    \
                 insert into private.invoice_series_approvals(id,claim_id,contract_id,contract_version,kind,currency,gross_amount,credit_amount,due_on,basis,note,approved_by,client_id)\n    \
                 values ({approval},{claim},{contract},1,'interim','EUR',100,0,current_date + 30,'{{}}','Fictional invoice reservation',{manager},{client_id});",
                contract = q(&contract),
                owner = q(&owner),
                approval = q(&approval),
                claim = q(&claim),
                manager = q(&manager),
                client_id = q(&random_uuid()),
            ))
            .await?;

            assert_eq!(
                replace_sessions(
                    &db,
                    &manager,
                    &claim,
                    &version,
                    &[&selected],
                    &target,
                    "220.42",
                    &random_uuid(),
                )
                .await?["status"],
                "unavailable"
            );
            assert_eq!(
                db.sql(&format!(
                    "select gross_amount::text from private.invoice_series_approvals where id={} and revoked_at is null",
                    q(&approval)
                ))
                .await?,
                "100.00"
            );
            db.sql(&format!(
                "update private.invoice_series_approvals set revoked_at=now(),revoked_by={},revocation_note='Fictional reservation withdrawal' where id={}",
                q(&manager),
                q(&approval),
            ))
            .await?;

            db.sql(&format!(
                "insert into public.personal_events(user_id,title,starts_at,ends_at) select {},'Fictional private booking',starts_at,ends_at from public.assignment_sessions where id={}",
                q(&target),
                q(&selected),
            ))
            .await?;
            assert_eq!(
                replace_sessions(
                    &db,
                    &manager,
                    &claim,
                    &version,
                    &[&selected],
                    &target,
                    "220.42",
                    &random_uuid(),
                )
                .await?["status"],
                "conflict"
            );
            assert_eq!(
                db.sql(&format!(
                    "select (released_at is null)::text from public.assignment_sessions where id={}",
                    q(&selected)
                ))
                .await?,
                "true"
            );
            assert_eq!(
                db.sql("select count(*) from private.partial_teaching_replacements")
                    .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where user_id in ({},{}) and kind in ('partial_teaching_replacement','claim_confirmed')",
                    q(&owner),
                    q(&target),
                ))
                .await?,
                "0"
            );
            db.sql(&format!(
                "delete from public.personal_events where user_id={}",
                q(&target)
            ))
            .await?;

            let key = random_uuid();
            let selected_ids = [selected.as_str()];
            let (res_a, res_b) = tokio::join!(
                replace_sessions(&db, &manager, &claim, &version, &selected_ids, &target, "220.42", &key),
                replace_sessions(&db, &manager, &claim, &version, &selected_ids, &target, "220.42", &key),
            );
            let result = res_a?;
            let replay = res_b?;
            assert_eq!(result, replay);
            assert_eq!(result["status"], "confirmed");

            let err = replace_sessions(
                &db,
                &manager,
                &claim,
                &version,
                &[&selected],
                &target,
                "221.42",
                &key,
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            let kept = db
                .sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(&claim)
                ))
                .await?;
            assert_eq!(kept, "2");
            assert_eq!(
                db.sql(&format!(
                    "select total_amount::text from public.job_claims where id={}",
                    q(&claim)
                ))
                .await?,
                "600.00"
            );
            let result_claim_id = result["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing result.claim_id"))?;
            let result_job_id = result["job_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing result.job_id"))?;
            let cover = db
                .sql(&format!(
                    "select total_amount::text from public.job_claims where id={}",
                    q(result_claim_id)
                ))
                .await?;
            assert_eq!(cover, "220.42");
            assert_eq!(
                db.sql(&format!(
                    "select j.course_run_id::text || '/' || s.course_session_id::text\n      from public.job_sessions s join public.jobs j on j.id=s.job_id where j.id={}",
                    q(result_job_id)
                ))
                .await?,
                format!("{course}/{selected_course_slot}")
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions s join public.assignment_sessions o on s.starts_at=o.starts_at and s.ends_at=o.ends_at where s.claim_id={} and o.id={} and s.released_at is null",
                    q(result_claim_id),
                    q(&selected),
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where user_id in ({},{}) and kind in ('partial_teaching_replacement','claim_confirmed')",
                    q(&owner),
                    q(&target),
                ))
                .await?,
                "2"
            );

            // The signed cover fills the original teaching position without raising the course demand.
            let report_raw = db
                .actor_with_aal(
                    &manager,
                    "aal2",
                    "select public.training_control_center(current_date+9,current_date+14)",
                )
                .await?;
            let report: Value = serde_json::from_str(&report_raw)?;
            assert_eq!(report["operations"]["assigned_minutes"].as_f64(), Some(360.0), "{report}");
            assert_eq!(report["operations"]["unassigned_minutes"].as_f64(), Some(0.0));
            assert_eq!(report["operations"]["partly_staffed"], 0);

            let lifecycle = db
                .actor_json(
                    &manager,
                    &format!("select public.job_lifecycle({})", q(&job)),
                )
                .await?;
            let replaceable = lifecycle["partial_replaceable_claim_ids"]
                .as_array()
                .ok_or_else(|| QaError::new("missing partial_replaceable_claim_ids"))?;
            assert!(replaceable.iter().any(|id| id == &Value::String(claim.clone())));

            let legacy = random_uuid();
            db.sql(&format!(
                "insert into public.jobs(\n      id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,capacity,capacity_basis\n    ) values ({legacy},'Fictional former order','Fictional customer','online','published',100,'EUR','fixed_total',100,\n      'Fictional historical agreement',3,'per_position');\n    \
                 insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)\n    \
                 values ({legacy},{owner},{k1},100,'EUR','fixed_total',100,'Fictional historical agreement',1),\n      \
                 ({legacy},{target},{k2},100,'EUR','fixed_total',100,'Fictional historical agreement',1);\n    \
                 insert into public.job_sessions(job_id,starts_at,ends_at)\n    \
                 values ({legacy},clock_timestamp()+interval '20 days',clock_timestamp()+interval '20 days 3 hours');\n    \
                 insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)\n    \
                 select claim.id,claim.lecturer_id,slot.starts_at,slot.ends_at\n    \
                 from public.job_claims claim join public.job_sessions slot on slot.job_id=claim.job_id\n    \
                 where claim.job_id={legacy};",
                legacy = q(&legacy),
                owner = q(&owner),
                k1 = q(&random_uuid()),
                target = q(&target),
                k2 = q(&random_uuid()),
            ))
            .await?;

            let old_rows = db
                .sql(&format!(
                    "select jsonb_agg(to_jsonb(claim) order by claim.id)\n    from public.job_claims claim where job_id={}",
                    q(&legacy)
                ))
                .await?;
            db.sql(read_migration_text(
                "20261207101200_single_lecturer_assignment.sql",
            )?)
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select jsonb_agg(to_jsonb(claim) order by claim.id)\n    from public.job_claims claim where job_id={}",
                    q(&legacy)
                ))
                .await?,
                old_rows
            );

            let migrated = db
                .actor_json(
                    &manager,
                    &format!("select public.job_lifecycle({})", q(&legacy)),
                )
                .await?;
            assert_eq!(migrated["capacity"], 2);
            assert_eq!(migrated["confirmed_count"], 2);
            assert_eq!(migrated["open_positions"], 0);
            assert_eq!(migrated["can_set_capacity"], false);

            let err = db
                .sql(&format!(
                    "insert into public.job_claims(\n      job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version\n    ) values ({},{},{},100,'EUR','fixed_total',100,'Fictional historical agreement',1)",
                    q(&legacy),
                    q(&unrelated),
                    q(&random_uuid()),
                ))
                .await
                .expect_err("expected 23514");
            assert!(err.matches("23514"), "{err}");

            let released = db
                .sql(&format!(
                    "select id from public.job_claims where job_id={} and lecturer_id={}",
                    q(&legacy),
                    q(&owner)
                ))
                .await?;
            assert_eq!(
                db.actor(
                    &manager,
                    &format!(
                        "select public.cancel_job_assignment({},\n    'Fictional historical booking cancelled',{})",
                        q(&released),
                        q(&random_uuid()),
                    ),
                )
                .await?,
                released
            );

            let after_release = db
                .actor_json(
                    &manager,
                    &format!("select public.job_lifecycle({})", q(&legacy)),
                )
                .await?;
            assert_eq!(after_release["capacity"], 1);
            assert_eq!(after_release["confirmed_count"], 1);
            assert_eq!(after_release["open_positions"], 0);
            assert_eq!(
                db.sql(&format!(
                    "select status from public.jobs where id={}",
                    q(&legacy)
                ))
                .await?,
                "published"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.partial_teaching_replacements where source_claim_id={}",
                    q(&claim)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select total_amount::text from public.job_claims where id={}",
                    q(result_claim_id)
                ))
                .await?,
                cover
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                    q(&claim)
                ))
                .await?,
                kept
            );

            let err = replace_sessions(
                &db,
                &manager,
                &claim,
                &version,
                &[&remaining],
                &target,
                "220.42",
                &random_uuid(),
            )
            .await
            .expect_err("expected 42883");
            assert!(err.matches("42883"), "{err}");

            println!(
                "PASS historical cover and multi-lecturer bookings survive single-lecturer migration with receipts and fees intact"
            );
            Ok(())
        },
    )
    .await
    .expect("db_partial_replacement failed");
}

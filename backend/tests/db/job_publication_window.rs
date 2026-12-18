//! Ported from `scripts/job-publication-window-db-tests.mjs`.
//! Exercise the existing claim authority and real reviewed scheduler on isolated PostgreSQL.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select to_jsonb(public.{name}({args}))"))
        .await
}

async fn projection(db: &TestDatabase, admin: &str, id: &str) -> Result<Value, QaError> {
    rpc(db, admin, "job_publication_plan", &q(id)).await
}

async fn action(
    db: &TestDatabase,
    who: &str,
    id: &str,
    act: &str,
    version: i64,
    payload: &Value,
    key: &str,
) -> Result<Value, QaError> {
    let payload_str = serde_json::to_string(payload)?;
    rpc(
        db,
        who,
        "job_publication_action",
        &format!(
            "{},{},{version},{},{}::jsonb",
            q(id),
            q(act),
            q(key),
            q(&payload_str)
        ),
    )
    .await
}

async fn owns_offer(db: &TestDatabase, who: &str, job: &str) -> Result<bool, QaError> {
    let rows = rpc(db, who, "job_offers", "").await?;
    let arr = rows
        .as_array()
        .ok_or_else(|| QaError::new("job_offers must return an array"))?;
    Ok(arr.iter().any(|row| row["id"].as_str() == Some(job)))
}

#[tokio::test]
async fn db_job_publication_window() {
    if !qa::require_portal_test_mode("db_job_publication_window") {
        return;
    }

    with_default_test_database("job_publication_window", |db| async move {
        let admin = random_uuid();
        let guest = random_uuid();
        let invitee = random_uuid();
        let outsider = random_uuid();
        let cancelled = random_uuid();
        let priority = random_uuid();
        let unclaimed_priority = random_uuid();
        let deferred = random_uuid();
        let stale = random_uuid();
        let private_only = random_uuid();
        let revoked_plan = random_uuid();
        let reviewer = random_uuid();

        let lecturers = [&invitee, &outsider, &cancelled];
        let jobs = [
            &priority,
            &unclaimed_priority,
            &deferred,
            &stale,
            &private_only,
            &revoked_plan,
        ];

        let user_values = [&admin, &guest, &reviewer]
            .into_iter()
            .chain(lecturers)
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let lecturer_roles = lecturers
            .iter()
            .map(|id| format!("({},'lecturer')", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        let job_values = jobs
            .iter()
            .map(|id| {
                format!(
                    "({},'Fictional priority offer','Fictional College','online','draft',100,100,'EUR','fixed_total','Fictional assignment terms',1,'per_position','2040-01-03T01:00Z',{})",
                    q(id),
                    q(&admin)
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let session_values = jobs
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let day = index + 4;
                format!(
                    "({},'2040-01-0{day}T09:00Z','2040-01-0{day}T10:00Z')",
                    q(id)
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {user_values};\
             insert into public.user_roles(user_id,role) values ({},'admin'),({},'participant'),({},'management'),{lecturer_roles};\
             insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,capacity,capacity_basis,claim_deadline,created_by) values {job_values};\
             insert into public.job_sessions(job_id,starts_at,ends_at) values {session_values};",
            q(&admin),
            q(&guest),
            q(&reviewer),
        ))
        .await?;

        let request = random_uuid();
        let plan = json!({
            "audience": "priority",
            "opens_at": null,
            "selection_ends_at": "2040-01-02T00:00:00Z",
            "lecturer_ids": [invitee, cancelled],
        });

        let candidates = rpc(&db, &admin, "job_publication_candidates", &q(&priority)).await?;
        assert_eq!(
            candidates.as_array().map(Vec::len),
            Some(3),
            "expected 3 candidates"
        );
        let guest_err = rpc(&db, &guest, "job_publication_candidates", &q(&priority))
            .await
            .expect_err("expected 42501 for guest");
        assert!(guest_err.matches("42501"), "{guest_err}");

        let first = action(&db, &admin, &priority, "schedule", 1, &plan, &request).await?;
        assert_eq!(first["state"], "active");
        assert_eq!(
            action(&db, &admin, &priority, "schedule", 1, &plan, &request).await?,
            first
        );

        let mut modified_plan = plan.clone();
        modified_plan["lecturer_ids"] = json!([invitee]);
        let conflict_err = action(&db, &admin, &priority, "schedule", 1, &modified_plan, &request)
            .await
            .expect_err("expected 22023 on modified idempotent request");
        assert!(conflict_err.matches("22023"), "{conflict_err}");

        assert!(owns_offer(&db, &invitee, &priority).await?);
        assert!(!owns_offer(&db, &outsider, &priority).await?);
        let outsider_claim = rpc(
            &db,
            &outsider,
            "claim_job",
            &format!("{},{},1", q(&priority), q(&random_uuid())),
        )
        .await?;
        assert_eq!(outsider_claim["status"], "not_eligible");

        let first_version = first["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("first.version must be i64"))?;
        let removed = action(
            &db,
            &admin,
            &priority,
            "cancel_invitation",
            first_version,
            &json!({ "lecturer_id": cancelled }),
            &random_uuid(),
        )
        .await?;
        let cancelled_row = removed["invitees"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"].as_str() == Some(&cancelled)))
            .ok_or_else(|| QaError::new("missing cancelled invitee row"))?;
        assert_eq!(cancelled_row["status"], "cancelled");
        assert!(!owns_offer(&db, &cancelled, &priority).await?);

        takeover_lecturer_fixtures(&db, &[&invitee], true).await?;
        let invitee_claim = rpc(
            &db,
            &invitee,
            "claim_job",
            &format!("{},{},1", q(&priority), q(&random_uuid())),
        )
        .await?;
        assert_eq!(invitee_claim["status"], "confirmed");

        // Only an unclaimed priority offer remains available after wider release.
        assert_eq!(
            action(
                &db,
                &admin,
                &unclaimed_priority,
                "schedule",
                1,
                &plan,
                &random_uuid()
            )
            .await?["state"],
            "active"
        );
        assert!(!owns_offer(&db, &outsider, &unclaimed_priority).await?);

        let deferred_input = json!({
            "audience": "marketplace",
            "opens_at": "2039-12-30T09:00:00Z",
            "selection_ends_at": null,
            "lecturer_ids": [],
        });
        let scheduled = action(
            &db,
            &admin,
            &deferred,
            "schedule",
            1,
            &deferred_input,
            &random_uuid(),
        )
        .await?;
        assert_eq!(scheduled["state"], "scheduled");
        assert!(!owns_offer(&db, &outsider, &deferred).await?);
        let scheduled_version = scheduled["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("scheduled.version must be i64"))?;
        let early_err = rpc(
            &db,
            &admin,
            "manage_job_offer",
            &format!(
                "{},'published',{scheduled_version},{},'{{}}'::jsonb",
                q(&deferred),
                q(&random_uuid())
            ),
        )
        .await
        .expect_err("the ordinary action cannot release a future reviewed plan early");
        assert!(early_err.matches("22023"), "{early_err}");

        action(
            &db,
            &admin,
            &stale,
            "schedule",
            1,
            &deferred_input,
            &random_uuid(),
        )
        .await?;
        db.sql(&format!(
            "update public.jobs set title = 'Fictional changed assignment' where id = {};\
             update private.job_publication_plans set opens_at = clock_timestamp() - interval '1 minute' \
             where job_id in ({},{});\
             update private.job_publication_plans set opens_at = clock_timestamp() - interval '2 minutes', \
               selection_ends_at = clock_timestamp() - interval '1 minute' \
             where job_id in ({},{});",
            q(&stale),
            q(&deferred),
            q(&stale),
            q(&priority),
            q(&unclaimed_priority),
        ))
        .await?;

        let worker_err = db
            .actor(&admin, "select private.run_scheduled_job_publications()")
            .await
            .expect_err("expected 42501 when admin invokes private worker");
        assert!(worker_err.matches("42501"), "{worker_err}");
        assert_eq!(
            db.sql("select private.run_scheduled_job_publications()")
                .await?,
            "3"
        );
        assert_eq!(projection(&db, &admin, &stale).await?["state"], "blocked");
        assert!(!owns_offer(&db, &outsider, &stale).await?);
        assert_eq!(
            projection(&db, &admin, &deferred).await?["state"],
            "released"
        );
        assert!(owns_offer(&db, &outsider, &deferred).await?);
        assert_eq!(
            projection(&db, &admin, &priority).await?["state"],
            "released"
        );
        assert!(!owns_offer(&db, &outsider, &priority).await?);
        assert_eq!(
            projection(&db, &admin, &unclaimed_priority).await?["state"],
            "released"
        );
        assert!(owns_offer(&db, &outsider, &unclaimed_priority).await?);
        assert_eq!(
            db.sql("select private.run_scheduled_job_publications()")
                .await?,
            "0",
            "a second worker pass performs no duplicate operations"
        );

        let mut to_cancel_plan = plan.clone();
        to_cancel_plan["audience"] = json!("selected");
        to_cancel_plan["opens_at"] = deferred_input["opens_at"].clone();
        let to_cancel = action(
            &db,
            &admin,
            &private_only,
            "schedule",
            1,
            &to_cancel_plan,
            &random_uuid(),
        )
        .await?;
        let to_cancel_version = to_cancel["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("to_cancel.version must be i64"))?;
        let cancellation = action(
            &db,
            &admin,
            &private_only,
            "cancel",
            to_cancel_version,
            &json!({}),
            &random_uuid(),
        )
        .await?;
        assert_eq!(cancellation["state"], "cancelled");

        let mut private_plan = plan.clone();
        private_plan["audience"] = json!("selected");
        let cancellation_version = cancellation["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("cancellation.version must be i64"))?;
        let private_result = action(
            &db,
            &admin,
            &private_only,
            "schedule",
            cancellation_version,
            &private_plan,
            &random_uuid(),
        )
        .await?;
        assert_eq!(private_result["state"], "active");

        db.sql(&format!(
            "update private.job_publication_plans set opens_at = clock_timestamp() - interval '2 minutes', \
             selection_ends_at = clock_timestamp() - interval '1 minute' where job_id = {};",
            q(&private_only),
        ))
        .await?;
        db.sql("select private.run_scheduled_job_publications()")
            .await?;
        assert_eq!(
            projection(&db, &admin, &private_only).await?["state"],
            "expired"
        );
        assert!(!owns_offer(&db, &invitee, &private_only).await?);
        assert!(!owns_offer(&db, &outsider, &private_only).await?);

        action(
            &db,
            &reviewer,
            &revoked_plan,
            "schedule",
            1,
            &deferred_input,
            &random_uuid(),
        )
        .await?;
        db.sql(&format!(
            "delete from public.user_roles where user_id = {} and role = 'management';\
             update private.job_publication_plans set opens_at = clock_timestamp() - interval '1 minute' \
             where job_id = {};",
            q(&reviewer),
            q(&revoked_plan),
        ))
        .await?;
        assert_eq!(
            db.sql("select private.run_scheduled_job_publications()")
                .await?,
            "0"
        );
        assert_eq!(
            projection(&db, &admin, &revoked_plan).await?["state"],
            "blocked",
            "the worker rechecks reviewer authority"
        );
        assert!(!owns_offer(&db, &outsider, &revoked_plan).await?);

        // An older request transaction may be resumed after a cutoff. The confirmed
        // allocation must use the current time, including on an already-open offer.
        takeover_lecturer_fixtures(&db, &[&outsider], true).await?;
        let timing_claims = json!({
            "sub": outsider,
            "role": "authenticated",
            "aal": "aal1",
        })
        .to_string();
        let timing_raw = db
            .sql(&format!(
                "begin;\n\
                 update public.jobs set claim_deadline = clock_timestamp() + interval '200 milliseconds'\n\
                 where id={};\n\
                 set local role authenticated;\n\
                 set local request.jwt.claims={};\n\
                 select pg_sleep(0.25);\n\
                 select public.claim_job({},{},1);\n\
                 commit;",
                q(&deferred),
                q(&timing_claims),
                q(&deferred),
                q(&random_uuid()),
            ))
            .await?;
        let timing: Value = serde_json::from_str(timing_raw.trim())?;
        assert_eq!(timing["status"], "unavailable");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id={}",
                q(&deferred)
            ))
            .await?,
            "0"
        );

        println!("Reviewed publication window SQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_job_publication_window failed");
}

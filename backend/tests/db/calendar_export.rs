//! Ported from `scripts/calendar-export-db-tests.mjs`.
//! Real PostgreSQL checks for owner-only personal events, export projections,
//! boundary/count limits, and account suspension enforcement.

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    contracts::assert_lms_response,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

const STARTS: &str = "2026-10-25T00:30:00Z";
const ENDS: &str = "2026-10-25T01:30:00Z";
const FROM: &str = "2026-10-01T00:00:00Z";
const UNTIL: &str = "2026-11-01T00:00:00Z";

async fn export_for(
    db: &TestDatabase,
    who: &str,
    include: bool,
    start: &str,
    end: &str,
) -> Result<Value, QaError> {
    let result = db
        .actor_json(
            who,
            &format!(
                "select public.export_my_calendar({},{},{include})",
                q(start),
                q(end),
            ),
        )
        .await?;
    assert_lms_response("export_my_calendar", &result)?;
    Ok(result)
}

async fn create_assignment(
    db: &TestDatabase,
    who: &str,
    cancelled: bool,
    released: bool,
) -> Result<String, QaError> {
    let job = random_uuid();
    let claim = random_uuid();
    let session = random_uuid();
    let status = if cancelled { "cancelled" } else { "confirmed" };
    let released_at = if released { "now()" } else { "null" };
    db.sql(&format!(
        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms) values({},'Fictional DST course','Fictional Client','online','filled',100,'EUR','fixed_total',100,'Private accepted deal');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version) values({},{},{},{},{},100,'EUR','fixed_total',100,'Private accepted deal',1);
      insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at,released_at) values({},{},{},{},{},{});",
        q(&job),
        q(&claim),
        q(&job),
        q(who),
        q(&random_uuid()),
        q(status),
        q(&session),
        q(&claim),
        q(who),
        q(STARTS),
        q(ENDS),
        released_at,
    ))
    .await?;
    Ok(session)
}

fn extract_ids(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .expect("export array")
        .iter()
        .map(|e| e["id"].as_str().expect("event id"))
        .collect()
}

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected error matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

#[tokio::test]
async fn db_calendar_export() {
    if !qa::require_portal_test_mode("db_calendar_export") {
        return;
    }

    with_default_test_database("calendar_export", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();

        let user_rows = [&teacher, &peer, &admin]
            .iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{})", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email)
               values {user_rows};
    insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin');",
            q(&teacher),
            q(&peer),
            q(&admin),
        ))
        .await?;

        let own = create_assignment(&db, &teacher, false, false).await?;
        create_assignment(&db, &peer, false, false).await?;
        let cancelled = create_assignment(&db, &teacher, true, true).await?;

        let private_id = random_uuid();
        db.sql(&format!(
            "insert into public.personal_events(id,user_id,title,starts_at,ends_at,time_zone) values
    ({},{},'Private appointment',{},'2026-10-25T02:30:00Z','Europe/Berlin'),
    ({},{},'Foreign private appointment',{},'2026-10-25T02:30:00Z','Europe/Berlin');",
            q(&private_id),
            q(&teacher),
            q(ENDS),
            q(&random_uuid()),
            q(&peer),
            q(ENDS),
        ))
        .await?;

        let inserted = db
            .actor(
                &teacher,
                &format!(
                    "insert into public.personal_events(user_id,title,starts_at,ends_at,description,meeting_url) values({},'Fictional separate appointment','2037-01-01T08:00Z','2037-01-01T09:00Z','Note','https://meet.example.invalid/ok') returning id",
                    q(&teacher),
                ),
            )
            .await?;
        assert!(!inserted.is_empty(), "expected inserted personal_event id");

        db.actor(
            &teacher,
            &format!("delete from public.personal_events where id={}", q(&inserted)),
        )
        .await?;
        db.actor(
            &teacher,
            &format!(
                "update public.personal_events set description='Private note café',meeting_url='https://meet.example.invalid/room?x=1' where id={}",
                q(&private_id),
            ),
        )
        .await?;
        assert_eq!(
            db.actor(
                &teacher,
                &format!(
                    "select description from public.personal_events where id={}",
                    q(&private_id),
                ),
            )
            .await?,
            "Private note café"
        );

        for (who, aal) in [(&peer, "aal1"), (&admin, "aal2")] {
            assert_eq!(
                db.actor_with_aal(
                    who,
                    aal,
                    &format!(
                        "select count(*) from public.personal_events where id={}",
                        q(&private_id),
                    ),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor_with_aal(
                    who,
                    aal,
                    &format!(
                        "with changed as (update public.personal_events set description='forged' where id={} returning id) select count(*) from changed",
                        q(&private_id),
                    ),
                )
                .await?,
                "0"
            );
        }

        for url in [
            "http://example.invalid",
            "https://user:pass@example.invalid",
            "javascript:alert(1)",
            "https://example.invalid:99999/path",
            "https://example.invalid:0/path",
            "https://example.invalid/with space",
        ] {
            assert_rejects_code(
                db.actor(
                    &teacher,
                    &format!(
                        "update public.personal_events set meeting_url={} where id={}",
                        q(url),
                        q(&private_id),
                    ),
                )
                .await,
                "23514",
            );
        }

        assert_rejects_code(
            db.actor(
                &teacher,
                &format!(
                    "update public.personal_events set description=repeat('x',10001) where id={}",
                    q(&private_id),
                ),
            )
            .await,
            "23514",
        );

        let snapshot = serde_json::to_string(&export_for(&db, &teacher, true, FROM, UNTIL).await?)?;
        assert!(!snapshot.contains("Private note café"));
        assert!(!snapshot.contains("meet.example.invalid"));
        println!(
            "PASS Private notes and HTTPS links remain owner-only, validate on the database and stay out of the existing export projection"
        );

        let result = export_for(&db, &teacher, false, FROM, UNTIL).await?;
        let result_ids = extract_ids(&result);
        assert_eq!(result_ids, vec![own.as_str()]);
        assert_eq!(result[0]["time_zone"], "Europe/Berlin");
        let result_json = serde_json::to_string(&result)?;
        assert!(!result_json.contains("Private accepted deal"));
        assert!(!result_json.contains("amount"));
        assert!(!result_ids.contains(&cancelled.as_str()));

        let with_private = export_for(&db, &teacher, true, FROM, UNTIL).await?;
        assert_eq!(
            extract_ids(&with_private),
            vec![own.as_str(), private_id.as_str()]
        );
        assert_eq!(export_for(&db, &admin, true, FROM, UNTIL).await?, json!([]));
        println!(
            "PASS Fixed current-owner projection excludes foreign/admin, cancelled and private entries by default; no commercial snapshots"
        );

        assert_eq!(export_for(&db, &teacher, false, ENDS, UNTIL).await?, json!([]));
        assert_eq!(
            export_for(&db, &teacher, false, FROM, STARTS).await?,
            json!([])
        );
        for (start, end) in [
            (FROM, FROM),
            (UNTIL, FROM),
            ("-infinity", UNTIL),
            (FROM, "infinity"),
            (FROM, "2027-10-01T00:00:00Z"),
        ] {
            assert_rejects_code(
                export_for(&db, &teacher, false, start, end).await,
                "22023",
            );
        }
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.export_my_calendar(timestamptz,timestamptz,boolean)','execute')",
            )
            .await?,
            "f"
        );
        println!("PASS Precise overlap boundaries, finite93daybounds and anonymous denial");

        db.sql(&format!(
            "insert into public.personal_events(user_id,title,starts_at,ends_at,time_zone)
    select {},'Fictional busy event',{}::timestamptz,'2026-10-25T02:30:00Z','Europe/Berlin' from generate_series(1,500);",
            q(&teacher),
            q(ENDS),
        ))
        .await?;
        assert_rejects_code(export_for(&db, &teacher, true, FROM, UNTIL).await, "54000");
        println!("PASS More than500events fails explicitly instead of truncating");

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&teacher),
        ))
        .await?;
        assert_rejects_code(
            export_for(&db, &teacher, false, FROM, UNTIL).await,
            "42501",
        );
        println!("PASS Current account suspension revokes export");
        println!("5 calendar export PostgreSQL groups passed");

        Ok(())
    })
    .await
    .expect("db_calendar_export failed");
}

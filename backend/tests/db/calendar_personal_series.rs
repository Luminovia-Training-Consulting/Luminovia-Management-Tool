//! Ported from `scripts/calendar-personal-series-db-tests.mjs`.
//! Validate personal recurrence through the deployed SQL entry points and existing RLS.

use jiff::{Span, Timestamp, tz::TimeZone};
use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

fn at_utc_hour(base_date: jiff::civil::Date, shift_days: i64, hour: i8) -> Result<String, QaError> {
    let d = base_date
        .checked_add(Span::new().days(shift_days))
        .map_err(|e| QaError::new(format!("date shift failed: {e}")))?;
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:00:00.000Z",
        d.year(),
        d.month(),
        d.day(),
        hour
    ))
}

fn occurrence(base_date: jiff::civil::Date, shift_days: i64) -> Result<Value, QaError> {
    Ok(json!({
        "starts_at": at_utc_hour(base_date, shift_days, 9)?,
        "ends_at": at_utc_hour(base_date, shift_days, 10)?,
    }))
}

async fn create_series(
    db: &TestDatabase,
    who: &str,
    request: &str,
    slots: &Value,
    zone: &str,
    title: &str,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.create_my_personal_event_series(
      {}, {}, 'Private note', 'https://calendar.example.invalid/meeting',
      {}, {}::jsonb
    )",
            q(request),
            q(title),
            q(zone),
            q(&slots.to_string()),
        ),
    )
    .await
}

async fn cancel_series(db: &TestDatabase, who: &str, series: &str) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.cancel_my_future_personal_events({})",
            q(series)
        ),
    )
    .await
}

#[tokio::test]
async fn db_calendar_personal_series() {
    if !qa::require_portal_test_mode("db_calendar_personal_series") {
        return;
    }

    with_default_test_database("personal_series", |db| async move {
        let owner = random_uuid();
        let admin = random_uuid();
        let inactive = random_uuid();
        let removable = random_uuid();

        db.sql(&format!(
            "
    insert into auth.users(id,email) values
      ({},'series-owner@example.invalid'),
      ({},'series-admin@example.invalid'),
      ({},'series-inactive@example.invalid'),
      ({},'series-removable@example.invalid');
    insert into public.user_roles(user_id,role) values
      ({},'lecturer'),({},'admin'),
      ({},'lecturer'),({},'lecturer');
    update public.profiles set active=false where id={};
  ",
            q(&owner),
            q(&admin),
            q(&inactive),
            q(&removable),
            q(&owner),
            q(&admin),
            q(&inactive),
            q(&removable),
            q(&inactive),
        ))
        .await?;

        let now = now_ms();
        let base_date = TimeZone::UTC.to_datetime(Timestamp::now()).date();
        let started = json!({
            "starts_at": format_utc_millis(now - 30 * 60_000)?,
            "ends_at": format_utc_millis(now + 30 * 60_000)?,
        });
        let valid = json!([
            occurrence(base_date, -7)?,
            started,
            occurrence(base_date, 7)?,
            occurrence(base_date, 14)?,
        ]);

        let request = random_uuid();
        let (call0, call1) = tokio::join!(
            create_series(
                &db,
                &owner,
                &request,
                &valid,
                "Europe/Berlin",
                "Fictional personal series"
            ),
            create_series(
                &db,
                &owner,
                &request,
                &valid,
                "Europe/Berlin",
                "Fictional personal series"
            ),
        );
        let receipt: Value = serde_json::from_str(&call0?)?;
        assert!(receipt["series_id"].is_string());
        assert_eq!(
            receipt,
            json!({ "series_id": receipt["series_id"], "created": 4 })
        );
        assert_eq!(serde_json::from_str::<Value>(&call1?)?, receipt);
        let series_id = receipt["series_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing receipt.series_id"))?;

        assert_err_matches(
            create_series(&db, &owner, &request, &valid, "Europe/Berlin", "Changed").await,
            "PT409",
        );
        assert_err_matches(
            create_series(
                &db,
                &inactive,
                &request,
                &valid,
                "Europe/Berlin",
                "Fictional personal series",
            )
            .await,
            "42501",
        );
        assert_eq!(
            db.actor(&owner, "select count(*) from public.personal_events")
                .await?,
            "4"
        );
        assert_eq!(
            db.actor(&admin, "select count(*) from public.personal_events")
                .await?,
            "0"
        );
        assert_err_matches(cancel_series(&db, &admin, series_id).await, "42501");
        assert_err_matches(
            db.actor(&owner, "select * from private.personal_event_series")
                .await,
            "42501",
        );
        assert_err_matches(
            db.actor(
                &owner,
                "update public.personal_events set recurrence_series_id=null",
            )
            .await,
            "42501",
        );
        println!(
            "PASS same-request concurrency creates exactly one private series; actor and ACL remain server-authoritative"
        );

        let latest_starts_at = valid[3]["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing latest.starts_at"))?;
        assert_eq!(
            db.actor(
                &owner,
                &format!(
                    "with changed as (
    update public.personal_events set title='One occurrence only'
    where starts_at={} returning id
  ) select count(*) from changed",
                    q(latest_starts_at),
                ),
            )
            .await?,
            "1"
        );
        assert_eq!(cancel_series(&db, &owner, series_id).await?, "2");
        assert_eq!(cancel_series(&db, &owner, series_id).await?, "0");
        let retried_original: Value = serde_json::from_str(
            &create_series(
                &db,
                &owner,
                &request,
                &valid,
                "Europe/Berlin",
                "Fictional personal series",
            )
            .await?,
        )?;
        assert_eq!(retried_original, receipt);
        assert_eq!(
            db.actor(&owner, "select count(*) from public.personal_events")
                .await?,
            "2"
        );
        let first_starts_at = valid[0]["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing valid[0].starts_at"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.personal_events where starts_at={}",
                q(first_starts_at)
            ))
            .await?,
            "1"
        );
        println!(
            "PASS per-occurrence edits, future-only cancellation, and original retries preserve past appointments"
        );

        let mut inf_occ = occurrence(base_date, 30)?;
        inf_occ["ends_at"] = json!("infinity");
        let many_occurrences = (0..53)
            .map(|i| occurrence(base_date, 32 + i))
            .collect::<Result<Vec<_>, _>>()?;
        let invalid_slot_cases = vec![
            json!([Value::Null]),
            json!([]),
            json!([occurrence(base_date, 29)?, occurrence(base_date, 29)?]),
            json!([inf_occ]),
            Value::Array(many_occurrences),
        ];
        for slots in invalid_slot_cases {
            assert_err_matches(
                create_series(
                    &db,
                    &owner,
                    &random_uuid(),
                    &slots,
                    "Europe/Berlin",
                    "Fictional personal series",
                )
                .await,
                "22023",
            );
        }
        assert_err_matches(
            create_series(
                &db,
                &owner,
                &random_uuid(),
                &valid,
                "Unknown/Zone",
                "Fictional personal series",
            )
            .await,
            "22023",
        );

        let job = random_uuid();
        let claim = random_uuid();
        db.sql(&format!(
            "
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
    values({},'Fictional confirmed assignment','Fictional company','online','filled',100,100,'EUR','fixed_total','Fictional');
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
    values({},{},{},{},100,100,'EUR','fixed_total','Fictional',1);
    insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
    values({},{},{},{});
  ",
            q(&job),
            q(&claim),
            q(&job),
            q(&owner),
            q(&random_uuid()),
            q(&claim),
            q(&owner),
            q(&at_utc_hour(base_date, 34, 9)?),
            q(&at_utc_hour(base_date, 34, 10)?),
        ))
        .await?;

        let retriable = random_uuid();
        assert_err_matches(
            create_series(
                &db,
                &owner,
                &retriable,
                &json!([occurrence(base_date, 33)?, occurrence(base_date, 34)?]),
                "Europe/Berlin",
                "Fictional personal series",
            )
            .await,
            "23P01",
        );
        assert_eq!(
            db.sql("select count(*) from public.personal_events").await?,
            "2"
        );
        assert_eq!(
            db.sql("select count(*) from private.personal_event_series")
                .await?,
            "1"
        );

        let retried: Value = serde_json::from_str(
            &create_series(
                &db,
                &owner,
                &retriable,
                &json!([occurrence(base_date, 33)?, occurrence(base_date, 35)?]),
                "Europe/Berlin",
                "Fictional personal series",
            )
            .await?,
        )?;
        assert_eq!(retried["created"], 2);
        assert_eq!(
            db.sql("select count(*) from public.personal_events").await?,
            "4"
        );
        println!(
            "PASS invalid and conflicting occurrences roll back every row and receipt, and repaired input succeeds"
        );

        create_series(
            &db,
            &removable,
            &random_uuid(),
            &json!([occurrence(base_date, 70)?, occurrence(base_date, 71)?]),
            "Europe/Berlin",
            "Fictional personal series",
        )
        .await?;
        let own_calendar = db
            .actor(&removable, "select id from public.personal_events limit 1")
            .await?;
        assert_err_matches(
            db.actor(
                &admin,
                &format!(
                    "select public.deletion_preview('personal_event', {})",
                    q(&own_calendar)
                ),
            )
            .await,
            "42501",
        );

        let plan = db
            .actor_json(
                &admin,
                &format!("select public.deletion_preview('account', {})", q(&removable)),
            )
            .await?;
        assert_eq!(plan["can_confirm"], true, "{}", plan["blockers"]);
        assert_eq!(plan["counts"]["public.personal_events"], 2);
        assert_eq!(plan["counts"]["private.personal_event_series"], 1);
        assert!(!plan.to_string().contains("Private note"));

        let plan_id = plan["plan_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing plan.plan_id"))?;
        let operation = db
            .actor_json(
                &admin,
                &format!(
                    "select public.deletion_confirm({}, {}, 'DELETE')",
                    q(plan_id),
                    q(&random_uuid())
                ),
            )
            .await?;
        let operation_id = operation["operation_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing operation.operation_id"))?;
        let permit = db
            .actor_json(
                &admin,
                &format!("select public.deletion_execution({})", q(operation_id)),
            )
            .await?;
        let permit_id = permit["permit_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing permit.permit_id"))?;

        db.sql(&format!(
            "begin; set local role service_role; set local request.jwt.claims='{{\"role\":\"service_role\"}}';
    select public._deletion_apply({}, {});
    commit;",
            q(operation_id),
            q(permit_id),
        ))
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.personal_event_series where user_id={}",
                q(&removable)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.personal_events where user_id={}",
                q(&removable)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.personal_events where user_id={}",
                q(&owner)
            ))
            .await?,
            "4"
        );
        println!(
            "PASS eligible account deletion includes only its own series receipts and appointments; no private payload is exposed"
        );
        Ok(())
    })
    .await
    .expect("db_calendar_personal_series failed");
}

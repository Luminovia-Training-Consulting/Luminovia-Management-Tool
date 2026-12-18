//! Ported from `scripts/assignment-removal-appeals-db-tests.mjs`.
//! Actor isolation, retry safety, review and recipient notification on a replayed schema.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn submit_appeal(
    db: &TestDatabase,
    user: &str,
    claim: &str,
    reason: &str,
) -> Result<String, QaError> {
    db.actor(
        user,
        &format!(
            "select public.submit_assignment_removal_appeal({},{})",
            q(claim),
            q(reason),
        ),
    )
    .await
}

async fn review_appeal(
    db: &TestDatabase,
    user: &str,
    claim: &str,
    approved: bool,
    reason: &str,
) -> Result<String, QaError> {
    db.actor(
        user,
        &format!(
            "select public.review_assignment_removal_appeal({},{approved},{})",
            q(claim),
            q(reason),
        ),
    )
    .await
}

async fn appeals_queue(db: &TestDatabase, user: &str, pending: bool) -> Result<Value, QaError> {
    db.actor_json(
        user,
        &format!("select public.assignment_removal_appeals({pending})"),
    )
    .await
}

async fn cancelled_notice(db: &TestDatabase, user: &str) -> Result<Option<Value>, QaError> {
    let inbox = db
        .actor_json(user, "select public.notification_inbox()")
        .await?;
    let items = inbox["items"]
        .as_array()
        .ok_or_else(|| QaError::new(format!("Expected notification_inbox items array: {inbox}")))?;
    Ok(items
        .iter()
        .find(|item| item["kind"] == "claim_cancelled")
        .cloned())
}

#[tokio::test]
async fn db_assignment_removal_appeals() {
    if !qa::require_portal_test_mode("db_assignment_removal_appeals") {
        return;
    }

    with_default_test_database("removal_appeals", |db| async move {
        let manager = random_uuid();
        let lecturer = random_uuid();
        let stranger = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();

        let users_values = [&manager, &lecturer, &stranger]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at)
      values {users_values};
    insert into public.user_roles(user_id,role)
      values ({mgr},'admin'),({lec},'lecturer'),({stranger},'lecturer');
    insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
      values ({job},'Fictional training block','Fictional College','online','draft',100,100,'EUR','fixed_total','Fictional allocation terms');
    insert into public.job_claims(id,job_id,lecturer_id,status,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
      values ({claim},{job},{lec},'cancelled',{key},100,100,'EUR','fixed_total','Fictional terms',1);
    insert into public.audit_events(actor_id,action,resource_id,details)
      values ({mgr},'claim.cancelled',{claim},'{{\"reason\":\"Fictional schedule changed\"}}');
    insert into public.notifications(user_id,kind,resource_id,read_at)
      values ({lec},'claim_cancelled',{claim},now());
  ",
            mgr = q(&manager),
            lec = q(&lecturer),
            stranger = q(&stranger),
            job = q(&job),
            claim = q(&claim),
            key = q(&random_uuid()),
        ))
        .await?;

        assert_eq!(
            cancelled_notice(&db, &lecturer)
                .await?
                .expect("lecturer notice")["appeal_status"],
            "available"
        );
        assert!(cancelled_notice(&db, &stranger).await?.is_none());

        assert_rejected(
            submit_appeal(&db, &stranger, &claim, "Please review this").await,
            "42501",
        );
        assert_rejected(appeals_queue(&db, &lecturer, true).await, "42501");

        submit_appeal(&db, &lecturer, &claim, "Please review this").await?;
        submit_appeal(&db, &lecturer, &claim, "Please review this").await?;
        assert_rejected(
            submit_appeal(&db, &lecturer, &claim, "Different grounds").await,
            "PT409",
        );

        assert_eq!(
            cancelled_notice(&db, &lecturer)
                .await?
                .expect("lecturer pending notice")["appeal_status"],
            "pending"
        );

        let manager_inbox = db
            .actor_json(&manager, "select public.notification_inbox()")
            .await?;
        let appeal_notice = manager_inbox["items"]
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .find(|item| item["kind"] == "course_assignment_removal_appeal")
            });
        assert_eq!(
            appeal_notice.and_then(|item| item["href"].as_str()),
            Some("/admin/assignments?view=appeals")
        );

        assert_eq!(
            appeals_queue(&db, &manager, true).await?[0]["removal_reason"],
            "Fictional schedule changed"
        );

        assert_rejected(
            review_appeal(&db, &lecturer, &claim, true, "Decision reason").await,
            "42501",
        );

        review_appeal(&db, &manager, &claim, true, "Decision reason").await?;
        review_appeal(&db, &manager, &claim, true, "Decision reason").await?;
        assert_rejected(
            review_appeal(&db, &manager, &claim, false, "Different decision").await,
            "PT409",
        );

        assert_eq!(appeals_queue(&db, &manager, true).await?, json!([]));
        assert_eq!(
            appeals_queue(&db, &manager, false).await?[0]["decision"],
            true
        );

        let decision = cancelled_notice(&db, &lecturer)
            .await?
            .expect("lecturer decision notice");
        assert_eq!(decision["appeal_status"], "approved");
        assert_eq!(decision["appeal_decision_reason"], "Decision reason");
        assert_eq!(decision["read_at"], Value::Null);
        assert_eq!(decision["href"], Value::Null);
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id={}",
                q(&claim),
            ))
            .await?,
            "cancelled"
        );
        Ok(())
    })
    .await
    .expect("db_assignment_removal_appeals failed");
}

//! Ported from `scripts/offer-creator-drafts-db-tests.mjs`.
//! Exercise private revisioned assignment drafts and their atomic offer receipt in PostgreSQL.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn json_sql(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

async fn actor_json_aal2(db: &TestDatabase, uid: &str, statement: &str) -> Result<Value, QaError> {
    let raw = db.actor_with_aal(uid, "aal2", statement).await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn draft_action(
    db: &TestDatabase,
    uid: &str,
    action: &str,
    revision: i64,
    payload: &Value,
    id: &str,
) -> Result<Value, QaError> {
    actor_json_aal2(
        db,
        uid,
        &format!(
            "select public.training_offer_creator_draft_action(null,{},{revision},{},{})",
            q(id),
            q(action),
            json_sql(payload),
        ),
    )
    .await
}

async fn read_draft(db: &TestDatabase, uid: &str, id: &str) -> Result<Value, QaError> {
    actor_json_aal2(
        db,
        uid,
        &format!(
            "select public.training_offer_creator_drafts(null,{})",
            q(id)
        ),
    )
    .await
}

fn assert_permission_or_privilege<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected permission or privilege error");
    let lower = err.message.to_ascii_lowercase();
    assert!(
        lower.contains("permission") || lower.contains("privilege"),
        "expected permission/privilege error, got: {err}"
    );
}

fn assert_draft_changed<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected 'draft changed' error");
    assert!(
        err.message.to_ascii_lowercase().contains("draft changed"),
        "expected 'draft changed' error, got: {err}"
    );
}

#[tokio::test]
async fn db_offer_creator_drafts() {
    if !qa::require_portal_test_mode("db_offer_creator_drafts") {
        return;
    }

    with_default_test_database("offer_creator", |db| async move {
        let manager = random_uuid();
        let other = random_uuid();
        let lecturer = random_uuid();
        let draft = random_uuid();
        let copy = random_uuid();

        db.sql(&format!(
            "\n    insert into auth.users(id,email) values\n    ({},'fictional-draft-manager@example.invalid'),\n    ({},'fictional-second-draft-manager@example.invalid'),\n    ({},'fictional-draft-lecturer@example.invalid');\n    insert into public.user_roles(user_id,role)\n    values ({},'management'),({},'management'),({},'lecturer')\n  ",
            q(&manager),
            q(&other),
            q(&lecturer),
            q(&manager),
            q(&other),
            q(&lecturer),
        ))
        .await?;

        let snapshot = json!({
            "values": { "title": "Fictional draft" },
            "source_revision": null,
        });

        let first = draft_action(&db, &manager, "save", 0, &snapshot, &draft).await?;
        assert_eq!(first["revision"], 1);
        assert_eq!(
            draft_action(&db, &manager, "save", 0, &snapshot, &draft).await?,
            first
        );
        assert_eq!(read_draft(&db, &other, &draft).await?, json!([]));
        assert_permission_or_privilege(read_draft(&db, &lecturer, &draft).await);
        assert_permission_or_privilege(
            draft_action(&db, &other, "save", 0, &snapshot, &draft).await,
        );
        assert_eq!(read_draft(&db, &manager, &draft).await?[0]["payload"], snapshot);

        let changed = json!({
            "values": { "title": "Fictional reviewed assignment" },
            "source_revision": null,
        });
        assert_eq!(
            draft_action(&db, &manager, "save", 1, &changed, &draft).await?["revision"],
            2
        );
        assert_draft_changed(draft_action(&db, &manager, "save", 1, &snapshot, &draft).await);

        let dup_payload = json!({ "new_id": copy });
        assert_eq!(
            draft_action(&db, &manager, "duplicate", 2, &dup_payload, &draft).await?["id"],
            copy.as_str()
        );
        assert_eq!(
            draft_action(&db, &manager, "duplicate", 2, &dup_payload, &draft).await?["id"],
            copy.as_str()
        );
        assert_eq!(
            draft_action(&db, &manager, "discard", 1, &json!({}), &copy).await?["state"],
            "discarded"
        );
        assert_eq!(read_draft(&db, &manager, &copy).await?, json!([]));

        let confirmation = json!({
            "capacity": 1,
            "offer": {
                "title": changed["values"]["title"],
                "description": "Fictional teaching offer",
                "customer_name": "Fictional training customer",
                "delivery_type": "online",
                "time_zone": "Europe/Berlin",
                "status": "draft",
                "currency": "EUR",
                "rate_unit": "fixed_total",
                "terms": "Fictional reviewed terms",
                "requires_contract": false,
                "amount": 75,
                "total_amount": 75,
                "sessions": [
                    { "starts_at": "2042-01-01T08:00:00Z", "ends_at": "2042-01-01T09:00:00Z" }
                ],
            },
        });

        assert_eq!(db.sql("select count(*) from public.jobs").await?, "0");

        let (receipt_res, replay_res) = tokio::join!(
            draft_action(&db, &manager, "commit", 2, &confirmation, &draft),
            draft_action(&db, &manager, "commit", 2, &confirmation, &draft),
        );
        let receipt = receipt_res?;
        let replay = replay_res?;
        assert_eq!(receipt, replay);
        assert_eq!(receipt["state"], "created");
        assert_eq!(receipt["payload"], Value::Null);

        let job_id = receipt["job_id"]
            .as_str()
            .expect("receipt.job_id must be a string");
        assert_eq!(read_draft(&db, &manager, &draft).await?[0]["job_id"], job_id);

        let mut conflict_confirmation = confirmation.clone();
        conflict_confirmation["capacity"] = json!(2);
        assert_draft_changed(
            draft_action(&db, &manager, "commit", 2, &conflict_confirmation, &draft).await,
        );

        assert_eq!(db.sql("select count(*) from public.jobs").await?, "1");
        assert_eq!(
            db.sql(&format!("select status from public.jobs where id={}", q(job_id)))
                .await?,
            "draft"
        );

        let deletion = db
            .sql_json(&format!(
                "select private.deletion_snapshot('job',{})",
                q(job_id)
            ))
            .await?;
        assert_eq!(
            deletion["counts"]["private.training_offer_creator_drafts"],
            1
        );
        let has_blocker = deletion["blockers"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item["kind"] == "private.training_offer_creator_drafts")
        });
        assert!(!has_blocker);

        println!(
            "PASS exclusive draft ownership, exact revisions, duplication, discard and atomic offer receipt"
        );
        Ok(())
    })
    .await
    .expect("db_offer_creator_drafts failed");
}

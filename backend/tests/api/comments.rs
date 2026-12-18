//! Ported from `scripts/comments-api-check.mjs`.
//! Real Auth/HTTP checks for resource-specific comments and reasoned moderation.
//! Separate fictional identities verify actual API results and denied access; responses are not browser mocks.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::util::random_uuid;

#[tokio::test]
async fn api_comments() {
    if !qa::require_portal_test_mode("api_comments") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let teacher = fixture.actor("comment-teacher", "lecturer").await?;
        let peer = fixture.actor("comment-peer", "lecturer").await?;
        let admin = fixture.actor("comment-admin", "admin").await?;
        let client = fixture.actor("comment-client", "client").await?;
        let learner = fixture.actor("comment-learner", "participant").await?;

        let job = random_uuid();
        let template = random_uuid();
        let run = random_uuid();

        // Private audit is intentionally unexposed to REST; only this strict disposable
        // harness can clean its own rows with SQL, then remove its fictional accounts.
        let cleanup_fixture = Arc::clone(&fixture);
        let cleanup_service = fixture.service.clone();
        let cleanup_job = job.clone();
        let cleanup_template = template.clone();
        let cleanup_run = run.clone();
        fixture.defer(async move {
            let job_q = q(&cleanup_job);
            let template_q = q(&cleanup_template);
            cleanup_fixture
                .sql(&format!(
                    "delete\n\
                     from private.resource_comment_revisions\n\
                     where comment_id in (select id from private.resource_comments where job_id = {job_q} or template_id = {template_q});\n\
                    delete\n\
                    from private.resource_comments\n\
                    where job_id = {job_q}\n\
                       or template_id = {template_q};"
                ))
                .await?;
            checked(
                cleanup_service
                    .from("job_sessions")
                    .delete()
                    .eq("job_id", &cleanup_job)
                    .execute()
                    .await?,
                "Clean comment job sessions",
            )?;
            checked(
                cleanup_service
                    .from("jobs")
                    .delete()
                    .eq("id", &cleanup_job)
                    .execute()
                    .await?,
                "Clean comment job",
            )?;
            checked(
                cleanup_service
                    .from("course_runs")
                    .delete()
                    .eq("id", &cleanup_run)
                    .execute()
                    .await?,
                "Clean comment run",
            )?;
            checked(
                cleanup_service
                    .from("course_templates")
                    .delete()
                    .eq("id", &cleanup_template)
                    .execute()
                    .await?,
                "Clean comment template",
            )?;
            Ok(())
        });

        checked(
            fixture
                .service
                .from("course_templates")
                .insert(json!({
                    "id": template,
                    "title": "Fictional API discussion template",
                }))
                .execute()
                .await?,
            "Create comment course template",
        )?;
        checked(
            fixture
                .service
                .from("course_runs")
                .insert(json!({
                    "id": run,
                    "template_id": template,
                    "published": true,
                }))
                .execute()
                .await?,
            "Create comment course run",
        )?;
        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "course_run_id": run,
                    "title": "Fictional API discussion",
                    "customer_name": "Fictional academy",
                    "delivery_type": "online",
                    "time_zone": "Europe/Berlin",
                    "status": "published",
                    "amount": 100,
                    "total_amount": 100,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "terms": "Immutable accepted fee terms",
                }))
                .execute()
                .await?,
            "Create comment job",
        )?;

        for who in [&client, &learner] {
            assert_eq!(
                who.client
                    .rpc("resource_comments", json!({ "p_kind": "job", "p_id": job }))
                    .await?
                    .error_code(),
                Some("42501")
            );
        }

        let key = random_uuid();
        let body = "Actual API comment <script>literal text</script>\nNext line";
        let mut set = JoinSet::new();
        for _ in 0..10 {
            let teacher_client = teacher.client.clone();
            let job_c = job.clone();
            let key_c = key.clone();
            set.spawn(async move {
                checked(
                    teacher_client
                        .rpc(
                            "add_resource_comment",
                            json!({
                                "p_kind": "job",
                                "p_id": job_c,
                                "p_body": body,
                                "p_request_id": key_c,
                            }),
                        )
                        .await?,
                    "add_resource_comment",
                )
            });
        }
        let mut posted: Vec<Value> = Vec::with_capacity(10);
        while let Some(res) = set.join_next().await {
            let val = res.map_err(|e| QaError::new(format!("Comment task panicked: {e}")))??;
            posted.push(val);
        }
        let unique_ids: HashSet<String> = posted.iter().map(Value::to_string).collect();
        assert_eq!(unique_ids.len(), 1);
        let id = posted.into_iter().next().expect("10 posted rows");

        let read = || {
            let peer_client = peer.client.clone();
            let job_c = job.clone();
            async move {
                checked(
                    peer_client
                        .rpc("resource_comments", json!({ "p_kind": "job", "p_id": job_c }))
                        .await?,
                    "Read resource comments",
                )
            }
        };

        assert_eq!(read().await?[0]["body"], json!(body));
        assert_eq!(
            peer.client
                .rpc(
                    "edit_resource_comment",
                    json!({
                        "p_comment_id": id,
                        "p_body": "Forged edit",
                        "p_version": 1,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );
        assert_eq!(
            teacher
                .client
                .rpc(
                    "resource_comments",
                    json!({
                        "p_kind": "job",
                        "p_id": job,
                        "p_limit": Value::Null,
                    }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        let (edit_a, edit_b) = tokio::try_join!(
            teacher.client.rpc(
                "edit_resource_comment",
                json!({
                    "p_comment_id": id,
                    "p_body": "Updated A",
                    "p_version": 1,
                }),
            ),
            teacher.client.rpc(
                "edit_resource_comment",
                json!({
                    "p_comment_id": id,
                    "p_body": "Updated B",
                    "p_version": 1,
                }),
            ),
        )?;
        let edits = [edit_a, edit_b];
        assert_eq!(edits.iter().filter(|row| row.error.is_none()).count(), 1);
        assert_eq!(
            edits
                .iter()
                .filter(|row| row.error_code() == Some("40001"))
                .count(),
            1
        );

        checked(
            admin
                .client
                .rpc(
                    "moderate_resource_comment",
                    json!({
                        "p_comment_id": id,
                        "p_hidden": true,
                        "p_reason": "Fictional moderation reason",
                        "p_version": 2,
                    }),
                )
                .await?,
            "Authorized administrator moderates with current jobs.manage permission",
        )?;
        assert_eq!(read().await?, json!([]));

        let own = checked(
            teacher
                .client
                .rpc("resource_comments", json!({ "p_kind": "job", "p_id": job }))
                .await?,
            "Read own moderated comment",
        )?;
        assert_eq!(
            own[0]["moderation_reason"],
            json!("Fictional moderation reason")
        );

        checked(
            teacher
                .client
                .rpc(
                    "edit_resource_comment",
                    json!({
                        "p_comment_id": id,
                        "p_body": "Revised hidden note",
                        "p_version": 3,
                    }),
                )
                .await?,
            "Author revises hidden comment",
        )?;
        assert_eq!(read().await?, json!([]));

        checked(
            admin
                .client
                .rpc(
                    "moderate_resource_comment",
                    json!({
                        "p_comment_id": id,
                        "p_hidden": false,
                        "p_reason": "Reviewed revised note",
                        "p_version": 4,
                    }),
                )
                .await?,
            "Authorized administrator restores reviewed comment",
        )?;
        assert_eq!(read().await?[0]["body"], json!("Revised hidden note"));

        checked(
            teacher
                .client
                .rpc(
                    "withdraw_resource_comment",
                    json!({
                        "p_comment_id": id,
                        "p_version": 5,
                    }),
                )
                .await?,
            "Author withdraws comment",
        )?;
        let withdrawn = read().await?;
        assert_eq!(withdrawn[0]["body"], json!(""));
        assert_eq!(withdrawn[0]["withdrawn"], json!(true));

        checked(
            fixture
                .service
                .from("profiles")
                .update(json!({ "active": false }))
                .eq("id", &peer.id)
                .execute()
                .await?,
            "Suspend peer profile",
        )?;
        assert_eq!(
            peer.client
                .rpc("resource_comments", json!({ "p_kind": "job", "p_id": job }))
                .await?
                .error_code(),
            Some("42501")
        );

        assert!(
            teacher
                .client
                .schema("private")
                .from("resource_comments")
                .select("*")
                .execute()
                .await?
                .error
                .is_some()
        );

        println!(
            "PASS: actual Auth/password-only authentication/RPC comments, staff-only resources, ten concurrent same-key retries/one row, literal text, stale/foreign edits denied, password-only authentication moderation/author revisions/withdrawal, bounded cursor and immediate existing-token suspension."
        );
        Ok(())
    })
    .await
    .expect("api_comments failed");
}

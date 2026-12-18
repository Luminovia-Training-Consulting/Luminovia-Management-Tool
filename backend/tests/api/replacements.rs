//! Ported from `scripts/replacements-api-check.mjs`.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::api::{checked, with_api_fixture};
use crate::qa::contracts::documented_rpc;
use crate::qa::db::q;
use crate::qa::util::random_uuid;

#[tokio::test]
async fn api_replacements() {
    if !qa::require_portal_test_mode("api_replacements") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let manager = fixture.actor("replacement-manager", "admin").await?;
        let original = fixture.actor("replacement-original", "lecturer").await?;
        let first = fixture.actor("replacement-first", "lecturer").await?;
        let second = fixture.actor("replacement-second", "lecturer").await?;
        let foreign = fixture.actor("replacement-foreign", "participant").await?;

        tokio::try_join!(
            fixture.seed_clean_cv(&original.id),
            fixture.seed_clean_cv(&first.id),
            fixture.seed_clean_cv(&second.id),
        )?;
        tokio::try_join!(
            fixture.seed_active_contract(&original.id),
            fixture.seed_active_contract(&first.id),
            fixture.seed_active_contract(&second.id),
        )?;

        let users = [
            manager.id.clone(),
            original.id.clone(),
            first.id.clone(),
            second.id.clone(),
            foreign.id.clone(),
        ];
        let job = random_uuid();

        let cleanup_fixture = Arc::clone(&fixture);
        let cleanup_job = job.clone();
        fixture.defer(async move {
            let users_sql = users
                .iter()
                .map(|id| q(id))
                .collect::<Vec<_>>()
                .join(",");
            let job_q = q(&cleanup_job);
            cleanup_fixture
                .sql(&format!(
                    "delete\n\
                     from private.replacement_requests\n\
                     where actor_id in ({users_sql});\n\
                    delete\n\
                    from private.replacement_offers\n\
                    where original_claim_id in (select id from public.job_claims where job_id = {job_q});\n\
                    delete\n\
                    from public.notifications\n\
                    where user_id in ({users_sql});\n\
                    delete\n\
                    from public.chat_members\n\
                    where room_id in (select id from public.chat_rooms where job_id = {job_q});\n\
                    delete\n\
                    from public.chat_rooms\n\
                    where job_id = {job_q};\n\
                    delete\n\
                    from public.claim_events\n\
                    where claim_id in (select id from public.job_claims where job_id = {job_q});\n\
                    delete\n\
                    from public.assignment_sessions\n\
                    where claim_id in (select id from public.job_claims where job_id = {job_q});\n\
                    delete\n\
                    from public.job_claims\n\
                    where job_id = {job_q};\n\
                    delete\n\
                    from public.jobs\n\
                    where id = {job_q}"
                ))
                .await?;
            Ok(())
        });

        checked(
            fixture
                .service
                .from("jobs")
                .insert(json!({
                    "id": job,
                    "title": format!("Fictional API replacement {}", fixture.suffix),
                    "customer_name": "Fictional API organisation",
                    "status": "published",
                    "delivery_type": "online",
                    "location": "https://example.invalid/meeting",
                    "amount": 123.45,
                    "total_amount": 246.9,
                    "currency": "AUD",
                    "rate_unit": "per_day",
                    "terms": "Fictional full-block terms",
                    "created_by": manager.id,
                }))
                .execute()
                .await?,
            "Create replacement job",
        )?;

        let sessions: Vec<Value> = [1, 2]
            .into_iter()
            .map(|n| {
                json!({
                    "job_id": job,
                    "starts_at": format!("2041-01-0{n}T08:00:00Z"),
                    "ends_at": format!("2041-01-0{n}T10:00:00Z"),
                })
            })
            .collect();
        checked(
            fixture
                .service
                .from("job_sessions")
                .insert(Value::Array(sessions))
                .execute()
                .await?,
            "Create replacement job sessions",
        )?;

        let claim = checked(
            original
                .client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": job,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": 1,
                    }),
                )
                .await?,
            "Original claims job",
        )?;
        assert_eq!(claim["status"], json!("confirmed"));

        let key = random_uuid();
        let input = json!({
            "p_claim_id": claim["claim_id"],
            "p_reason": "Fictional original cannot teach",
            "p_mode": "open",
            "p_invited_user_ids": [],
            "p_emergency": true,
            "p_request_id": key,
        });
        documented_rpc(&foreign.client, "request_replacement", input.clone(), 403, Some("42501"))
            .await?;
        let offer = documented_rpc(&original.client, "request_replacement", input.clone(), 200, None)
            .await?;
        assert_eq!(
            documented_rpc(&original.client, "request_replacement", input, 200, None).await?,
            offer
        );

        let market = checked(
            first.client.rpc_empty("replacement_marketplace").await?,
            "Read replacement marketplace",
        )?;
        let visible = market
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == offer))
            .ok_or_else(|| QaError::new("Replacement offer missing from marketplace"))?;
        assert_eq!(visible["reason"], Value::Null);
        assert_eq!(visible["quote"]["currency"], json!("AUD"));
        assert_eq!(visible["quote"]["total_amount"].as_f64(), Some(246.9));

        let notifications = checked(
            first.client.rpc_empty("notification_inbox").await?,
            "Read notification inbox",
        )?;
        assert!(
            notifications["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|row| {
                    row["kind"] == "replacement_available" && row["href"] == "/replacements"
                })),
            "Expected replacement_available notification"
        );

        let key_first = random_uuid();
        let key_second = random_uuid();
        let terms_version = visible["quote"]["terms_version"].clone();
        let (res_first, res_second) = tokio::try_join!(
            async {
                checked(
                    first
                        .client
                        .rpc(
                            "claim_replacement",
                            json!({
                                "p_offer_id": offer,
                                "p_expected_version": 1,
                                "p_terms_version": terms_version,
                                "p_request_id": key_first,
                            }),
                        )
                        .await?,
                    "First claims replacement",
                )
            },
            async {
                checked(
                    second
                        .client
                        .rpc(
                            "claim_replacement",
                            json!({
                                "p_offer_id": offer,
                                "p_expected_version": 1,
                                "p_terms_version": terms_version,
                                "p_request_id": key_second,
                            }),
                        )
                        .await?,
                    "Second claims replacement",
                )
            },
        )?;

        let requests = [(&first, &key_first), (&second, &key_second)];
        let results = [res_first, res_second];
        assert_eq!(
            results.iter().filter(|row| row["status"] == "confirmed").count(),
            1
        );
        let index = results
            .iter()
            .position(|row| row["status"] == "confirmed")
            .ok_or_else(|| QaError::new("No confirmed replacement claim"))?;
        let winner = requests[index];

        assert_eq!(
            checked(
                winner
                    .0
                    .client
                    .rpc(
                        "claim_replacement",
                        json!({
                            "p_offer_id": offer,
                            "p_expected_version": 1,
                            "p_terms_version": visible["quote"]["terms_version"],
                            "p_request_id": winner.1,
                        }),
                    )
                    .await?,
                "Idempotent replacement claim",
            )?,
            results[index]
        );

        let original_claim_id = claim["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Original claim_id missing"))?;
        assert_eq!(
            checked(
                original
                    .client
                    .from("job_claims")
                    .select("status")
                    .eq("id", original_claim_id)
                    .single()
                    .execute()
                    .await?,
                "Read original claim status",
            )?["status"],
            json!("cancelled")
        );

        let winner_claim_id = results[index]["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("Winner claim_id missing"))?;
        assert_eq!(
            checked(
                winner
                    .0
                    .client
                    .from("assignment_sessions")
                    .select("id")
                    .eq("claim_id", winner_claim_id)
                    .filter_null("released_at")
                    .execute()
                    .await?,
                "Read winner assignment sessions",
            )?
            .as_array()
            .map(Vec::len),
            Some(2)
        );

        let original_rooms = checked(
            original.client.rpc_empty("chat_rooms_list").await?,
            "Read original chat rooms",
        )?;
        assert_eq!(
            original_rooms
                .as_array()
                .map(|rooms| rooms.iter().filter(|room| room["job_id"] == job).count()),
            Some(0)
        );

        fixture.password_only(&manager.client).await?;

        let manager_market = checked(
            manager.client.rpc_empty("replacement_marketplace").await?,
            "Manager reads replacement marketplace",
        )?;
        let completed_offer = manager_market
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == offer))
            .ok_or_else(|| QaError::new("Completed offer missing from manager marketplace"))?;
        assert_eq!(completed_offer["status"], json!("completed"));

        println!(
            "PASS actual Auth/HTTP first-come replacement, complete-block access/calendar transfer, own-price consent, notifications, idempotency and foreign denial."
        );
        Ok(())
    })
    .await
    .expect("api_replacements failed");
}

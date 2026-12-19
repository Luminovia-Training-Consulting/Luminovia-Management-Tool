//! Ported from `scripts/job-discovery-api-check.mjs`.
//! Native Auth/REST proof for actor-scoped catalogue paging and customer privacy.

use crate::qa::api::{SupabaseClient, checked, with_api_fixture};
use crate::qa::contracts::{ContractValidator, rpc_response};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, load_env_file, random_uuid, test_workspace_root};
use reqwest::Method;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

fn resolve_fixture_password() -> Result<String, QaError> {
    let env_path = test_workspace_root().join(".env.test.local");
    let file_env = if env_path.is_file() {
        load_env_file(&env_path)?
    } else {
        BTreeMap::new()
    };
    file_env
        .get("E2E_PASSWORD")
        .cloned()
        .or_else(|| std::env::var("E2E_PASSWORD").ok())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            QaError::new("The isolated API fixture requires its fictional account password.")
        })
}

async fn sign_out(client: &SupabaseClient) -> Result<(), QaError> {
    let _ = client
        .request_json(Method::POST, "/auth/v1/logout", None, None, None)
        .await?;
    client.set_access_token(client.api_key());
    Ok(())
}

fn verify_response(name: &str, data: &Value, status: u16) -> Result<(), QaError> {
    rpc_response(name, status, data)
}

#[tokio::test]
async fn api_job_discovery() {
    if !require_portal_test_mode("api_job_discovery") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("discovery-admin", "admin").await?;
        let teacher = fixture.actor("discovery-teacher", "lecturer").await?;
        let peer = fixture.actor("discovery-peer", "lecturer").await?;
        let learner = fixture.actor("discovery-learner", "participant").await?;

        let customer = format!("Fictional discovery {}", fixture.suffix);
        let catalogue = format!("Fictional literal %_ {}", fixture.suffix);
        let mut ids: Vec<String> = (0..1057).map(|_| random_uuid()).collect();
        ids.sort();
        let created = "2040-01-01T00:00:00Z";
        let view = random_uuid();

        {
            let cleanup_fixture = fixture.clone();
            let teacher_id = teacher.id.clone();
            let peer_id = peer.id.clone();
            let admin_id = admin.id.clone();
            let learner_id = learner.id.clone();
            let customer_clone = customer.clone();
            fixture.defer(async move {
                cleanup_fixture
                    .sql(&format!(
                        "delete\n                 from private.saved_job_views\n                 where user_id in ('{teacher_id}', '{peer_id}');\n                delete\n                from public.notifications\n                where user_id in ('{admin_id}', '{teacher_id}', '{peer_id}', '{learner_id}');\n                delete\n                from public.job_sessions\n                where job_id in (select id from public.jobs where customer_name = {} and created_by='{admin_id}');\n                delete\n                from public.jobs\n                where customer_name = {} and created_by='{admin_id}';",
                        q(&customer_clone),
                        q(&customer_clone),
                    ))
                    .await?;
                Ok(())
            });
        }

        for part in ids.chunks(100) {
            let job_rows: Vec<Value> = part
                .iter()
                .map(|id| {
                    json!({
                        "id": id,
                        "title": format!("{catalogue} {id}"),
                        "customer_name": customer,
                        "description": "Fictional authoritative discovery",
                        "delivery_type": "online",
                        "time_zone": "Europe/Berlin",
                        "status": "published",
                        "amount": 25,
                        "total_amount": 100,
                        "currency": "EUR",
                        "rate_unit": "per_hour",
                        "terms": "Fictional immutable original terms",
                        "requires_contract": false,
                        "created_at": created,
                        "created_by": admin.id,
                    })
                })
                .collect();
            checked(
                fixture
                    .service
                    .from("jobs")
                    .insert(Value::Array(job_rows))
                    .execute()
                    .await?,
                "Seed owned large fictional catalogue",
            )?;

            let session_rows: Vec<Value> = part
                .iter()
                .map(|job_id| {
                    json!({
                        "job_id": job_id,
                        "starts_at": "2060-04-01T08:00:00Z",
                        "ends_at": "2060-04-01T10:00:00Z",
                    })
                })
                .collect();
            checked(
                fixture
                    .service
                    .from("job_sessions")
                    .insert(Value::Array(session_rows))
                    .execute()
                    .await?,
                "Seed own exact sessions",
            )?;
        }

        assert_eq!(
            checked(
                teacher
                    .client
                    .from("jobs")
                    .select("id,customer_name")
                    .in_list("id", &[ids[0].as_str(), ids[1].as_str()])
                    .execute()
                    .await?,
                "Prevent lecturer access to raw customer rows",
            )?,
            json!([])
        );

        let old = checked(
            admin
                .client
                .from("jobs")
                .select("id")
                .eq("customer_name", &customer)
                .order("created_at", false)
                .order("id", false)
                .execute()
                .await?,
            "Reproduce the authorized admin Data API limit",
        )?;
        let old_arr = old.as_array().expect("old array");
        assert_eq!(
            old_arr.len(),
            1000,
            "The unchanged native Data API limit truncates the old request"
        );
        assert!(
            !old_arr
                .iter()
                .any(|row| row["id"].as_str() == Some(ids[0].as_str())),
            "The old catalogue omits a legitimate authorized deep link"
        );

        let filters = json!({ "q": catalogue, "sort": "newest" });
        let mut found: Vec<String> = Vec::new();
        let mut cursor = Value::Null;
        loop {
            let page = checked(
                teacher
                    .client
                    .rpc(
                        "job_discovery",
                        json!({
                            "p_filters": filters,
                            "p_cursor": cursor,
                            "p_limit": 100,
                        }),
                    )
                    .await?,
                "Read real bounded page",
            )?;
            let items = page["items"].as_array().expect("page.items array");
            assert!(items.len() <= 100);
            verify_response("job_discovery", &page, 200)?;
            assert!(items.iter().all(|item| {
                let obj = item.as_object().expect("item object");
                !obj.contains_key("gross_amount") && !obj.contains_key("platform_percent")
            }));
            assert!(items.iter().all(|item| {
                item["customer_name"] == "" && item["customer_hidden"] == true
            }));
            for item in items {
                found.push(item["id"].as_str().expect("item id").to_owned());
            }
            cursor = page["next_cursor"].clone();
            assert_eq!(page["has_more"], !cursor.is_null());
            if cursor.is_null() {
                break;
            }
        }
        let expected_rev: Vec<String> = ids.iter().rev().cloned().collect();
        assert_eq!(found, expected_rev);
        assert_eq!(found.iter().collect::<HashSet<_>>().len(), 1057);

        let cards = checked(
            teacher
                .client
                .rpc(
                    "job_discovery",
                    json!({
                        "p_projection": "card",
                        "p_filters": filters,
                        "p_limit": 2,
                    }),
                )
                .await?,
            "Read the explicit compact overload through PostgREST",
        )?;
        verify_response("job_discovery", &cards, 200)?;
        let card_items = cards["items"].as_array().expect("cards.items");
        let card_ids: Vec<&str> = card_items
            .iter()
            .map(|i| i["id"].as_str().expect("card id"))
            .collect();
        assert_eq!(card_ids, vec![found[0].as_str(), found[1].as_str()]);
        assert!(card_items.iter().all(|item| {
            let obj = item.as_object().expect("card object");
            item["session_count"] == 1
                && item["customer_hidden"] == true
                && !obj.contains_key("terms")
                && !obj.contains_key("job_sessions")
        }));

        let after_cards = checked(
            teacher
                .client
                .rpc(
                    "job_discovery",
                    json!({
                        "p_filters": filters,
                        "p_cursor": cards["next_cursor"],
                        "p_limit": 2,
                    }),
                )
                .await?,
            "Keep legacy native paging compatible with a compact cursor",
        )?;
        let after_items = after_cards["items"].as_array().expect("after_cards.items");
        let after_ids: Vec<&str> = after_items
            .iter()
            .map(|i| i["id"].as_str().expect("after_cards id"))
            .collect();
        assert_eq!(after_ids, vec![found[2].as_str(), found[3].as_str()]);
        assert!(after_items.iter().all(|item| {
            item["job_sessions"].as_array().is_some_and(|s| s.len() == 1)
                && item["terms"].as_str().is_some_and(|t| !t.is_empty())
        }));

        let detail = checked(
            teacher
                .client
                .rpc("job_detail", json!({ "p_job_id": ids[0] }))
                .await?,
            "Read exact old page-omitted job",
        )?;
        verify_response("job_detail", &detail, 200)?;
        assert_eq!(detail["id"], ids[0]);
        assert_eq!(
            detail["job_sessions"].as_array().expect("detail sessions").len(),
            1
        );
        assert_eq!(detail["customer_name"], "");
        assert_eq!(detail["customer_reveal_at"], Value::Null);

        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc(
                        "job_discovery",
                        json!({ "p_filters": { "customer": customer } }),
                    )
                    .await?,
                "Hidden customer filter for lecturer",
            )?["items"]
                .as_array()
                .expect("items")
                .len(),
            0
        );
        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc("job_discovery", json!({ "p_filters": { "q": customer } }))
                    .await?,
                "Hidden customer q search for lecturer",
            )?["items"]
                .as_array()
                .expect("items")
                .len(),
            0
        );
        assert_eq!(
            checked(
                admin
                    .client
                    .rpc(
                        "job_discovery",
                        json!({ "p_filters": { "customer": customer }, "p_limit": 3 }),
                    )
                    .await?,
                "Admin customer filter",
            )?["items"]
                .as_array()
                .expect("items")
                .len(),
            3
        );

        let dashboard = checked(
            teacher.client.rpc_empty("job_dashboard").await?,
            "Read complete authorized scalar counts",
        )?;
        verify_response("job_dashboard", &dashboard, 200)?;
        assert!(dashboard["open_count"].as_i64().expect("open_count") >= 1057);

        let combined = checked(
            teacher
                .client
                .rpc(
                    "job_discovery",
                    json!({
                        "p_filters": {
                            "q": catalogue,
                            "currency": "EUR",
                            "unit": "per_hour",
                            "min_rate": 25,
                            "max_rate": 25,
                            "min_total": 100,
                            "max_total": 100,
                            "min_hours": 2,
                            "max_hours": 2,
                            "from": "2060-04-01",
                            "to": "2060-04-01",
                            "zone": "Europe/Berlin",
                            "sort": "rate_asc",
                        },
                        "p_limit": 3,
                    }),
                )
                .await?,
            "Combined literal original-currency filters",
        )?;
        assert_eq!(combined["items"].as_array().expect("combined items").len(), 3);

        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc(
                        "job_discovery",
                        json!({
                            "p_filters": { "q": catalogue.replacen("%_", "%X_", 1) },
                        }),
                    )
                    .await?,
                "No wildcard interpretation",
            )?["items"]
                .as_array()
                .expect("wildcard items")
                .len(),
            0
        );
        assert_eq!(
            teacher
                .client
                .rpc(
                    "job_discovery",
                    json!({ "p_filters": { "min_total": 1 } }),
                )
                .await?
                .error_code(),
            Some("22023")
        );

        let own = checked(
            teacher
                .client
                .rpc(
                    "save_job_view",
                    json!({
                        "p_id": view,
                        "p_name": "Fictional persisted job view",
                        "p_filters": filters,
                        "p_expected_version": 0,
                    }),
                )
                .await?,
            "Save own private view",
        )?;
        assert_eq!(own["version"], 1);
        verify_response("save_job_view", &own, 200)?;

        assert_eq!(
            checked(
                teacher
                    .client
                    .rpc(
                        "save_job_view",
                        json!({
                            "p_id": view,
                            "p_name": own["name"],
                            "p_filters": filters,
                            "p_expected_version": 0,
                        }),
                    )
                    .await?,
                "Retry create safely",
            )?["id"],
            view
        );
        assert_eq!(
            checked(peer.client.rpc_empty("saved_job_views").await?, "No peer views")?,
            json!([])
        );
        assert_eq!(
            peer.client
                .rpc(
                    "save_job_view",
                    json!({
                        "p_id": view,
                        "p_name": "Foreign forged",
                        "p_filters": {},
                        "p_expected_version": 1,
                    }),
                )
                .await?
                .error_code(),
            Some("42501")
        );

        let (res_a, res_b) = tokio::join!(
            teacher.client.rpc(
                "save_job_view",
                json!({
                    "p_id": view,
                    "p_name": "Fictional rename A",
                    "p_filters": filters,
                    "p_expected_version": 1,
                }),
            ),
            teacher.client.rpc(
                "save_job_view",
                json!({
                    "p_id": view,
                    "p_name": "Fictional rename B",
                    "p_filters": filters,
                    "p_expected_version": 1,
                }),
            ),
        );
        let concurrent = [res_a?, res_b?];
        assert_eq!(concurrent.iter().filter(|r| r.error.is_none()).count(), 1);
        let stale = concurrent
            .iter()
            .find(|r| r.error.is_some())
            .expect("one stale concurrent save_job_view");
        let stale_err = stale.error.as_ref().expect("stale error body");
        assert_eq!(stale_err.code.as_deref(), Some("40001"));
        assert_eq!(stale.status, 500);
        verify_response("save_job_view", &serde_json::to_value(stale_err)?, stale.status)?;

        sign_out(&teacher.client).await?;
        let password = resolve_fixture_password()?;
        checked(
            teacher
                .client
                .sign_in_with_password(&teacher.email, &password)
                .await?,
            "New authenticated session",
        )?;

        let persisted = checked(
            teacher.client.rpc_empty("saved_job_views").await?,
            "Read durable saved view after new session",
        )?;
        assert_eq!(persisted[0]["version"], 2);
        verify_response("saved_job_views", &persisted, 200)?;
        assert_eq!(persisted[0]["filters"]["q"], catalogue);

        let removed = teacher
            .client
            .rpc(
                "remove_job_view",
                json!({
                    "p_id": view,
                    "p_expected_version": 2,
                }),
            )
            .await?;
        assert!(removed.error.is_none(), "Delete own observed version");
        assert_eq!(removed.status, 204);
        assert_eq!(removed.data, Some(Value::Null));
        assert!(
            ContractValidator::portal()
                .response_entry("/rest/v1/rpc/remove_job_view", "post", 204)?
                .get("content")
                .is_none()
        );
        assert_eq!(
            checked(
                teacher.client.rpc_empty("saved_job_views").await?,
                "Own removed view"
            )?,
            json!([])
        );

        assert_eq!(
            learner.client.rpc_empty("job_discovery").await?.error_code(),
            Some("42501")
        );
        assert_eq!(
            learner
                .client
                .rpc_empty("saved_job_views")
                .await?
                .error_code(),
            Some("42501")
        );
        fixture.password_only(&admin.client).await?;
        checked(
            fixture
                .service
                .from("user_roles")
                .delete()
                .eq("user_id", &teacher.id)
                .execute()
                .await?,
            "Revoke own fixture lecturer role",
        )?;
        assert_eq!(
            teacher.client.rpc_empty("job_discovery").await?.error_code(),
            Some("42501")
        );
        assert_eq!(
            teacher
                .client
                .rpc_empty("saved_job_views")
                .await?
                .error_code(),
            Some("42501")
        );

        println!(
            "PASS Actual REST1000-row truncation reproduced;1057 authorized offers fully/keyset paged, exact missing-job deep link, aggregate counts, literal combined original-currency/unit/date/duration filters, private persisted views, CAS/new-session retention and current-role revocation."
        );
        Ok(())
    })
    .await
    .expect("api_job_discovery failed");
}

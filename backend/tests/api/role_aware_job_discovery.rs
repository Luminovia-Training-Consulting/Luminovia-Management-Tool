//! Ported from `scripts/role-aware-job-discovery-api-check.mjs`.
//! Actual Auth/password-only authentication/REST quote projection in the canonical disposable stack; policies are fictional and per-offer.

use crate::qa::api::{ApiResponse, TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use serde_json::{Value, json};

async fn job_detail(who: &TestActor, id: &str) -> Result<Value, QaError> {
    checked(
        who.client
            .rpc("job_detail", json!({ "p_job_id": id }))
            .await?,
        "job_detail",
    )
}

async fn discovery_page(
    who: &TestActor,
    filter: &Value,
    cursor: Value,
    limit: usize,
) -> Result<ApiResponse<Value>, QaError> {
    who.client
        .rpc(
            "job_discovery",
            json!({
                "p_filters": filter,
                "p_cursor": cursor,
                "p_limit": limit,
            }),
        )
        .await
}

#[tokio::test]
async fn api_role_aware_job_discovery() {
    if !require_portal_test_mode("api_role_aware_job_discovery") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let regular = fixture.actor("discovery-role-regular", "lecturer").await?;
        let senior = fixture
            .actor("discovery-role-senior", "senior_lecturer")
            .await?;
        let manager = fixture
            .actor("discovery-role-manager", "management")
            .await?;
        let admin = fixture.actor("discovery-role-admin", "admin").await?;

        let (r_cv, s_cv) = tokio::join!(
            fixture.seed_clean_cv(&regular.id),
            fixture.seed_clean_cv(&senior.id),
        );
        r_cv?;
        s_cv?;
        let (r_ct, s_ct) = tokio::join!(
            fixture.seed_active_contract(&regular.id),
            fixture.seed_active_contract(&senior.id),
        );
        r_ct?;
        s_ct?;

        fixture.password_only(&manager.client).await?;
        fixture.password_only(&admin.client).await?;

        for (lecturer, percent) in [(&regular, 20_i64), (&senior, 50_i64)] {
            checked(
                admin
                    .client
                    .rpc(
                        "save_lecturer_compensation",
                        json!({
                            "p_user_id": lecturer.id,
                            "p_mode": "percent",
                            "p_percent": percent,
                            "p_daily_rate": 200,
                            "p_currency": "EUR",
                            "p_expected_version": 1,
                        }),
                    )
                    .await?,
                "save_lecturer_compensation",
            )?;
        }

        let org = random_uuid();
        let a = random_uuid();
        let b = random_uuid();
        let customer = format!("Fictional role discovery {}", fixture.suffix);
        let users = [
            regular.id.clone(),
            senior.id.clone(),
            manager.id.clone(),
            admin.id.clone(),
        ];

        // Only these fixture identities/IDs are removed; no global policy is installed or changed.
        {
            let cleanup_fixture = fixture.clone();
            let a_cleanup = a.clone();
            let b_cleanup = b.clone();
            let org_cleanup = org.clone();
            let users_cleanup = users.clone();
            fixture.defer(async move {
                let users_sql = users_cleanup
                    .iter()
                    .map(|u| q(u))
                    .collect::<Vec<_>>()
                    .join(",");
                cleanup_fixture
                    .sql(&format!(
                        "delete\n                 from private.job_commission_offers\n                 where job_id in ({}, {});\n                delete\n                from public.job_sessions\n                where job_id in ({}, {});\n                delete\n                from public.jobs\n                where id in ({}, {});\n                delete\n                from public.notifications\n                where user_id in ({users_sql});\n                delete\n                from public.organisations\n                where id = {};",
                        q(&a_cleanup),
                        q(&b_cleanup),
                        q(&a_cleanup),
                        q(&b_cleanup),
                        q(&a_cleanup),
                        q(&b_cleanup),
                        q(&org_cleanup),
                    ))
                    .await?;
                Ok(())
            });
        }

        fixture
            .sql(&format!(
                "insert into public.organisations(id, name)\n             values ({}, {})",
                q(&org),
                q(&customer),
            ))
            .await?;

        for (id, title, gross, regular_percent, senior_percent) in [
            (&a, "Captured A", 1000_i64, 20_i64, 50_i64),
            (&b, "Captured B", 500_i64, 60_i64, 80_i64),
        ] {
            fixture
                .sql(&format!(
                    "insert into public.jobs(id, title, customer_name, delivery_type, status, amount, total_amount, currency, rate_unit, terms, terms_version, requires_contract)\n                 values ({}, {}, {}, 'online', 'published', 0, 0, 'EUR', 'fixed_total', 'Fictional current consent', 3, false);\n                insert into public.job_sessions(job_id, starts_at, ends_at)\n                values ({}, '2099-04-01T08:00:00Z', '2099-04-01T09:00:00Z');\n                insert into private.job_commission_offers(job_id, organisation_id, gross_amount, gross_total_amount, platform_total_amount, lecturer_net_amount, lecturer_net_total_amount, currency, pricing_mode, regular_percent, senior_percent, policy_version)\n                values ({}, {}, {gross}, {gross}, 0, 0, 0, 'EUR', 'role_split', {regular_percent}, {senior_percent}, 1);",
                    q(id),
                    q(title),
                    q(&customer),
                    q(id),
                    q(id),
                    q(&org),
                ))
                .await?;
        }

        // Lecturer discovery intentionally conceals the customer until its
        // visibility window, so isolate these fixtures using their public title.
        let filter = json!({ "q": "Captured", "currency": "EUR", "sort": "total_asc" });
        let role_state = fixture
            .sql(&format!(
                "select concat('regular=', coalesce((select string_agg(role, ',' order by role) from public.user_roles where user_id = {}), 'none'), '; senior=', coalesce((select string_agg(role, ',' order by role) from public.user_roles where user_id = {}), 'none'))",
                q(&regular.id),
                q(&senior.id),
            ))
            .await?;

        crate::qa::util::assert_json_num_eq(
            &job_detail(&regular, &a).await?["amount"],
            200.0,
            &format!("Regular lecturer quote mismatch; fixture roles: {role_state}"),
        );
        crate::qa::util::assert_json_num_eq(
            &job_detail(&senior, &a).await?["amount"],
            500.0,
            "Senior lecturer quote mismatch",
        );
        assert_eq!(job_detail(&regular, &a).await?["terms_version"], 2000031);
        assert_eq!(job_detail(&senior, &a).await?["terms_version"], 2000032);

        let first = checked(
            discovery_page(&regular, &filter, Value::Null, 1).await?,
            "first page",
        )?;
        let next = checked(
            discovery_page(&regular, &filter, first["next_cursor"].clone(), 1).await?,
            "next page",
        )?;
        assert_eq!(
            [
                first["items"][0]["id"].as_str(),
                next["items"][0]["id"].as_str(),
            ],
            [Some(b.as_str()), Some(a.as_str())]
        );

        let senior_page = checked(
            discovery_page(&senior, &filter, Value::Null, 50).await?,
            "senior page",
        )?;
        let senior_ids: Vec<&str> = senior_page["items"]
            .as_array()
            .expect("senior items array")
            .iter()
            .map(|i| i["id"].as_str().expect("id string"))
            .collect();
        assert_eq!(senior_ids, vec![b.as_str(), a.as_str()]);

        let restricted = job_detail(&manager, &a).await?;
        assert_eq!(restricted["amount"], Value::Null);
        assert_eq!(restricted["total_amount"], Value::Null);
        assert_eq!(restricted["terms_version"], 3);
        assert!(
            !restricted
                .as_object()
                .expect("restricted detail object")
                .keys()
                .any(|k| k.contains("gross") || k.contains("percent") || k.contains("policy"))
        );

        let title_filters = json!({ "q": "Captured", "currency": "EUR", "sort": "title" });
        let by_title = checked(
            regular
                .client
                .rpc("job_discovery", json!({ "p_filters": title_filters }))
                .await?,
            "Read selected page quotes after sorting by title",
        )?;
        let by_title_tuples: Vec<(&str, Option<f64>, Option<f64>)> = by_title["items"]
            .as_array()
            .expect("by_title items")
            .iter()
            .map(|item| {
                (
                    item["id"].as_str().expect("id string"),
                    item["amount"].as_f64(),
                    item["total_amount"].as_f64(),
                )
            })
            .collect();
        assert_eq!(
            by_title_tuples,
            vec![
                (a.as_str(), Some(200.0), Some(200.0)),
                (b.as_str(), Some(100.0), Some(100.0)),
            ]
        );

        let restricted_page = checked(
            manager
                .client
                .rpc("job_discovery", json!({ "p_filters": title_filters }))
                .await?,
            "Read restricted selected page after sorting by title",
        )?;
        let restricted_tuples: Vec<(&str, Value, Value)> = restricted_page["items"]
            .as_array()
            .expect("restricted_page items")
            .iter()
            .map(|item| {
                (
                    item["id"].as_str().expect("id string"),
                    item["amount"].clone(),
                    item["total_amount"].clone(),
                )
            })
            .collect();
        assert_eq!(
            restricted_tuples,
            vec![
                (a.as_str(), Value::Null, Value::Null),
                (b.as_str(), Value::Null, Value::Null),
            ]
        );

        let narrowed = checked(
            regular
                .client
                .rpc(
                    "job_discovery",
                    json!({
                        "p_filters": {
                            "q": "Captured",
                            "currency": "EUR",
                            "sort": "title",
                            "min_total": 150,
                        },
                        "p_cursor": Value::Null,
                        "p_limit": 50,
                    }),
                )
                .await?,
            "Filter actor-specific prices without sorting by money",
        )?;
        let narrowed_ids: Vec<&str> = narrowed["items"]
            .as_array()
            .expect("narrowed items")
            .iter()
            .map(|i| i["id"].as_str().expect("id string"))
            .collect();
        assert_eq!(narrowed_ids, vec![a.as_str()]);

        checked(
            fixture
                .service
                .from("user_roles")
                .insert(json!({ "user_id": regular.id, "role": "senior_lecturer" }))
                .execute()
                .await?,
            "promote regular to senior_lecturer",
        )?;
        assert_eq!(
            discovery_page(&regular, &filter, first["next_cursor"].clone(), 1)
                .await?
                .error_code(),
            Some("22023")
        );
        assert_eq!(job_detail(&regular, &a).await?["terms_version"], 2000032);
        crate::qa::util::assert_json_num_eq(
            &job_detail(&regular, &a).await?["amount"],
            200.0,
            "Regular lecturer amount after terms update",
        );

        let stale = checked(
            regular
                .client
                .rpc(
                    "claim_job",
                    json!({
                        "p_job_id": a,
                        "p_idempotency_key": random_uuid(),
                        "p_terms_version": 2000031,
                    }),
                )
                .await?,
            "claim_job with stale terms_version",
        )?;
        assert_eq!(stale["status"], "terms_changed");

        println!(
            "Actual role-aware discovery Auth/password-only authentication/REST captured quotes, null protection, sorting/filtering and stale consent passed."
        );
        Ok(())
    })
    .await
    .expect("api_role_aware_job_discovery failed");
}

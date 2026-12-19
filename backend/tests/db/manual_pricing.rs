//! Ported from `scripts/manual-pricing-db-tests.mjs`.
//! Actual personal-price allocation with immutable accepted snapshots.

use crate::qa::QaError;
use crate::qa::contracts::{rpc_request, rpc_response};
use crate::qa::db::{TestDatabase, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;
use serde_json::{Value, json};

fn assert_num_eq(val: &Value, expected: f64) {
    assert_eq!(
        val.as_f64(),
        Some(expected),
        "expected numeric {expected}, got {val}"
    );
}

fn find_by_id<'a>(items: &'a Value, id: &str) -> &'a Value {
    items
        .as_array()
        .expect("expected JSON array")
        .iter()
        .find(|item| item["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("missing item with id {id} in {items}"))
}

async fn config(db: &TestDatabase, admin: &str, user: &str) -> Result<Value, QaError> {
    let val = db
        .actor_json(
            admin,
            &format!("select public.lecturer_compensation('{user}')"),
        )
        .await?;
    rpc_response("lecturer_compensation", 200, &val)?;
    Ok(val)
}

async fn offers(db: &TestDatabase, user: &str) -> Result<Value, QaError> {
    db.actor_json(user, "select public.job_offers()").await
}

async fn pricing(db: &TestDatabase, user: &str, id: &str) -> Result<Value, QaError> {
    db.actor_json(
        user,
        &format!("select coalesce(public.commission_offer_policy('{id}'), 'null'::jsonb)"),
    )
    .await
}

async fn set_price(
    db: &TestDatabase,
    user: &str,
    id: &str,
    percent: &str,
) -> Result<String, QaError> {
    db.actor(
        user,
        &format!("select public.set_job_commission('{id}',1000,2000,{percent})"),
    )
    .await
}

#[tokio::test]
async fn db_manual_pricing() {
    if !crate::qa::require_portal_test_mode("db_manual_pricing") {
        return;
    }

    with_default_test_database("manual_pricing", |db| async move {
        let senior = random_uuid();
        let admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let peer = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id) values('{admin}'),('{manager}'),('{teacher}'),('{peer}'),('{senior}');\
             insert into public.user_roles(user_id,role) values('{admin}','admin'),('{manager}','management'),('{teacher}','lecturer'),('{peer}','lecturer'),('{senior}','senior_lecturer')"
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&teacher, &peer, &senior], true).await?;

        let defaults = config(&db, &admin, &teacher).await?;
        assert_eq!(
            defaults,
            json!({
                "mode": "percent",
                "percent": 50.0,
                "daily_rate": 200,
                "currency": "EUR",
                "version": 1,
                "is_customized": false,
            })
        );

        let err = db
            .actor(
                &teacher,
                &format!("select public.lecturer_compensation('{teacher}')"),
            )
            .await
            .expect_err("expected Compensation administration required");
        assert!(
            err.matches("Compensation administration required"),
            "unexpected error: {err}"
        );

        let org = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values('{org}','Fictional pricing company')"
        ))
        .await?;

        let mut day: i64 = 0;
        let mut create_job = || {
            day += 4;
            let d = day;
            let db = db.clone();
            let org = org.clone();
            let admin = admin.clone();
            async move {
                let template = random_uuid();
                let run = random_uuid();
                let job = random_uuid();
                db.sql(&format!(
                    "insert into public.course_templates(id,title) values('{template}','Fictional priced teaching');\
                     insert into public.course_runs(id,template_id,organisation_id) values('{run}','{template}','{org}');\
                     insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract) values('{job}','{run}','Fictional priced teaching','Fictional pricing company','online','published',0,0,'EUR','per_day','Immutable priced terms',false);\
                     insert into public.job_sessions(job_id,starts_at,ends_at) values('{job}',timestamptz '2040-01-01 09:00Z'+interval '{d} day',timestamptz '2040-01-01 12:00Z'+interval '{d} day'),('{job}',timestamptz '2040-01-02 09:00Z'+interval '{d} day',timestamptz '2040-01-02 12:00Z'+interval '{d} day')"
                ))
                .await?;
                db.actor(
                    &admin,
                    &format!("select public.set_job_commission('{job}',1000,2000,null)"),
                )
                .await?;
                Ok::<String, QaError>(job)
            }
        };

        let job = create_job().await?;
        let teacher_offers = offers(&db, &teacher).await?;
        let quote = find_by_id(&teacher_offers, &job);
        assert_num_eq(&quote["amount"], 500.0);
        assert_num_eq(&quote["total_amount"], 1000.0);

        let accepted = db
            .actor_json(
                &teacher,
                &format!(
                    "select public.claim_job('{job}','{}',{})",
                    random_uuid(),
                    quote["terms_version"]
                ),
            )
            .await?;
        assert_eq!(accepted["status"], "confirmed", "accepted={accepted}");

        let update = json!({
            "p_user_id": teacher,
            "p_mode": "daily",
            "p_percent": 50,
            "p_daily_rate": 200,
            "p_currency": "EUR",
            "p_expected_version": defaults["version"],
        });
        rpc_request("save_lecturer_compensation", &update)?;

        let saved = db
            .actor_json(
                &admin,
                &format!(
                    "select public.save_lecturer_compensation('{}','{}',{},{},'{}',{})",
                    update["p_user_id"].as_str().unwrap(),
                    update["p_mode"].as_str().unwrap(),
                    update["p_percent"],
                    update["p_daily_rate"],
                    update["p_currency"].as_str().unwrap(),
                    update["p_expected_version"],
                ),
            )
            .await?;
        rpc_response("save_lecturer_compensation", 200, &saved)?;
        assert_eq!(saved["version"], 2);
        assert_eq!(saved["is_customized"], true);

        let claim_id = accepted["claim_id"].as_str().unwrap();
        let untouched = db
            .sql(&format!(
                "select amount||':'||total_amount from public.job_claims where id='{claim_id}'"
            ))
            .await?;
        assert_eq!(untouched, "500.00:1000.00");

        let second = create_job().await?;
        let second_offers = offers(&db, &teacher).await?;
        let daily = find_by_id(&second_offers, &second);
        assert_num_eq(&daily["amount"], 200.0);
        assert_num_eq(&daily["total_amount"], 400.0);

        let candidates = db
            .actor_json(
                &admin,
                &format!("select public.manual_assignment_candidates('{second}')"),
            )
            .await?;
        rpc_response("manual_assignment_candidates", 200, &candidates)?;

        let mgr_candidates = db
            .actor_json(
                &manager,
                &format!("select public.manual_assignment_candidates('{second}')"),
            )
            .await?;
        rpc_response("manual_assignment_candidates", 200, &mgr_candidates)?;
        assert!(
            mgr_candidates
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["quote"].is_null())
        );

        let target = find_by_id(&candidates, &teacher);
        assert_eq!(target["eligibility"], "eligible");
        assert_num_eq(&target["quote"]["total_amount"], 400.0);

        let lifecycle = db
            .actor_json(
                &admin,
                &format!("select public.job_lifecycle('{second}')"),
            )
            .await?;
        assert_num_eq(&lifecycle["max_net_budget"], 2000.0);

        let key = random_uuid();
        let err = db
            .actor(
                &peer,
                &format!(
                    "select public.manual_assign_job('{second}','{teacher}',{}, {},'{key}')",
                    target["terms_version"], lifecycle["version"]
                )
                .replace(", ", ","),
            )
            .await
            .expect_err("expected Job management required");
        assert!(
            err.matches("Job management required"),
            "unexpected error: {err}"
        );

        let assigned = db
            .actor_json(
                &admin,
                &format!(
                    "select public.manual_assign_job('{second}','{teacher}',{},{},'{key}')",
                    target["terms_version"], lifecycle["version"]
                ),
            )
            .await?;
        rpc_response("manual_assign_job", 200, &assigned)?;
        assert_eq!(assigned["status"], "confirmed");

        let repeated = db
            .actor_json(
                &admin,
                &format!(
                    "select public.manual_assign_job('{second}','{teacher}',{},{},'{key}')",
                    target["terms_version"], lifecycle["version"]
                ),
            )
            .await?;
        rpc_response("manual_assign_job", 200, &repeated)?;
        assert_eq!(repeated["claim_id"], assigned["claim_id"]);

        let assigned_claim_id = assigned["claim_id"].as_str().unwrap();
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id='{assigned_claim_id}' and released_at is null"
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select lecturer_net_total_amount||':'||platform_total_amount from private.claim_revenue_ledger where claim_id='{assigned_claim_id}'"
            ))
            .await?,
            "400.00:1600.00"
        );
        println!(
            "PASS default percentage, fixed daily rate, real self/manual complete-block claims and immutable earlier snapshots"
        );

        let third = create_job().await?;
        let third_offers_before = offers(&db, &teacher).await?;
        let old = find_by_id(&third_offers_before, &third);
        db.actor(
            &admin,
            &format!("select public.save_lecturer_compensation('{teacher}','percent',60,200,'EUR',2)"),
        )
        .await?;
        assert_eq!(
            db.actor_json(
                &teacher,
                &format!(
                    "select public.claim_job('{third}','{}',{})",
                    random_uuid(),
                    old["terms_version"]
                ),
            )
            .await?["status"],
            "terms_changed"
        );
        let err = db
            .actor(
                &admin,
                &format!("select public.save_lecturer_compensation('{teacher}','percent',70,200,'EUR',2)"),
            )
            .await
            .expect_err("expected Compensation changed");
        assert!(
            err.matches("Compensation changed"),
            "unexpected error: {err}"
        );

        let management = db
            .actor_json(
                &manager,
                &format!("select public.manual_assignment_candidates('{third}')"),
            )
            .await?;
        assert!(find_by_id(&management, &teacher)["quote"].is_null());

        // An old global rank-policy edit must never override a person's configured pay.
        let third_offers_personal = offers(&db, &teacher).await?;
        let personal = find_by_id(&third_offers_personal, &third).clone();
        db.actor(
            &admin,
            "select public.configure_compensation_policy(31,73,0)",
        )
        .await?;
        assert_eq!(
            config(&db, &admin, &peer).await?,
            json!({
                "mode": defaults["mode"],
                "percent": 31.0,
                "daily_rate": defaults["daily_rate"],
                "currency": defaults["currency"],
                "version": defaults["version"],
                "is_customized": defaults["is_customized"],
            })
        );
        assert_eq!(
            config(&db, &admin, &senior).await?,
            json!({
                "mode": defaults["mode"],
                "percent": 73.0,
                "daily_rate": defaults["daily_rate"],
                "currency": defaults["currency"],
                "version": defaults["version"],
                "is_customized": defaults["is_customized"],
            })
        );
        let third_offers_after = offers(&db, &teacher).await?;
        assert_eq!(find_by_id(&third_offers_after, &third), &personal);
        assert_num_eq(&personal["total_amount"], 1200.0);
        let peer_third_offers = offers(&db, &peer).await?;
        assert_num_eq(&find_by_id(&peer_third_offers, &third)["total_amount"], 1000.0);

        db.actor(
            &admin,
            &format!("select public.save_lecturer_compensation('{teacher}','daily',60,1200,'EUR',3)"),
        )
        .await?;
        let teacher_third_unavail = offers(&db, &teacher).await?;
        assert!(find_by_id(&teacher_third_unavail, &third)["total_amount"].is_null());
        assert_eq!(
            db.actor_json(
                &teacher,
                &format!(
                    "select public.claim_job('{third}','{}',{})",
                    random_uuid(),
                    personal["terms_version"]
                ),
            )
            .await?["status"],
            "quote_unavailable"
        );
        let err = db
            .actor(
                &admin,
                &format!("select public.save_lecturer_compensation('{teacher}','daily',60,'NaN','EUR',4)"),
            )
            .await
            .expect_err("expected Invalid error");
        assert!(err.matches("Invalid"), "unexpected error: {err}");
        println!(
            "PASS current pricing version invalidates stale consent; stale settings and unauthorized private rates denied"
        );

        let err = set_price(&db, &manager, &third, "30")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "unexpected error: {err}");
        let err = pricing(&db, &manager, &third)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "unexpected error: {err}");
        let err = set_price(&db, &admin, &third, "22.555")
            .await
            .expect_err("expected 22023 Invalid commission");
        assert!(
            err.matches("22023") && err.message.contains("Invalid commission"),
            "unexpected error: {err}"
        );

        set_price(&db, &admin, &third, "30").await?;
        let third_pricing = pricing(&db, &admin, &third).await?;
        assert_eq!(third_pricing["regular_lecturer_percent"].as_f64(), Some(70.0));
        assert_eq!(third_pricing["senior_lecturer_percent"].as_f64(), Some(70.0));
        assert_eq!(third_pricing["policy_version"], 1);
        assert_eq!(third_pricing["platform_percent_override"].as_f64(), Some(30.0));
        for who in [&teacher, &peer, &senior] {
            let scoped_offers = offers(&db, who).await?;
            let scoped_quote = find_by_id(&scoped_offers, &third);
            assert_num_eq(&scoped_quote["amount"], 700.0);
            assert_num_eq(&scoped_quote["total_amount"], 1400.0);
            let err = pricing(&db, who, &third).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "unexpected error: {err}");
        }

        set_price(&db, &admin, &third, "0").await?;
        let senior_offers_0 = offers(&db, &senior).await?;
        assert_num_eq(&find_by_id(&senior_offers_0, &third)["total_amount"], 2000.0);
        set_price(&db, &admin, &third, "100").await?;
        let senior_offers_100 = offers(&db, &senior).await?;
        assert_num_eq(&find_by_id(&senior_offers_100, &third)["total_amount"], 0.0);
        set_price(&db, &admin, &third, "null").await?;
        let third_pricing_null = pricing(&db, &admin, &third).await?;
        assert_eq!(third_pricing_null["regular_lecturer_percent"].as_f64(), Some(31.0));
        assert_eq!(third_pricing_null["senior_lecturer_percent"].as_f64(), Some(73.0));
        assert_eq!(third_pricing_null["policy_version"], 1);
        let teacher_offers_null = offers(&db, &teacher).await?;
        assert!(find_by_id(&teacher_offers_null, &third)["total_amount"].is_null());
        let peer_offers_null = offers(&db, &peer).await?;
        assert_num_eq(&find_by_id(&peer_offers_null, &third)["total_amount"], 620.0);

        let create_payload = json!({
            "customer_name": "Fictional pricing company",
            "title": "Management own offer",
            "delivery_type": "online",
            "status": "published",
            "terms": "Reviewed explicit quote",
            "requires_contract": false,
            "gross_amount": 1000,
            "gross_total_amount": 2000,
            "currency": "EUR",
            "rate_unit": "per_day",
            "sessions": [{
                "starts_at": "2040-06-07T08:00:00Z",
                "ends_at": "2040-06-07T12:00:00Z"
            }],
        })
        .to_string();
        let create_req_id = random_uuid();
        let create_scoped = |user: &str, percent: &str| {
            let db = db.clone();
            let create_payload = create_payload.clone();
            let create_req_id = create_req_id.clone();
            let org = org.clone();
            let user = user.to_owned();
            let percent = percent.to_owned();
            async move {
                db.actor(
                    &user,
                    &format!(
                        "select public.create_capacity_job('{create_payload}',1,'{create_req_id}','{org}',{percent})"
                    ),
                )
                .await
            }
        };

        let err = create_scoped(&manager, "null")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "unexpected error: {err}");
        let err = create_scoped(&peer, "25").await.expect_err("expected 42501");
        assert!(err.matches("42501"), "unexpected error: {err}");

        let scoped = create_scoped(&manager, "25").await?;
        assert_eq!(create_scoped(&manager, "25").await?, scoped);
        let err = create_scoped(&manager, "30")
            .await
            .expect_err("expected 22023 idempotency conflict");
        assert!(
            err.matches("22023") && err.message.contains("idempotency conflict"),
            "unexpected error: {err}"
        );

        let manager_pricing = pricing(&db, &manager, &scoped).await?;
        assert_num_eq(&manager_pricing["platform_percent_override"], 25.0);
        assert_num_eq(&manager_pricing["gross_total_amount"], 2000.0);

        let err = db
            .actor(&manager, "select * from public.commission_report()")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "unexpected error: {err}");
        let err = db
            .actor(
                &manager,
                &format!("select public.lecturer_compensation('{teacher}')"),
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "unexpected error: {err}");
        let err = set_price(&db, &manager, &scoped, "null")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "unexpected error: {err}");

        let before_edit_offers = offers(&db, &teacher).await?;
        let before_edit = find_by_id(&before_edit_offers, &scoped);
        set_price(&db, &manager, &scoped, "32.25").await?;
        assert_eq!(
            db.sql(&format!(
                "select amount||':'||total_amount from public.jobs where id='{scoped}'"
            ))
            .await?,
            "0.00:0.00"
        );
        assert_eq!(
            db.actor_json(
                &teacher,
                &format!(
                    "select public.claim_job('{scoped}','{}',{})",
                    random_uuid(),
                    before_edit["terms_version"]
                ),
            )
            .await?["status"],
            "terms_changed"
        );
        let current_offers = offers(&db, &teacher).await?;
        let current_quote = find_by_id(&current_offers, &scoped);
        assert_num_eq(&current_quote["total_amount"], 1355.0);

        let scoped_acceptance = db
            .actor_json(
                &teacher,
                &format!(
                    "select public.claim_job('{scoped}','{}',{})",
                    random_uuid(),
                    current_quote["terms_version"]
                ),
            )
            .await?;
        assert_eq!(scoped_acceptance["status"], "confirmed");

        let err = set_price(&db, &manager, &scoped, "40")
            .await
            .expect_err("expected 22023 Only unaccepted offers");
        assert!(
            err.matches("22023") && err.message.contains("Only unaccepted offers"),
            "unexpected error: {err}"
        );
        let err = set_price(&db, &admin, &scoped, "40")
            .await
            .expect_err("expected 22023 Only unaccepted offers");
        assert!(
            err.matches("22023") && err.message.contains("Only unaccepted offers"),
            "unexpected error: {err}"
        );

        let scoped_claim_id = scoped_acceptance["claim_id"].as_str().unwrap();
        assert_eq!(
            db.sql(&format!(
                "select lecturer_net_total_amount||':'||platform_total_amount from private.claim_revenue_ledger where claim_id='{scoped_claim_id}'"
            ))
            .await?,
            "1355.00:645.00"
        );
        println!(
            "PASS explicit offer pricing and scoped Management access, retries, stale consent and immutable revenue"
        );
        Ok(())
    })
    .await
    .expect("db_manual_pricing failed");
}

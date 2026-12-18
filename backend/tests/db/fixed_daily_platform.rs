//! Ported from `scripts/fixed-daily-platform-db-tests.mjs`.
//! Tests exact fixed daily margins through native authoring, quotes and accepted revenue.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn json_arg(data: &Value) -> String {
    format!("{}::jsonb", q(&data.to_string()))
}

fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if na == nb {
                return true;
            }
            match (na.as_f64(), nb.as_f64()) {
                (Some(fa), Some(fb)) => fa == fb,
                _ => false,
            }
        }
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        json_eq(actual, expected),
        "JSON mismatch:\n  actual: {actual}\nexpected: {expected}"
    );
}

async fn rpc(db: &TestDatabase, who: &str, expression: &str) -> Result<String, QaError> {
    db.actor(who, &format!("select {expression}")).await
}

async fn rpc_json(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select {expression}")).await
}

#[tokio::test]
async fn db_fixed_daily_platform() {
    if !crate::qa::require_portal_test_mode("db_fixed_daily_platform") {
        return;
    }

    with_default_test_database("fixed_daily_platform", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let company = random_uuid();
        let org = random_uuid();
        let run = random_uuid();
        let template = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id) values ({}),({}),({}),({});
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'management'),({},'lecturer'),({},'client');
    insert into public.organisations(id,name) values ({},'Fictional fixed fee company');
    insert into public.course_templates(id,title) values ({},'Fictional fixed fee template');
    insert into public.course_runs(id,template_id,organisation_id,time_zone,delivery_type)
      values ({},{},{},'Europe/Berlin','online');
    insert into public.course_sessions(course_run_id,starts_at,ends_at) values
      ({},'2042-06-07T08:00:00+02:00','2042-06-07T10:00:00+02:00'),
      ({},'2042-06-07T23:30:00+02:00','2042-06-08T00:00:00+02:00'),
      ({},'2042-06-08T09:00:00+02:00','2042-06-08T10:00:00+02:00');",
            q(&admin),
            q(&manager),
            q(&teacher),
            q(&company),
            q(&admin),
            q(&manager),
            q(&teacher),
            q(&company),
            q(&org),
            q(&template),
            q(&run),
            q(&template),
            q(&org),
            q(&run),
            q(&run),
            q(&run),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&teacher], true).await?;

        let base = json!({
            "title": "Fictional fixed daily course",
            "description": "Fictional planning brief",
            "time_zone": "Europe/Berlin",
            "delivery_type": "online",
            "gross_amount": 1234.56,
            "gross_total_amount": 1234.56,
            "currency": "EUR",
            "rate_unit": "fixed_total",
            "status": "published",
            "terms": "Fictional reviewed terms",
            "requires_contract": false,
            "topic_ids": [],
            "platform_share_per_teaching_day": 137.13,
            "sessions": [
                { "starts_at": "2042-06-07T08:00:00+02:00", "ends_at": "2042-06-07T10:00:00+02:00" },
                { "starts_at": "2042-06-07T23:30:00+02:00", "ends_at": "2042-06-08T00:00:00+02:00" },
                { "starts_at": "2042-06-08T09:00:00+02:00", "ends_at": "2042-06-08T10:00:00+02:00" },
            ],
        });

        let standalone = |who: &str, body: &Value, request: &str, percent: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!(
                "public.create_capacity_job({},1,{},{},{percent})",
                json_arg(body),
                q(request),
                q(&org)
            );
            async move { rpc(&db, &who, &expr).await }
        };
        let policy = |who: &str, job: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!("public.commission_offer_policy({})", q(job));
            async move { rpc_json(&db, &who, &expr).await }
        };
        let detail = |who: &str, job: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!("public.job_detail({})", q(job));
            async move { rpc_json(&db, &who, &expr).await }
        };
        let split = |job: &str| {
            let db = db.clone();
            let query = format!(
                "select jsonb_build_array(gross_total_amount,lecturer_net_total_amount,
    platform_total_amount,platform_share_per_teaching_day) from private.job_commission_offers where job_id={}",
                q(job)
            );
            async move { db.sql_json(&query).await }
        };

        let request = random_uuid();
        let job = standalone(&admin, &base, &request, "null").await?;
        assert_eq!(standalone(&admin, &base, &request, "null").await?, job);

        let mut bad_daily_retry = base.clone();
        bad_daily_retry["platform_share_per_teaching_day"] = json!(137.14);
        let err = standalone(&admin, &bad_daily_retry, &request, "null")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = standalone(&admin, &base, &random_uuid(), "21.5")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let mut bad_precision = base.clone();
        bad_precision["platform_share_per_teaching_day"] = json!(137.131);
        let err = standalone(&admin, &bad_precision, &random_uuid(), "null")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let mut bad_excess = base.clone();
        bad_excess["platform_share_per_teaching_day"] = json!(618);
        let err = standalone(&admin, &bad_excess, &random_uuid(), "null")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        for who in [&teacher, &company] {
            let err = standalone(who, &base, &random_uuid(), "null")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }

        assert_json_eq(&split(&job).await?, &json!([1234.56, 960.30, 274.26, 137.13]));
        let record = policy(&admin, &job).await?;
        assert_eq!(record["platform_total_amount"].as_f64(), Some(274.26));
        assert_eq!(
            record["platform_share_per_teaching_day"].as_f64(),
            Some(137.13)
        );
        assert!(record.get("platform_percent_override").is_none());
        let reg_pct = record["regular_lecturer_percent"]
            .as_f64()
            .expect("regular_lecturer_percent");
        assert_ne!(((1234.56 * reg_pct) / 100.0 * 100.0).round() / 100.0, 960.30);

        let offer = detail(&teacher, &job).await?;
        assert_eq!(offer["total_amount"].as_f64(), Some(960.30));
        assert_eq!(offer["amount"].as_f64(), Some(960.30));
        for field in [
            "platform_share_per_teaching_day",
            "platform_total_amount",
            "gross_total_amount",
        ] {
            assert!(offer.get(field).is_none());
        }
        for who in [&teacher, &company, &manager] {
            let err = policy(who, &job).await.expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        println!(
            "PASS Two half-open local days give an exact cent result that the rounded percentage cannot reproduce; projections preserve scope"
        );

        let terms_version = offer["terms_version"].as_i64().expect("terms_version");
        let claim = rpc_json(
            &db,
            &teacher,
            &format!(
                "public.claim_job({},{},{terms_version})",
                q(&job),
                q(&random_uuid())
            ),
        )
        .await?;
        assert_eq!(claim["status"], "confirmed");
        let claim_id = claim["claim_id"].as_str().expect("claim_id");
        let ledger_query = format!(
            "select jsonb_build_array(ledger.gross_total_amount,ledger.lecturer_net_total_amount,ledger.platform_total_amount,
    claim.total_amount) from private.claim_revenue_ledger ledger join public.job_claims claim on claim.id=ledger.claim_id where ledger.claim_id={}",
            q(claim_id)
        );
        let accepted = db.sql_json(&ledger_query).await?;
        assert_json_eq(&accepted, &json!([1234.56, 960.30, 274.26, 960.30]));

        let err = rpc(
            &db,
            &admin,
            &format!("public.set_job_commission({},1400,1400,null)", q(&job)),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = rpc(
            &db,
            &admin,
            &format!("public.set_job_commission_daily({},1400,1400,150)", q(&job)),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let rechecked = db
            .sql_json(&format!(
                "select jsonb_build_array(ledger.gross_total_amount,ledger.lecturer_net_total_amount,
    ledger.platform_total_amount,claim.total_amount) from private.claim_revenue_ledger ledger
    join public.job_claims claim on claim.id=ledger.claim_id where ledger.claim_id={}",
                q(claim_id)
            ))
            .await?;
        assert_json_eq(&rechecked, &accepted);
        assert_json_eq(&split(&job).await?, &json!([1234.56, 960.30, 274.26, 137.13]));
        println!("PASS The native confirmed claim captures immutable customer, lecturer and platform totals");

        let defaults = rpc_json(
            &db,
            &manager,
            &format!("public.course_run_job_defaults({})", q(&run)),
        )
        .await?;
        let course_offer = json!({
            "status": "draft",
            "gross_amount": 500,
            "gross_total_amount": 1000,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Fictional course terms",
            "requires_contract": false,
            "source_revision": defaults["source_revision"],
            "platform_share_per_teaching_day": 123.45,
        });
        let course_request = random_uuid();
        let create_course = |body: &Value| {
            let db = db.clone();
            let manager = manager.clone();
            let expr = format!(
                "public.create_course_run_job({},{},null,{})",
                q(&run),
                json_arg(body),
                q(&course_request)
            );
            async move { rpc(&db, &manager, &expr).await }
        };
        let course_job = create_course(&course_offer).await?;
        assert_eq!(create_course(&course_offer).await?, course_job);

        let mut bad_course_offer = course_offer.clone();
        bad_course_offer["platform_share_per_teaching_day"] = json!(122.45);
        let err = create_course(&bad_course_offer)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_json_eq(&split(&course_job).await?, &json!([1000, 753.10, 246.90, 123.45]));
        assert_eq!(
            policy(&manager, &course_job).await?["platform_total_amount"].as_f64(),
            Some(246.90)
        );

        let copy_options = json!({
            "template": "copy",
            "title": "Fictional fixed pricing copy",
            "schedule": "same",
            "offer_id": course_job,
            "delivery": false,
            "venue": false,
            "preparation": false,
            "contact": false,
            "materials": false,
        });
        let copy_course = |action: &str, revision: &str, request: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let expr = format!(
                "public.copy_training_course({},{},{},{revision},{request})",
                q(&run),
                q(action),
                json_arg(&copy_options)
            );
            async move { rpc_json(&db, &admin, &expr).await }
        };
        let review = copy_course("preview", "null", "null").await?;
        let review_rev = review["revision"].as_str().expect("revision");
        let fresh_run = copy_course("save", &q(review_rev), &q(&random_uuid())).await?;
        let fresh_run_id = fresh_run["course_run_id"].as_str().expect("course_run_id");
        let fresh_job = db
            .sql(&format!(
                "select id from public.jobs where course_run_id={}",
                q(fresh_run_id)
            ))
            .await?;
        assert_json_eq(&split(&fresh_job).await?, &json!([1000, 753.10, 246.90, 123.45]));

        let mut portable = rpc_json(
            &db,
            &manager,
            &format!(
                "public.course_json_export(null,null,{},false,false,false)",
                q(&course_job)
            ),
        )
        .await?;
        assert_eq!(
            portable["offer"]["pricing"]["platform_share_per_teaching_day"].as_f64(),
            Some(123.45)
        );
        assert!(portable["offer"]["pricing"].get("platform_percent").is_none());

        let read_portable = |pack: &Value| {
            let db = db.clone();
            let admin = admin.clone();
            let expr = format!(
                "public.import_course_json({},{},{},false)",
                q(&random_uuid()),
                q(&org),
                json_arg(pack)
            );
            async move { rpc_json(&db, &admin, &expr).await }
        };
        let copied = read_portable(&portable).await?;
        assert_json_eq(
            &split(copied["job_id"].as_str().expect("job_id")).await?,
            &json!([1000, 753.10, 246.90, 123.45]),
        );

        // Authoring another destination date preserves the exact daily policy
        // and recalculates the fee, while the actual original claim stays intact.
        portable["run"]["sessions"]
            .as_array_mut()
            .expect("sessions")
            .push(json!({
                "starts_at": "2042-06-09T08:00:00+02:00",
                "ends_at": "2042-06-09T09:00:00+02:00",
            }));
        let longer = read_portable(&portable).await?;
        assert_json_eq(
            &split(longer["job_id"].as_str().expect("job_id")).await?,
            &json!([1000, 629.65, 370.35, 123.45]),
        );

        let mut bad_portable = portable.clone();
        bad_portable["offer"]["pricing"]["platform_percent"] = json!(25);
        let err = read_portable(&bad_portable)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_json_eq(&split(&job).await?, &json!([1234.56, 960.30, 274.26, 137.13]));
        println!(
            "PASS Portable exchange preserves the exact daily fee and calculates the destination teaching days without rewriting the original claim"
        );

        rpc(
            &db,
            &manager,
            &format!("public.set_job_commission({},600,1200,null)", q(&course_job)),
        )
        .await?;
        assert_json_eq(
            &split(&course_job).await?,
            &json!([1200, 953.10, 246.90, 123.45]),
        );

        db.sql(&format!(
            "insert into public.job_sessions(job_id,starts_at,ends_at) values ({},'2042-06-09T08:00:00+02:00','2042-06-09T09:00:00+02:00')",
            q(&course_job)
        ))
        .await?;
        assert_eq!(
            policy(&manager, &course_job).await?["platform_total_amount"].as_f64(),
            Some(370.35)
        );
        db.sql(&format!(
            "update public.jobs set status='published' where id={}",
            q(&course_job)
        ))
        .await?;
        let report = rpc_json(
            &db,
            &admin,
            &format!(
                "to_jsonb(row) from public.commission_report({}) row where row.job_id={}",
                q(&org),
                q(&course_job)
            ),
        )
        .await?;
        assert_eq!(report["gross_total_amount"].as_f64(), Some(1200.0));
        assert_eq!(report["lecturer_net_total_amount"].as_f64(), Some(829.65));
        assert_eq!(report["platform_total_amount"].as_f64(), Some(370.35));

        let job_report = |who: &str, job_id: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let arg = job_id.map_or_else(|| "null".to_owned(), q);
            let expr = format!(
                "coalesce(jsonb_agg(row order by claim_id), '[]') from public.job_commission_report({arg}) row"
            );
            async move { rpc_json(&db, &who, &expr).await }
        };
        assert_json_eq(&job_report(&admin, Some(&course_job)).await?, &json!([report]));
        let expected_job_report = rpc_json(
            &db,
            &admin,
            &format!(
                "jsonb_agg(row order by claim_id) from public.commission_report(null) row where job_id={}",
                q(&job)
            ),
        )
        .await?;
        assert_json_eq(&job_report(&admin, Some(&job)).await?, &expected_job_report);
        assert_json_eq(&job_report(&admin, Some(&random_uuid())).await?, &json!([]));

        let err = job_report(&admin, None).await.expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        for who in [&manager, &teacher, &company] {
            let err = job_report(who, Some(&course_job))
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        for role in ["anon", "service_role"] {
            assert_eq!(
                db.sql(&format!(
                    "select has_function_privilege({}, 'public.job_commission_report(uuid)', 'EXECUTE')",
                    q(role)
                ))
                .await?,
                "f"
            );
        }
        assert_eq!(
            db.sql("select has_table_privilege('authenticated', 'private.commission_report_rows', 'SELECT')")
                .await?,
            "f"
        );
        println!(
            "PASS Exact job report agrees with the existing offer and accepted ledger and enforces the gross finance boundary"
        );

        let forecast = rpc_json(
            &db,
            &admin,
            "public.finance_forecast('2042-06-01','2042-07-01','full',1)",
        )
        .await?;
        assert_eq!(
            forecast["months"][0]["pipeline_lecturer_cost_known"].as_f64(),
            Some(829.65)
        );
        assert_eq!(
            forecast["months"][0]["pipeline_margin_known"].as_f64(),
            Some(370.35)
        );
        assert_eq!(
            forecast["months"][0]["accepted_margin_known"].as_f64(),
            Some(274.26)
        );

        rpc(
            &db,
            &manager,
            &format!("public.set_job_commission({},600,1200,40)", q(&course_job)),
        )
        .await?;
        assert_json_eq(&split(&course_job).await?, &json!([1200, 720, 480, null]));

        let err = rpc(
            &db,
            &teacher,
            &format!(
                "public.set_job_commission_daily({},650,1300,111.11)",
                q(&course_job)
            ),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        let err = rpc(
            &db,
            &manager,
            &format!(
                "public.set_job_commission_daily({},650,1300,null)",
                q(&course_job)
            ),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = rpc(
            &db,
            &manager,
            &format!(
                "public.set_job_commission_daily({},650,1300,111.111)",
                q(&course_job)
            ),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let set_fixed = || {
            let db = db.clone();
            let manager = manager.clone();
            let expr = format!(
                "public.set_job_commission_daily({},650,1300,111.11)",
                q(&course_job)
            );
            async move { rpc(&db, &manager, &expr).await }
        };
        set_fixed().await?;
        assert_json_eq(
            &split(&course_job).await?,
            &json!([1300, 966.67, 333.33, 111.11]),
        );

        let revised = db
            .sql(&format!(
                "select terms_version from public.jobs where id={}",
                q(&course_job)
            ))
            .await?;
        set_fixed().await?;
        assert_eq!(
            db.sql(&format!(
                "select terms_version from public.jobs where id={}",
                q(&course_job)
            ))
            .await?,
            revised
        );

        for role in ["anon", "authenticated", "service_role"] {
            assert_eq!(
                db.sql(&format!(
                    "select has_function_privilege({}, 'public.set_job_commission_daily(uuid,numeric,numeric,numeric)', 'EXECUTE')",
                    q(role)
                ))
                .await?,
                if role == "authenticated" { "t" } else { "f" }
            );
        }

        let exact = || {
            let db = db.clone();
            let manager = manager.clone();
            let expr = format!(
                "public.set_job_commission_fixed_total({},650,1300,333.32)",
                q(&course_job)
            );
            async move { rpc(&db, &manager, &expr).await }
        };
        let err = rpc(
            &db,
            &teacher,
            &format!(
                "public.set_job_commission_fixed_total({},650,1300,333.32)",
                q(&course_job)
            ),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        exact().await?;
        assert_json_eq(
            &split(&course_job).await?,
            &json!([1300, 966.68, 333.32, null]),
        );
        let exact_quote = db
            .sql(&format!(
                "select private.lecturer_job_quote({},{})->>'total_amount'",
                q(&teacher),
                q(&course_job)
            ))
            .await?;
        assert_eq!(exact_quote, "966.68");
        let exact_version = db
            .sql(&format!(
                "select terms_version from public.jobs where id={}",
                q(&course_job)
            ))
            .await?;
        exact().await?;
        assert_eq!(
            db.sql(&format!(
                "select terms_version from public.jobs where id={}",
                q(&course_job)
            ))
            .await?,
            exact_version
        );

        db.sql(&format!(
            "delete from public.job_sessions where job_id={} and course_session_id is null",
            q(&course_job)
        ))
        .await?;
        let mut exact_portable = rpc_json(
            &db,
            &manager,
            &format!(
                "public.course_json_export(null,null,{},false,false,false)",
                q(&course_job)
            ),
        )
        .await?;
        assert_eq!(
            exact_portable["offer"]["pricing"]["platform_share_fixed_total"].as_f64(),
            Some(333.32)
        );
        assert!(
            exact_portable["offer"]["pricing"]
                .get("platform_percent")
                .is_none()
        );
        exact_portable["run"]["sessions"] = json!([
            { "starts_at": "2042-06-10T08:00:00+02:00", "ends_at": "2042-06-10T09:00:00+02:00" },
        ]);
        assert_json_eq(
            &split(
                read_portable(&exact_portable).await?["job_id"]
                    .as_str()
                    .expect("job_id"),
            )
            .await?,
            &json!([1300, 966.68, 333.32, null]),
        );

        let mut bad_exact_portable = exact_portable.clone();
        bad_exact_portable["offer"]["pricing"]["platform_share_per_teaching_day"] = json!(150);
        let err = read_portable(&bad_exact_portable)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        db.sql(&format!(
            "insert into public.job_sessions(job_id,starts_at,ends_at) values
    ({},'2042-06-09T08:00:00+02:00','2042-06-09T09:00:00+02:00')",
            q(&course_job)
        ))
        .await?;
        set_fixed().await?;
        assert_json_eq(
            &split(&course_job).await?,
            &json!([1300, 966.67, 333.33, 111.11]),
        );

        let mut no_margin_body = base.clone();
        no_margin_body["platform_share_per_teaching_day"] = json!(0);
        let no_margin = standalone(&admin, &no_margin_body, &random_uuid(), "null").await?;
        assert_json_eq(&split(&no_margin).await?, &json!([1234.56, 1234.56, 0, 0]));
        println!(
            "PASS Owned drafts persist the selected exact rule, support zero, retain it on gross repricing and permit an explicit percent change"
        );

        // The dashboard reuses confirmed ledger amounts and retains currencies with
        // only an open offer, without granting direct access to the finance view.
        let mut chf_body = base.clone();
        chf_body["currency"] = json!("CHF");
        standalone(&admin, &chf_body, &random_uuid(), "null").await?;
        let dashboard = rpc_json(
            &db,
            &admin,
            "coalesce(jsonb_agg(row order by currency), '[]')
    from public.dashboard_financial_summary() row",
        )
        .await?;
        let mapped: Vec<Value> = dashboard
            .as_array()
            .expect("dashboard array")
            .iter()
            .map(|r| json!([r["kind"], r["currency"], r["amount"], r["accepted_gross"]]))
            .collect();
        assert_json_eq(
            &Value::Array(mapped),
            &json!([["platform", "CHF", 0, 0], ["platform", "EUR", 274.26, 1234.56]]),
        );
        for who in [&manager, &teacher, &company] {
            let err = rpc(
                &db,
                who,
                "* from private.dashboard_platform_financial_summary()",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
        }
        for role in ["anon", "service_role"] {
            assert_eq!(
                db.sql(&format!(
                    "select has_function_privilege({},
      'private.dashboard_platform_financial_summary()','EXECUTE')",
                    q(role)
                ))
                .await?,
                "f"
            );
        }
        println!("PASS Dashboard keeps fixed daily, empty currency and private gross boundaries");

        let mut fixed_body = base.clone();
        let daily = fixed_body
            .as_object_mut()
            .expect("base object")
            .remove("platform_share_per_teaching_day")
            .expect("daily");
        fixed_body["platform_share_fixed_total"] = json!(200.01);
        let fixed_request = random_uuid();
        let published_fixed = standalone(&admin, &fixed_body, &fixed_request, "null").await?;
        assert_eq!(
            standalone(&admin, &fixed_body, &fixed_request, "null").await?,
            published_fixed
        );
        assert_json_eq(
            &split(&published_fixed).await?,
            &json!([1234.56, 1034.55, 200.01, null]),
        );
        assert_eq!(
            detail(&teacher, &published_fixed).await?["total_amount"].as_f64(),
            Some(1034.55)
        );

        let mut bad_fixed_retry = fixed_body.clone();
        bad_fixed_retry["platform_share_fixed_total"] = json!(200.02);
        let err = standalone(&admin, &bad_fixed_retry, &fixed_request, "null")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let mut conflicting_rules = fixed_body.clone();
        conflicting_rules["platform_share_per_teaching_day"] = daily;
        let err = standalone(&admin, &conflicting_rules, &random_uuid(), "null")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let err = standalone(&admin, &fixed_body, &random_uuid(), "25")
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        let another_run = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id,time_zone,delivery_type)
    values ({},{},{},'Europe/Berlin','online');
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
    select {},starts_at,ends_at from public.course_sessions where course_run_id={}",
            q(&another_run),
            q(&template),
            q(&org),
            q(&another_run),
            q(&run),
        ))
        .await?;
        let revision = rpc_json(
            &db,
            &manager,
            &format!("public.course_run_job_defaults({})", q(&another_run)),
        )
        .await?["source_revision"]
            .clone();
        let linked_request = random_uuid();
        let create_fixed_linked = |share: f64| {
            let db = db.clone();
            let manager = manager.clone();
            let body = json!({
                "status": "draft",
                "gross_amount": 500,
                "gross_total_amount": 1000,
                "currency": "EUR",
                "rate_unit": "per_day",
                "terms": "Fictional fixed linked offer",
                "requires_contract": false,
                "source_revision": revision,
                "platform_share_fixed_total": share,
            });
            let expr = format!(
                "public.create_course_run_job({},{},null,{})",
                q(&another_run),
                json_arg(&body),
                q(&linked_request)
            );
            async move { rpc(&db, &manager, &expr).await }
        };
        let linked_fixed = create_fixed_linked(421.21).await?;
        assert_eq!(create_fixed_linked(421.21).await?, linked_fixed);
        assert_json_eq(&split(&linked_fixed).await?, &json!([1000, 578.79, 421.21, null]));

        let err = create_fixed_linked(421.22)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        println!(
            "PASS Linked and standalone creation persist the exact fixed split and replay the same receipt"
        );

        Ok(())
    })
    .await
    .expect("db_fixed_daily_platform failed");
}

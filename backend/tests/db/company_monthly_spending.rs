//! Ported from `scripts/company-monthly-spending-db-tests.mjs`.
//! Verifies accepted gross ledger aggregation and exact current company-membership boundaries.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn json_eq_js(a: &Value, b: &Value) -> bool {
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
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| json_eq_js(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, v)| ob.get(k).is_some_and(|vb| json_eq_js(v, vb)))
        }
        _ => a == b,
    }
}

fn assert_json_eq_js(left: &Value, right: &Value, label: &str) {
    assert!(
        json_eq_js(left, right),
        "{label}: expected {left} == {right}"
    );
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pat: &str) {
    let err = res.expect_err(&format!("expected error matching {pat}"));
    assert!(err.matches(pat), "expected {pat}, got {err}");
}

fn parse_cents(amount: &str) -> Result<i64, QaError> {
    let (whole, frac) = amount
        .split_once('.')
        .ok_or_else(|| QaError::new(format!("expected 2-decimal amount: {amount}")))?;
    if frac.len() != 2 {
        return Err(QaError::new(format!("expected 2 decimal places: {amount}")));
    }
    let w: i64 = whole
        .parse()
        .map_err(|e| QaError::new(format!("invalid whole part '{whole}': {e}")))?;
    let f: i64 = frac
        .parse()
        .map_err(|e| QaError::new(format!("invalid frac part '{frac}': {e}")))?;
    Ok(w * 100 + f)
}

fn format_cents(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, (cents % 100).abs())
}

async fn add_entry(
    db: &TestDatabase,
    teacher: &str,
    org: &str,
    currency: &str,
    instant: &str,
    gross: &str,
    state: &str,
) -> Result<(), QaError> {
    let job = random_uuid();
    let claim = random_uuid();
    let gross_cents = parse_cents(gross)?;
    let net_cents = gross_cents / 2;
    let platform_cents = gross_cents - net_cents;
    let net = format_cents(net_cents);
    let platform = format_cents(platform_cents);
    db.sql(&format!(
        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
            values({},'Fictional accepted assignment','Fictional customer','online','filled',0,{},'fixed_total',0,'Accepted fictional terms');
          insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,currency,rate_unit,total_amount,terms,terms_version)
            values({},{},{},{},{},0,{},'fixed_total',0,'Accepted fictional terms',1);
          insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,accepted_at)
            values({},{},{},{},{gross},{gross},50,{platform},{net},{net},{},{});",
        q(&job),
        q(currency),
        q(&claim),
        q(&job),
        q(teacher),
        q(&random_uuid()),
        q(state),
        q(currency),
        q(&claim),
        q(&job),
        q(org),
        q(teacher),
        q(currency),
        q(instant),
    ))
    .await?;
    Ok(())
}

async fn actor_aal1_json(db: &TestDatabase, who: &str, sql: &str) -> Result<Value, QaError> {
    let raw = db.actor_with_aal(who, "aal1", sql).await?;
    Ok(serde_json::from_str(&raw)?)
}

fn months_summary(rows: &Value) -> Result<Value, QaError> {
    let list = rows
        .as_array()
        .ok_or_else(|| QaError::new("expected array of monthly rows"))?;
    Ok(Value::Array(
        list.iter()
            .map(|row| json!([row["month_start"], row["gross_amount"], row["claim_count"]]))
            .collect(),
    ))
}

#[tokio::test]
async fn db_company_monthly_spending() {
    if !qa::require_portal_test_mode("db_company_monthly_spending") {
        return;
    }

    with_default_test_database("company_monthly_spend", |db| async move {
        let company_a = random_uuid();
        let company_b = random_uuid();
        let admin = random_uuid();
        let teacher = random_uuid();
        let outsider = random_uuid();
        let org_a = random_uuid();
        let org_b = random_uuid();

        let user_values = [&company_a, &company_b, &admin, &teacher, &outsider]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values
      {user_values};
      insert into public.user_roles(user_id,role) values
        ({},'client'),({},'client'),
        ({},'admin'),({},'lecturer'),({},'client');
      insert into public.organisations(id,name,time_zone) values
        ({},'Fictional Berlin Academy','Europe/Berlin'),
        ({},'Fictional Brisbane College','Australia/Brisbane');
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values({},{}),({},{});",
            q(&company_a),
            q(&company_b),
            q(&admin),
            q(&teacher),
            q(&outsider),
            q(&org_a),
            q(&org_b),
            q(&company_a),
            q(&org_a),
            q(&company_b),
            q(&org_b),
        ))
        .await?;

        for (org, currency, instant, gross, state) in [
            (&org_a, "EUR", "2026-03-31T21:30:00Z", "100.01", "confirmed"),
            (&org_a, "EUR", "2026-03-31T22:30:00Z", "200.02", "cancelled"),
            (&org_a, "AUD", "2026-04-30T22:30:00Z", "50.00", "confirmed"),
            (&org_b, "EUR", "2026-03-31T13:30:00Z", "999.99", "confirmed"),
        ] {
            add_entry(&db, &teacher, org, currency, instant, gross, state).await?;
        }

        let report = |who: &str, org: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let org_arg = org.map_or_else(|| "null".to_owned(), q);
            async move {
                actor_aal1_json(
                    &db,
                    &who,
                    &format!(
                        "select coalesce(jsonb_agg(to_jsonb(row) order by row.organisation_id,row.currency,row.month_start),'[]'::jsonb)\n        from public.company_monthly_accepted_spending({org_arg}) row"
                    ),
                )
                .await
            }
        };

        let own = report(&company_a, None).await?;
        let own_arr = own
            .as_array()
            .ok_or_else(|| QaError::new("expected own rows array"))?;
        assert_eq!(own_arr.len(), 3);
        let own_tuples = Value::Array(
            own_arr
                .iter()
                .map(|row| {
                    json!([
                        row["currency"],
                        row["month_start"],
                        row["gross_amount"],
                        row["claim_count"],
                    ])
                })
                .collect(),
        );
        assert_json_eq_js(
            &own_tuples,
            &json!([
                ["AUD", "2026-05-01", 50, 1],
                ["EUR", "2026-03-01", 100.01, 1],
                ["EUR", "2026-04-01", 200.02, 1],
            ]),
            "own monthly rows",
        );
        let mut keys: Vec<&str> = own_arr[0]
            .as_object()
            .ok_or_else(|| QaError::new("expected row object"))?
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "claim_count",
                "currency",
                "gross_amount",
                "month_start",
                "organisation_id",
                "organisation_name",
                "time_zone",
            ]
        );
        assert!(own_arr.iter().all(|row| row["organisation_id"] == org_a));

        let b_rows = report(&company_b, None).await?;
        let b_tuples = Value::Array(
            b_rows
                .as_array()
                .ok_or_else(|| QaError::new("expected companyB rows"))?
                .iter()
                .map(|row| json!([row["month_start"], row["gross_amount"]]))
                .collect(),
        );
        assert_json_eq_js(
            &b_tuples,
            &json!([["2026-03-01", 999.99]]),
            "companyB rows",
        );

        let missing_org = random_uuid();
        for (who, org) in [
            (&company_a, Some(org_b.as_str())),
            (&company_a, Some(missing_org.as_str())),
            (&admin, None),
            (&teacher, None),
            (&outsider, None),
        ] {
            assert_err_matches(report(who, org).await, "42501");
        }
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.company_monthly_accepted_spending(uuid)','EXECUTE')",
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(
                "select has_table_privilege('authenticated','private.claim_revenue_ledger','SELECT')",
            )
            .await?,
            "f"
        );

        let east = random_uuid();
        let west = random_uuid();
        let fold = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name,time_zone) values
        ({},'Fictional eastern date line','Pacific/Kiritimati'),
        ({},'Fictional western date line','Etc/GMT+12'),
        ({},'Fictional repeated midnight','America/Havana');
      insert into public.client_organisation_memberships(user_id,organisation_id) values
        ({},{}),({},{}),({},{});",
            q(&east),
            q(&west),
            q(&fold),
            q(&company_a),
            q(&east),
            q(&company_a),
            q(&west),
            q(&company_a),
            q(&fold),
        ))
        .await?;

        for (org, instant, gross) in [
            (&east, "2026-02-28T09:59:59.999999Z", "1.00"),
            (&east, "2026-02-28T10:00:00Z", "2.00"),
            (&east, "2027-02-28T09:59:59.999999Z", "3.00"),
            (&east, "2027-02-28T10:00:00Z", "4.00"),
            (&west, "2026-02-01T11:59:59.999999Z", "5.00"),
            (&west, "2026-02-01T12:00:00Z", "6.00"),
            (&west, "2027-02-01T11:59:59.999999Z", "7.00"),
            (&west, "2027-02-01T12:00:00Z", "8.00"),
            (&fold, "2020-11-01T03:59:59.999999Z", "9.00"),
            (&fold, "2020-11-01T04:30:00Z", "10.00"),
            (&fold, "2020-11-01T05:30:00Z", "11.00"),
        ] {
            add_entry(&db, &teacher, org, "EUR", instant, gross, "confirmed").await?;
        }

        let window_query = |org: Option<&str>, since: &str| {
            let org_arg = org.map_or_else(|| "null".to_owned(), q);
            format!(
                "select coalesce(jsonb_agg(to_jsonb(row) order by row.organisation_id,row.currency,row.month_start),'[]'::jsonb)\n        from public.company_monthly_spending_window({org_arg},{}) row",
                q(since),
            )
        };
        let at = "2027-01-31T12:15:00Z";
        let window_report = |who: &str, org: Option<&str>, since: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let sql = window_query(org, since);
            async move { actor_aal1_json(&db, &who, &sql).await }
        };
        let historical_window = |who: &str, since: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let sql = format!(
                "select coalesce(jsonb_agg(to_jsonb(row) order by row.organisation_id,row.currency,row.month_start),'[]'::jsonb)\n        from public.company_monthly_accepted_spending() row\n        where row.month_start between\n          (date_trunc('month', {}::timestamptz at time zone row.time_zone) - interval '11 months')::date\n          and date_trunc('month', {}::timestamptz at time zone row.time_zone)::date",
                q(since),
                q(since),
            );
            async move { actor_aal1_json(&db, &who, &sql).await }
        };

        assert_json_eq_js(
            &window_report(&company_a, None, at).await?,
            &historical_window(&company_a, at).await?,
            "companyA window at",
        );
        assert_json_eq_js(
            &window_report(&company_b, None, at).await?,
            &historical_window(&company_b, at).await?,
            "companyB window at",
        );
        assert_json_eq_js(
            &months_summary(&window_report(&company_a, Some(&east), at).await?)?,
            &json!([["2026-03-01", 2, 1], ["2027-02-01", 3, 1]]),
            "east months",
        );
        assert_json_eq_js(
            &months_summary(&window_report(&company_a, Some(&west), at).await?)?,
            &json!([["2026-02-01", 6, 1], ["2027-01-01", 7, 1]]),
            "west months",
        );
        let before_fold = "2020-11-01T04:30:00Z";
        assert_json_eq_js(
            &window_report(&company_a, None, before_fold).await?,
            &historical_window(&company_a, before_fold).await?,
            "companyA window before_fold",
        );
        assert_json_eq_js(
            &months_summary(&window_report(&company_a, Some(&fold), before_fold).await?)?,
            &json!([["2020-10-01", 9, 1], ["2020-11-01", 21, 2]]),
            "fold months",
        );

        let missing_org_2 = random_uuid();
        for (who, org) in [
            (&company_a, Some(org_b.as_str())),
            (&company_a, Some(missing_org_2.as_str())),
            (&admin, None),
            (&teacher, None),
            (&outsider, None),
        ] {
            assert_err_matches(window_report(who, org, at).await, "42501");
        }
        assert_err_matches(window_report(&company_a, None, "infinity").await, "22023");
        assert_err_matches(
            db.actor_with_aal(
                &company_a,
                "aal1",
                &format!("set local request.method = 'GET'; {}", window_query(None, at)),
            )
            .await,
            "PT405",
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.company_monthly_spending_window(uuid,timestamptz)','EXECUTE')",
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('service_role','public.company_monthly_spending_window(uuid,timestamptz)','EXECUTE')",
            )
            .await?,
            "f"
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()\n      where user_id={} and organisation_id={}",
            q(&company_a),
            q(&org_a),
        ))
        .await?;
        assert_err_matches(window_report(&company_a, Some(&org_a), at).await, "42501");
        assert_json_eq_js(
            &window_report(&company_a, None, at).await?,
            &historical_window(&company_a, at).await?,
            "companyA window after partial removal",
        );
        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(&company_a),
        ))
        .await?;
        assert_err_matches(report(&company_a, None).await, "42501");
        assert_err_matches(window_report(&company_a, None, at).await, "42501");

        println!("PASS Company spending window matches historical rows across date-line bounds and a repeated midnight; exact membership stays current");
        Ok(())
    })
    .await
    .expect("db_company_monthly_spending failed");
}

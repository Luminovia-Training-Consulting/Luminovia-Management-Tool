//! Ported from `scripts/compact-marketplace-db-tests.mjs`.
//! Compare the native card page and original offer response on one fictional dataset.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::{takeover_company_fixture, takeover_lecturer_fixtures};
use crate::qa::util::random_uuid;

fn json_cast(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

fn sql_arg(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => q(s),
        Value::Array(_) | Value::Object(_) => json_cast(value),
    }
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
        "expected JSON {expected}, got {actual}"
    );
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn full_query(filters: &Value, cursor: Option<&Value>, limit: i64) -> String {
    let cursor_sql = cursor.map_or_else(|| "null".to_owned(), json_cast);
    format!(
        "public.job_discovery({},{cursor_sql},{limit})",
        json_cast(filters),
    )
}

fn cards_query(filters: &Value, cursor: Option<&Value>, limit: i64) -> String {
    let cursor_sql = cursor.map_or_else(|| "null".to_owned(), json_cast);
    format!(
        "public.job_discovery('card',{},{cursor_sql},{limit})",
        json_cast(filters),
    )
}

fn exact_query(id: &str) -> String {
    format!("public.job_detail({})", q(id))
}

async fn read(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select {expression}")).await
}

#[tokio::test]
async fn db_compact_marketplace() {
    if !qa::require_portal_test_mode("db_compact_marketplace") {
        return;
    }

    with_default_test_database("compact_marketplace", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let peer = random_uuid();
        let customer = random_uuid();
        let learner = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let topic = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&manager, "management"),
            (&lecturer, "lecturer"),
            (&peer, "lecturer"),
            (&customer, "client"),
            (&learner, "participant"),
        ];
        let first = "d7111111-0000-4000-8000-000000000001";
        let number_of_sessions: i64 = 24;
        let title = "Fictional compact marketplace training";
        let customer_name = "Fictional private marketplace customer";
        let campus = "Fictional private marketplace campus";
        let terms = "Fictional service terms for scheduled teaching. ".repeat(34);
        let excerpt = "Fictional exercise description for each teaching day. ".repeat(25);

        let user_values = roles
            .iter()
            .map(|(id, _)| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email)
    values {user_values};
    insert into public.user_roles(user_id,role)
    values {role_values};
    insert into public.organisations(id,name) values ({},{}),
      ({},'Fictional unrelated customer');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values ({},{});
    insert into public.course_templates(id,title,owner_organisation_id) values ({},{},{});
    insert into public.course_runs(id,template_id,organisation_id,published) values ({},{},{},true);
    insert into public.topics(id,label_de,label_en,kind,aliases)
      values ({},'Fiktives Kurswerkzeug','Fictional course tool','tool',array['literal%_topic']);
    insert into public.lecturer_topics(user_id,topic_id,verified) values ({},{},true);
    insert into public.jobs(id,course_run_id,title,description,customer_name,location,delivery_type,status,
      amount,total_amount,currency,rate_unit,terms,requires_contract,created_at,created_by)
    select ('d7111111-0000-4000-8000-' || lpad(n::text,12,'0'))::uuid,
      case when n=1 then {}::uuid end, {} || ' ' || lpad(n::text,2,'0'),
      {} || ' searchable-tail-marker', {},{},'onsite','published',250,250,
      'EUR','fixed_total',{},false,'2040-01-01T10:00:00Z',{}
    from generate_series(1,51) n;
    insert into public.job_sessions(job_id,starts_at,ends_at)
    select job.id,'2060-01-01T23:30:00Z'::timestamptz + n * interval '1 day',
      '2060-01-02T01:30:00Z'::timestamptz + n * interval '1 day'
    from public.jobs job cross join generate_series(0,{}) n
    where job.id::text like 'd7111111-%';
    insert into public.job_requirements(job_id,topic_id) values ({},{});",
            q(&company),
            q(customer_name),
            q(&other_company),
            q(&customer),
            q(&other_company),
            q(&template),
            q(title),
            q(&company),
            q(&run),
            q(&template),
            q(&company),
            q(&topic),
            q(&lecturer),
            q(&topic),
            q(&run),
            q(title),
            q(&excerpt),
            q(customer_name),
            q(campus),
            q(&terms),
            q(&admin),
            number_of_sessions - 1,
            q(first),
            q(&topic),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;
        takeover_company_fixture(&db, &admin, &company).await?;

        let policy_version = db
            .sql("select coalesce(max(version),0) from private.compensation_policy")
            .await?;
        read(
            &db,
            &admin,
            &format!("public.configure_compensation_policy(50,60,{policy_version})"),
        )
        .await?;
        db.actor(
            &admin,
            &format!("select public.set_job_commission({},400,400,null)", q(first)),
        )
        .await?;

        // Both projections are read in one transaction at the same effective time.
        let filters = json!({ "q": title, "sort": "soonest" });
        let report = read(
            &db,
            &lecturer,
            &format!(
                "(
    with pages as materialized (select {} as legacy, {} as compact)
    select jsonb_build_object('legacy',legacy,'compact',compact,
      'legacy_bytes',octet_length(legacy::text),'compact_bytes',octet_length(compact::text)) from pages
  )",
                full_query(&filters, None, 50),
                cards_query(&filters, None, 50),
            ),
        )
        .await?;

        let legacy = &report["legacy"];
        let compact = &report["compact"];
        let legacy_bytes = report["legacy_bytes"]
            .as_u64()
            .ok_or_else(|| QaError::new("legacy_bytes missing"))?;
        let compact_bytes = report["compact_bytes"]
            .as_u64()
            .ok_or_else(|| QaError::new("compact_bytes missing"))?;

        let compact_items = compact["items"]
            .as_array()
            .ok_or_else(|| QaError::new("compact.items not array"))?;
        let legacy_items = legacy["items"]
            .as_array()
            .ok_or_else(|| QaError::new("legacy.items not array"))?;

        assert_eq!(compact_items.len(), 50);
        let compact_ids: Vec<&Value> = compact_items.iter().map(|item| &item["id"]).collect();
        let legacy_ids: Vec<&Value> = legacy_items.iter().map(|item| &item["id"]).collect();
        assert_eq!(compact_ids, legacy_ids);
        assert_eq!(compact["next_cursor"], legacy["next_cursor"]);
        assert_eq!(compact["filters"], legacy["filters"]);
        assert_eq!(compact["has_more"], true);
        assert_eq!(compact["as_of"], legacy["as_of"]);
        assert!(compact_bytes * 4 < legacy_bytes);
        let pct = 100.0 * (1.0 - (compact_bytes as f64) / (legacy_bytes as f64));
        println!(
            "PASS Native 50-card JSON: {legacy_bytes} -> {compact_bytes} bytes ({pct:.1}% smaller)"
        );

        let card = &compact_items[0];
        assert_eq!(card["id"], first);
        let mut keys: Vec<&str> = card
            .as_object()
            .ok_or_else(|| QaError::new("card not object"))?
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "company_internal",
                "currency",
                "customer_hidden",
                "customer_name",
                "delivery_summary",
                "delivery_type",
                "description",
                "first_starts_at",
                "id",
                "location",
                "session_count",
                "status",
                "time_zone",
                "title",
                "total_amount",
                "urgent_reopened_at",
            ]
        );
        assert_eq!(card["description"], format!("{}…", &excerpt[..480]));
        assert_eq!(card["session_count"], number_of_sessions);
        assert_eq!(
            card["first_starts_at"],
            legacy_items[0]["job_sessions"][0]["starts_at"]
        );
        assert_json_eq(&card["total_amount"], &json!(200));
        assert_eq!(card["customer_hidden"], true);
        assert_eq!(card["customer_name"], "");
        assert_eq!(card["location"], "");

        let staff_page = read(&db, &manager, &cards_query(&json!({ "q": title }), None, 50)).await?;
        assert_eq!(staff_page["items"][0]["total_amount"], Value::Null);
        assert_eq!(staff_page["items"][0]["customer_name"], customer_name);
        assert_eq!(staff_page["items"][0]["location"], campus);

        for who in [&customer, &learner] {
            assert_err_matches(
                read(&db, who, &cards_query(&json!({}), None, 50)).await,
                "42501",
            );
        }
        assert_err_matches(read(&db, &customer, &exact_query(first)).await, "42501");
        assert_err_matches(
            read(&db, &lecturer, "public.job_discovery('unknown')").await,
            "22023",
        );

        let second = read(
            &db,
            &lecturer,
            &cards_query(&filters, Some(&legacy["next_cursor"]), 50),
        )
        .await?;
        assert_eq!(
            second["items"]
                .as_array()
                .ok_or_else(|| QaError::new("second.items not array"))?
                .len(),
            1
        );
        assert_eq!(second["has_more"], false);
        assert_err_matches(
            read(
                &db,
                &peer,
                &cards_query(&filters, Some(&compact["next_cursor"]), 50),
            )
            .await,
            "22023",
        );
        assert_err_matches(
            read(
                &db,
                &lecturer,
                &cards_query(
                    &json!({ "q": "changed filter" }),
                    Some(&compact["next_cursor"]),
                    50,
                ),
            )
            .await,
            "22023",
        );

        let date_query = json!({
            "topic_ids": [topic],
            "q": "searchable-tail-marker",
            "from": "2060-01-02",
            "to": "2060-01-02",
            "zone": "Europe/Berlin",
        });
        let date_ids: Vec<Value> = read(&db, &lecturer, &cards_query(&date_query, None, 50))
            .await?["items"]
            .as_array()
            .ok_or_else(|| QaError::new("date_query items not array"))?
            .iter()
            .map(|item| item["id"].clone())
            .collect();
        assert_eq!(date_ids, [json!(first)]);

        let mut empty_date_query = date_query;
        empty_date_query["from"] = json!("2060-01-01");
        empty_date_query["to"] = json!("2060-01-01");
        assert_eq!(
            read(&db, &lecturer, &cards_query(&empty_date_query, None, 50)).await?["items"],
            json!([])
        );
        assert_eq!(
            read(
                &db,
                &lecturer,
                &cards_query(&json!({ "q": customer_name }), None, 50)
            )
            .await?["items"],
            json!([])
        );
        println!(
            "PASS Exact cursor, date, searchable full text, customer visibility and restricted quote match the legacy path"
        );

        let offer = read(&db, &lecturer, &exact_query(first)).await?;
        assert_eq!(offer, legacy_items[0]);
        assert_eq!(offer["terms"], terms);
        assert_eq!(
            offer["description"],
            format!("{excerpt} searchable-tail-marker")
        );

        let accepted = read(
            &db,
            &lecturer,
            &format!(
                "public.claim_job({},{},{})",
                q(first),
                q(&random_uuid()),
                sql_arg(&offer["terms_version"]),
            ),
        )
        .await?;
        assert_eq!(accepted["status"], "confirmed");
        let claim_id = accepted["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("accepted.claim_id missing"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id={}",
                q(claim_id)
            ))
            .await?,
            number_of_sessions.to_string()
        );
        assert_eq!(
            db.sql(&format!(
                "select total_amount::text from public.job_claims where id={}",
                q(claim_id)
            ))
            .await?,
            "200.00"
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('authenticated','private.job_discovery_projected_item(uuid,boolean)','EXECUTE')
    or has_function_privilege('anon','public.job_discovery(text,jsonb,jsonb,integer)','EXECUTE')
    or has_function_privilege('service_role','public.job_discovery(text,jsonb,jsonb,integer)','EXECUTE')",
            )
            .await?,
            "f"
        );
        println!(
            "PASS Exact detail keeps the complete terms and atomic claim accepts all scheduled sessions at the authorized fee"
        );
        Ok(())
    })
    .await
    .expect("db_compact_marketplace failed");
}

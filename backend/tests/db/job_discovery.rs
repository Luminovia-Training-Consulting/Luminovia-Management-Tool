//! Ported from `scripts/job-discovery-db-tests.mjs`.
//! Bounded actual PostgreSQL discovery, private calendar checks and saved-view CAS.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tokio::time::sleep;

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::{takeover_company_fixture, takeover_lecturer_fixtures};
use crate::qa::util::random_uuid;

fn json_num(value: &Value) -> Result<f64, QaError> {
    if let Some(n) = value.as_f64() {
        return Ok(n);
    }
    if let Some(s) = value.as_str() {
        return s
            .parse::<f64>()
            .map_err(|err| QaError::new(format!("Expected numeric JSON value, got {s}: {err}")));
    }
    Err(QaError::new(format!(
        "Expected numeric JSON value, got {value}"
    )))
}

fn assert_num_eq(value: &Value, expected: f64, label: &str) {
    let actual = json_num(value).expect(label);
    assert!(
        (actual - expected).abs() < 1e-9,
        "{label}: expected {expected}, got {actual} ({value})"
    );
}

fn json_items(value: &Value) -> Result<&Vec<Value>, QaError> {
    value["items"]
        .as_array()
        .ok_or_else(|| QaError::new(format!("Expected items array in {value}")))
}

fn dedup_preserve_order(ids: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids {
        if seen.insert(id.clone()) {
            out.push(id);
        }
    }
    out
}

async fn discovery_rpc(
    db: &TestDatabase,
    who: &str,
    filters: &Value,
    cursor: Option<&Value>,
    limit: i64,
    aal: &str,
) -> Result<Value, QaError> {
    let cursor_sql = match cursor {
        Some(c) => format!("{}::jsonb", q(&c.to_string())),
        None => "null".to_owned(),
    };
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!(
                "select public.job_discovery({}::jsonb,{cursor_sql},{limit})",
                q(&filters.to_string())
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn job_detail(db: &TestDatabase, who: &str, id: &str, aal: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, aal, &format!("select public.job_detail('{id}')"))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn all_discovery_ids(
    db: &TestDatabase,
    teacher: &str,
    sort: Option<&str>,
    extra: Map<String, Value>,
) -> Result<Vec<String>, QaError> {
    let mut cursor: Option<Value> = None;
    let mut ids = Vec::new();
    loop {
        let mut filter_obj = extra.clone();
        if let Some(s) = sort {
            filter_obj.insert("sort".to_owned(), Value::String(s.to_owned()));
        }
        let page = discovery_rpc(
            db,
            teacher,
            &Value::Object(filter_obj),
            cursor.as_ref(),
            100,
            "aal1",
        )
        .await?;
        let items = json_items(&page)?;
        assert!(items.len() <= 100);
        for item in items {
            let id = item["id"]
                .as_str()
                .ok_or_else(|| QaError::new(format!("Missing item id in {item}")))?;
            ids.push(id.to_owned());
        }
        cursor = if page["next_cursor"].is_null() {
            None
        } else {
            Some(page["next_cursor"].clone())
        };
        assert_eq!(page["has_more"].as_bool(), Some(cursor.is_some()));
        if cursor.is_none() {
            break;
        }
    }
    Ok(ids)
}

async fn save_job_view(
    db: &TestDatabase,
    who: &str,
    id: &str,
    name: &str,
    version: i64,
    values: &Value,
) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select public.save_job_view('{id}',{},{}::jsonb,{version})",
            q(name),
            q(&values.to_string())
        ),
    )
    .await
}

async fn wait_until(db: &TestDatabase, condition: &str, message: &str) -> Result<(), QaError> {
    for _ in 0..300 {
        if db.sql(condition).await? == "t" {
            return Ok(());
        }
        sleep(Duration::from_millis(50)).await;
    }
    panic!("{message}");
}

#[tokio::test]
async fn db_job_discovery() {
    if !crate::qa::require_portal_test_mode("db_job_discovery") {
        return;
    }

    with_default_test_database("job_discovery", |db: Arc<TestDatabase>| async move {
        let mut checks: usize = 0;

        let manager = random_uuid();
        let teacher = random_uuid();
        let peer = random_uuid();
        let client = random_uuid();
        let learner = random_uuid();
        let topic = random_uuid();
        let people = [&manager, &teacher, &peer, &client, &learner];
        let users_values = people
            .iter()
            .enumerate()
            .map(|(i, id)| format!("('{id}','discovery-{i}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email)values{users_values};\
             insert into public.user_roles(user_id,role)values('{manager}','admin'),('{teacher}','lecturer'),('{peer}','lecturer'),('{client}','client'),('{learner}','participant');\
             insert into public.topics(id,label_de,label_en,kind,aliases)values('{topic}','Fiktives Werkzeug','Fictional tool','tool',array['Exact%_Alias'])"
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&teacher], true).await?;

        db.sql(&format!(
            "begin;insert into public.jobs(id,title,description,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract,created_at,created_by)select ('d7000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'Discovery item '||lpad(n::text,4,'0'),'Fictional literal %_ description','Fictional [same] academy','online','published',25,100,'EUR','per_hour','Fictional immutable terms',false,'2040-01-01T00:00:00Z','{manager}'from generate_series(1,1057)n;insert into public.job_sessions(job_id,starts_at,ends_at)select id,'2060-01-01T23:30:00Z','2060-01-02T01:30:00Z'from public.jobs;commit"
        ))
        .await?;

        // 1. More than one thousand same-timestamp offers page completely with stable total ordering
        {
            let ids = all_discovery_ids(&db, &teacher, Some("newest"), Map::new()).await?;
            assert_eq!(ids.len(), 1057);
            assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 1057);

            let mut sorted_asc = ids.clone();
            sorted_asc.sort();
            let mut sorted_desc = sorted_asc.clone();
            sorted_desc.reverse();
            assert_eq!(ids, sorted_desc);

            let mut rev = ids.clone();
            rev.reverse();
            assert_eq!(
                all_discovery_ids(&db, &teacher, Some("oldest"), Map::new()).await?,
                rev
            );
            assert_eq!(
                all_discovery_ids(&db, &teacher, Some("soonest"), Map::new()).await?,
                sorted_asc
            );
            assert_eq!(
                all_discovery_ids(&db, &teacher, None, Map::new()).await?,
                sorted_asc
            );
            let mut eur_extra = Map::new();
            eur_extra.insert("currency".to_owned(), Value::String("EUR".to_owned()));
            assert_eq!(
                all_discovery_ids(&db, &teacher, Some("total_asc"), eur_extra).await?,
                sorted_asc
            );

            let last_id = ids
                .last()
                .ok_or_else(|| QaError::new("Expected non-empty ids"))?;
            assert_eq!(
                job_detail(&db, &teacher, last_id, "aal1").await?["title"],
                "Discovery item 0001"
            );
            let dashboard = db.actor_json(&teacher, "select public.job_dashboard()").await?;
            assert_num_eq(&dashboard["open_count"], 1057.0, "open_count");

            checks += 1;
            println!("PASS More than one thousand same-timestamp offers page completely with stable total ordering");
        }

        // 2. Actor scope, direct-ID access and aggregates preserve current role/permission and hidden gross boundaries
        {
            for who in [&client, &learner] {
                let err = discovery_rpc(&db, who, &json!({}), None, 50, "aal1")
                    .await
                    .expect_err("expected 42501 for non-staff job_discovery");
                assert!(err.matches("42501"), "{err}");
            }
            db.sql(
                "insert into public.jobs(title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)values('Private draft','Fictional restricted','online','draft',1,1,'EUR','fixed_total','Private terms')",
            )
            .await?;
            let hidden = db
                .sql("select id from public.jobs where title='Private draft'")
                .await?;
            let err = job_detail(&db, &teacher, &hidden, "aal1")
                .await
                .expect_err("expected 42501 for private draft job_detail");
            assert!(err.matches("42501"), "{err}");

            for role in ["anon", "authenticated", "service_role"] {
                assert_eq!(
                    db.sql(&format!(
                        "select has_function_privilege({}, 'private.job_discovery_quote_authorized(uuid,boolean)', 'EXECUTE')",
                        q(role)
                    ))
                    .await?,
                    "f"
                );
            }

            let restricted = json!({
                "customer": "Fictional restricted",
                "include_history": true,
                "currency": "EUR",
                "min_total": 0,
                "sort": "total_asc",
            });
            assert_eq!(
                discovery_rpc(&db, &teacher, &restricted, None, 50, "aal1").await?["items"],
                json!([])
            );
            let mgr_restricted =
                discovery_rpc(&db, &manager, &restricted, None, 50, "aal1").await?;
            let mgr_ids: Vec<&str> = json_items(&mgr_restricted)?
                .iter()
                .filter_map(|item| item["id"].as_str())
                .collect();
            assert_eq!(mgr_ids, vec![hidden.as_str()]);
            assert_eq!(
                job_detail(&db, &manager, &hidden, "aal1").await?["status"],
                "draft"
            );
            assert_eq!(
                job_detail(&db, &manager, &hidden, "aal1").await?["status"],
                "draft"
            );

            let page = discovery_rpc(&db, &teacher, &json!({}), None, 2, "aal1").await?;
            assert!(json_items(&page)?.iter().all(|j| {
                j.as_object().is_some_and(|obj| {
                    !obj.contains_key("gross_amount") && !obj.contains_key("platform_percent")
                })
            }));

            let summary = db.actor_json(&teacher, "select public.job_dashboard()").await?;
            assert_eq!(summary["management"], Value::Null);
            assert_eq!(
                summary["suggestions"]
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or_default(),
                2
            );

            checks += 1;
            println!("PASS Actor scope, direct-ID access and aggregates preserve current role/permission and hidden gross boundaries");
        }

        // 3. Filters are literal, combine real session dates/topics/units and never compare currencies implicitly
        {
            let id = "d7000000-0000-4000-8000-000000000001";
            db.sql(&format!(
                "insert into public.job_requirements(job_id,topic_id)values('{id}','{topic}');\n\
                 insert into public.lecturer_topics(user_id,topic_id)values('{teacher}','{topic}')"
            ))
            .await?;

            let p = discovery_rpc(
                &db,
                &teacher,
                &json!({
                    "q": "Exact%_Alias",
                    "topic_ids": [topic],
                    "delivery": "online",
                    "currency": "EUR",
                    "unit": "per_hour",
                    "min_rate": 25,
                    "max_rate": 25,
                    "min_total": 100,
                    "max_total": 100,
                    "min_hours": 2,
                    "max_hours": 2,
                    "from": "2060-01-02",
                    "to": "2060-01-02",
                    "zone": "Europe/Berlin",
                }),
                None,
                50,
                "aal1",
            )
            .await?;
            let p_ids: Vec<&str> = json_items(&p)?
                .iter()
                .filter_map(|j| j["id"].as_str())
                .collect();
            assert_eq!(p_ids, vec![id]);

            assert_eq!(
                json_items(
                    &discovery_rpc(&db, &teacher, &json!({"q": "Exact%XAlias"}), None, 50, "aal1")
                        .await?
                )?
                .len(),
                0
            );
            assert_eq!(
                json_items(
                    &discovery_rpc(&db, &teacher, &json!({"customer": "[same]"}), None, 50, "aal1")
                        .await?
                )?
                .len(),
                0
            );
            assert_eq!(
                json_items(
                    &discovery_rpc(
                        &db,
                        &teacher,
                        &json!({"q": "Fictional [same] academy"}),
                        None,
                        50,
                        "aal1"
                    )
                    .await?
                )?
                .len(),
                0
            );

            let hidden_customer_order =
                discovery_rpc(&db, &teacher, &json!({"sort": "customer_asc"}), None, 1, "aal1")
                    .await?;
            assert_eq!(hidden_customer_order["next_cursor"]["text"], "");

            db.sql(&format!(
                "update public.jobs set location='Fictional private campus marker' where id='{id}'"
            ))
            .await?;
            assert_eq!(
                discovery_rpc(
                    &db,
                    &teacher,
                    &json!({"q": "Fictional private campus marker"}),
                    None,
                    50,
                    "aal1"
                )
                .await?["items"],
                json!([])
            );
            let mgr_location = discovery_rpc(
                &db,
                &manager,
                &json!({"q": "Fictional private campus marker"}),
                None,
                50,
                "aal1",
            )
            .await?;
            let mgr_loc_ids: Vec<&str> = json_items(&mgr_location)?
                .iter()
                .filter_map(|item| item["id"].as_str())
                .collect();
            assert_eq!(mgr_loc_ids, vec![id]);

            assert_eq!(
                json_items(
                    &discovery_rpc(
                        &db,
                        &teacher,
                        &json!({
                            "topic_ids": [topic],
                            "from": "2060-01-01",
                            "to": "2060-01-01",
                            "zone": "Europe/Berlin",
                        }),
                        None,
                        50,
                        "aal1",
                    )
                    .await?
                )?
                .len(),
                0
            );
            assert_eq!(
                json_items(
                    &discovery_rpc(
                        &db,
                        &teacher,
                        &json!({
                            "topic_ids": [topic],
                            "from": "2060-01-02",
                            "to": "2060-01-02",
                            "zone": "UTC",
                        }),
                        None,
                        50,
                        "aal1",
                    )
                    .await?
                )?
                .len(),
                1,
                "Overnight sessions match both actually attended local dates"
            );

            for filters in [
                json!({"min_total": 1}),
                json!({"sort": "total_asc"}),
                json!({"sort": "rate_asc", "currency": "EUR"}),
                json!({"user_id": peer}),
                json!({"from": "2060-02-31"}),
                json!({"from": "2061-01-01", "to": "2060-01-01"}),
                json!({"topic_ids": [topic, topic]}),
                json!({"q": "x".repeat(161)}),
            ] {
                let err = discovery_rpc(&db, &teacher, &filters, None, 50, "aal1")
                    .await
                    .expect_err("expected 22023 for invalid discovery filters");
                assert!(err.matches("22023"), "{err}");
            }

            let first = discovery_rpc(&db, &teacher, &json!({}), None, 1, "aal1").await?;
            let err = discovery_rpc(
                &db,
                &teacher,
                &json!({"q": "changed"}),
                Some(&first["next_cursor"]),
                50,
                "aal1",
            )
            .await
            .expect_err("expected 22023 for mismatched cursor");
            assert!(err.matches("22023"), "{err}");

            let err = discovery_rpc(&db, &teacher, &json!({}), None, 101, "aal1")
                .await
                .expect_err("expected 22023 for over-limit page size");
            assert!(err.matches("22023"), "{err}");

            checks += 1;
            println!("PASS Filters are literal, combine real session dates/topics/units and never compare currencies implicitly");
        }

        // 4. Default marketplace is upcoming-only and sorts by next session; subject selection ORs within its group
        {
            let marker = format!("Fictional history matrix {}", random_uuid());
            let topic_a = random_uuid();
            let topic_b = random_uuid();
            db.sql(&format!(
                "insert into public.topics(id, label_de, label_en, kind)\n\
                 values ('{topic_a}', 'Fictional subject A', 'Fictional subject A', 'topic'),\n\
                        ('{topic_b}', 'Fictional subject B', 'Fictional subject B', 'topic')"
            ))
            .await?;

            let yesterday = format_utc_millis(now_ms() - 86_400_000)?;
            struct HistoryCase<'a> {
                id: String,
                key: &'a str,
                status: &'a str,
                start: Option<&'a str>,
                topics: Vec<&'a str>,
                deadline: Option<&'a str>,
            }
            let cases = vec![
                HistoryCase { id: random_uuid(), key: "soon", status: "published", start: Some("2060-06-01T08:00:00Z"), topics: vec![], deadline: None },
                HistoryCase { id: random_uuid(), key: "both", status: "published", start: Some("2060-06-02T08:00:00Z"), topics: vec![&topic_a, &topic_b], deadline: None },
                HistoryCase { id: random_uuid(), key: "subject-b", status: "published", start: Some("2060-06-03T08:00:00Z"), topics: vec![&topic_b], deadline: None },
                HistoryCase { id: random_uuid(), key: "subject-a", status: "published", start: Some("2060-06-04T08:00:00Z"), topics: vec![&topic_a], deadline: None },
                HistoryCase { id: random_uuid(), key: "expired", status: "published", start: Some("2060-06-05T08:00:00Z"), topics: vec![&topic_a], deadline: Some(&yesterday) },
                HistoryCase { id: random_uuid(), key: "draft", status: "draft", start: Some("2060-06-06T08:00:00Z"), topics: vec![], deadline: None },
                HistoryCase { id: random_uuid(), key: "filled", status: "filled", start: Some("2060-06-07T08:00:00Z"), topics: vec![], deadline: None },
                HistoryCase { id: random_uuid(), key: "archived", status: "archived", start: Some("2060-06-08T08:00:00Z"), topics: vec![], deadline: None },
                HistoryCase { id: random_uuid(), key: "past", status: "filled", start: Some("2020-06-01T08:00:00Z"), topics: vec![], deadline: None },
                HistoryCase { id: random_uuid(), key: "unscheduled", status: "published", start: None, topics: vec![], deadline: None },
            ];
            for item in &cases {
                let deadline_sql = match item.deadline {
                    Some(dl) => format!("'{dl}'"),
                    None => "null".to_owned(),
                };
                db.sql(&format!(
                    "insert into public.jobs(id, title, customer_name, delivery_type, status, amount, total_amount, currency, rate_unit, terms, requires_contract, created_at, created_by, claim_deadline)\n\
                     values ('{}', 'Fictional {}', '{marker}', 'online', '{}', 100, 100, 'EUR', 'fixed_total', 'Fictional history terms', false, now()-interval '30 days', '{manager}', {deadline_sql})",
                    item.id, item.key, item.status
                ))
                .await?;
                if let Some(start) = item.start {
                    db.sql(&format!(
                        "insert into public.job_sessions(job_id, starts_at, ends_at)\n\
                         values ('{}', '{start}'::timestamptz, '{start}'::timestamptz+interval '1 hour')",
                        item.id
                    ))
                    .await?;
                }
                if !item.topics.is_empty() {
                    let req_vals = item
                        .topics
                        .iter()
                        .map(|tid| format!("('{}','{tid}')", item.id))
                        .collect::<Vec<_>>()
                        .join(",");
                    db.sql(&format!(
                        "insert into public.job_requirements(job_id, topic_id) values {req_vals}"
                    ))
                    .await?;
                }
            }

            let open = discovery_rpc(
                &db,
                &manager,
                &json!({"customer": marker}),
                None,
                50,
                "aal1",
            )
            .await?;
            assert_eq!(open["filters"]["sort"], "soonest");
            assert_eq!(open["filters"]["include_history"], false);
            let open_titles: Vec<&str> = json_items(&open)?
                .iter()
                .filter_map(|item| item["title"].as_str())
                .collect();
            assert_eq!(
                open_titles,
                vec![
                    "Fictional soon",
                    "Fictional both",
                    "Fictional subject-b",
                    "Fictional subject-a",
                ]
            );

            let by_either_subject = discovery_rpc(
                &db,
                &manager,
                &json!({
                    "customer": marker,
                    "topic_ids": [topic_a, topic_b],
                }),
                None,
                50,
                "aal1",
            )
            .await?;
            let subject_titles: Vec<&str> = json_items(&by_either_subject)?
                .iter()
                .filter_map(|item| item["title"].as_str())
                .collect();
            assert_eq!(
                subject_titles,
                vec![
                    "Fictional both",
                    "Fictional subject-b",
                    "Fictional subject-a",
                ]
            );

            let history = discovery_rpc(
                &db,
                &manager,
                &json!({
                    "customer": marker,
                    "include_history": true,
                }),
                None,
                50,
                "aal1",
            )
            .await?;
            let history_items = json_items(&history)?;
            assert_eq!(history_items.len(), cases.len());
            assert_eq!(history["filters"]["include_history"], true);
            assert!(
                history_items
                    .iter()
                    .any(|item| item["title"] == "Fictional archived")
            );
            assert!(
                history_items
                    .iter()
                    .any(|item| item["title"] == "Fictional expired")
            );
            assert_eq!(
                history_items.last().and_then(|item| item["title"].as_str()),
                Some("Fictional unscheduled")
            );

            let history_topics = discovery_rpc(
                &db,
                &manager,
                &json!({
                    "customer": marker,
                    "include_history": true,
                    "topic_ids": [topic_a, topic_b],
                }),
                None,
                50,
                "aal1",
            )
            .await?;
            assert_eq!(json_items(&history_topics)?.len(), 4);

            let availability_overrides_history = discovery_rpc(
                &db,
                &manager,
                &json!({
                    "customer": marker,
                    "include_history": true,
                    "available_only": true,
                    "sort": "total_asc",
                    "currency": "EUR",
                }),
                None,
                50,
                "aal1",
            )
            .await?;
            let mut avail_ids: Vec<&str> = json_items(&availability_overrides_history)?
                .iter()
                .filter_map(|item| item["id"].as_str())
                .collect();
            avail_ids.sort();
            let mut open_ids: Vec<&str> = json_items(&open)?
                .iter()
                .filter_map(|item| item["id"].as_str())
                .collect();
            open_ids.sort();
            assert_eq!(avail_ids, open_ids);

            checks += 1;
            println!("PASS Default marketplace is upcoming-only and sorts by next session; subject selection ORs within its group");
        }

        // 5. Availability filtering reads only own private events and blocks every session without reserving anything
        {
            let id = "d7000000-0000-4000-8000-000000000001";
            db.actor(
                &peer,
                "insert into public.personal_events(user_id,title,starts_at,ends_at)values(auth.uid(),'Fictional peer private','2060-01-01T23:00:00Z','2060-01-02T02:00:00Z')",
            )
            .await?;
            assert_eq!(
                json_items(
                    &discovery_rpc(
                        &db,
                        &teacher,
                        &json!({"topic_ids": [topic], "available_only": true}),
                        None,
                        50,
                        "aal1"
                    )
                    .await?
                )?
                .len(),
                1
            );
            db.actor(
                &teacher,
                "insert into public.personal_events(user_id,title,starts_at,ends_at)values(auth.uid(),'Fictional own private','2060-01-01T23:00:00Z','2060-01-02T02:00:00Z')",
            )
            .await?;
            assert_eq!(
                json_items(
                    &discovery_rpc(
                        &db,
                        &teacher,
                        &json!({"topic_ids": [topic], "available_only": true}),
                        None,
                        50,
                        "aal1"
                    )
                    .await?
                )?
                .len(),
                0
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*)from public.job_claims where job_id='{id}'"
                ))
                .await?,
                "0"
            );
            db.sql(&format!(
                "delete from public.personal_events where user_id='{teacher}'"
            ))
            .await?;
            let block = random_uuid();
            db.actor(
                &teacher,
                &format!(
                    "select public.save_lecturer_availability('{block}','{{\"kind\":\"unavailable\",\"starts_at\":\"2060-01-01T23:00:00Z\",\"ends_at\":\"2060-01-02T02:00:00Z\",\"time_zone\":\"Europe/Berlin\",\"notes\":\"Fictional own blockout\",\"share_with_management\":false}}',0)"
                ),
            )
            .await?;
            assert_eq!(
                json_items(
                    &discovery_rpc(
                        &db,
                        &teacher,
                        &json!({"topic_ids": [topic], "available_only": true}),
                        None,
                        50,
                        "aal1"
                    )
                    .await?
                )?
                .len(),
                0
            );
            db.actor(
                &teacher,
                &format!("select public.remove_lecturer_availability('{block}',1)"),
            )
            .await?;

            checks += 1;
            println!("PASS Availability filtering reads only own private events and blocks every session without reserving anything");
        }

        // 6. Half-open calendar ranges allow adjacent events and non-blocking availability
        {
            let id = "d7000000-0000-4000-8000-000000000001";
            let filters = json!({"topic_ids": [topic], "available_only": true});
            let before_event = random_uuid();
            let after_event = random_uuid();
            let before_block = random_uuid();
            let after_block = random_uuid();
            let available = random_uuid();
            db.sql(&format!(
                "insert into public.personal_events(id,user_id,title,starts_at,ends_at) values\n\
                   ('{before_event}','{teacher}','Fictional adjacent event before','2060-01-01T22:30:00Z','2060-01-01T23:30:00Z'),\n\
                   ('{after_event}','{teacher}','Fictional adjacent event after','2060-01-02T01:30:00Z','2060-01-02T02:30:00Z');\n\
                 insert into public.lecturer_availability(id,user_id,kind,starts_at,ends_at) values\n\
                   ('{before_block}','{teacher}','unavailable','2060-01-01T22:30:00Z','2060-01-01T23:30:00Z'),\n\
                   ('{after_block}','{teacher}','unavailable','2060-01-02T01:30:00Z','2060-01-02T02:30:00Z'),\n\
                   ('{available}','{teacher}','available','2060-01-01T23:30:00Z','2060-01-02T01:30:00Z')"
            ))
            .await?;

            let visible = discovery_rpc(&db, &teacher, &filters, None, 50, "aal1").await?;
            let visible_ids: Vec<&str> = json_items(&visible)?
                .iter()
                .filter_map(|job| job["id"].as_str())
                .collect();
            assert_eq!(visible_ids, vec![id]);

            db.sql(&format!(
                "update public.lecturer_availability set starts_at='2060-01-02T01:29:59Z'\n\
                 where id='{after_block}'"
            ))
            .await?;
            assert_eq!(
                discovery_rpc(&db, &teacher, &filters, None, 50, "aal1").await?["items"],
                json!([])
            );
            db.sql(&format!(
                "delete from public.lecturer_availability where id in ('{before_block}','{after_block}','{available}');\n\
                 delete from public.personal_events where id in ('{before_event}','{after_event}')"
            ))
            .await?;

            checks += 1;
            println!("PASS Half-open calendar ranges allow adjacent events and non-blocking availability");
        }

        // 7. Saved views are private, canonical, retry safe and compare-and-swap concurrent changes
        {
            let id = random_uuid();
            let filters = json!({"q": "%_", "currency": "CHF", "sort": "total_desc"});
            let first: Value = serde_json::from_str(
                &save_job_view(&db, &teacher, &id, "Fictional personal view", 0, &filters).await?,
            )?;
            assert_eq!(first["version"], 1);
            assert_eq!(first["filters"]["currency"], "CHF");
            let retry: Value = serde_json::from_str(
                &save_job_view(&db, &teacher, &id, "Fictional personal view", 0, &filters).await?,
            )?;
            assert_eq!(retry["id"], id);
            assert_eq!(
                db.actor_json(&peer, "select public.saved_job_views()").await?,
                json!([])
            );

            let err = save_job_view(&db, &peer, &id, "Forged foreign view", 1, &filters)
                .await
                .expect_err("expected 42501 for foreign view write");
            assert!(err.matches("42501"), "{err}");

            let err = db
                .actor_with_aal(
                    &manager,
                    "aal1",
                    &format!("select public.remove_job_view('{id}',1)"),
                )
                .await
                .expect_err("expected 42501 for manager removing lecturer view");
            assert!(err.matches("42501"), "{err}");

            let (res_a, res_b) = tokio::join!(
                save_job_view(&db, &teacher, &id, "Renamed A", 1, &filters),
                save_job_view(&db, &teacher, &id, "Renamed B", 1, &filters),
            );
            let outcomes = [res_a, res_b];
            assert_eq!(outcomes.iter().filter(|r| r.is_ok()).count(), 1);
            let rejected_err = outcomes
                .iter()
                .find_map(|r| r.as_ref().err())
                .ok_or_else(|| QaError::new("expected one CAS rejection"))?;
            assert!(rejected_err.matches("40001"), "{rejected_err}");

            let err = save_job_view(
                &db,
                &teacher,
                &id,
                "Bad filters",
                2,
                &json!({"roles": ["admin"]}),
            )
            .await
            .expect_err("expected 22023 for bad view filters");
            assert!(err.matches("22023"), "{err}");

            db.actor(&teacher, &format!("select public.remove_job_view('{id}',2)"))
                .await?;
            assert_eq!(
                db.actor_json(&teacher, "select public.saved_job_views()")
                    .await?,
                json!([])
            );

            checks += 1;
            println!("PASS Saved views are private, canonical, retry safe and compare-and-swap concurrent changes");
        }

        // 8. Saved view quotas and stale removals preserve twenty private bounded records
        {
            let ids: Vec<String> = (0..20).map(|_| random_uuid()).collect();
            for (index, id) in ids.iter().enumerate() {
                db.actor(
                    &teacher,
                    &format!(
                        "select public.save_job_view('{id}','Fictional quota {index}','{{}}',0)"
                    ),
                )
                .await?;
            }
            assert_eq!(
                db.actor_json(&teacher, "select public.saved_job_views()")
                    .await?
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or_default(),
                20
            );
            let overflow_id = random_uuid();
            let err = db
                .actor(
                    &teacher,
                    &format!(
                        "select public.save_job_view('{overflow_id}','Fictional overflow','{{}}',0)"
                    ),
                )
                .await
                .expect_err("expected 54000 on 21st saved view");
            assert!(err.matches("54000"), "{err}");

            let err = db
                .actor(
                    &teacher,
                    &format!("select public.remove_job_view('{}',2)", ids[0]),
                )
                .await
                .expect_err("expected 40001 on stale remove_job_view");
            assert!(err.matches("40001"), "{err}");

            assert_eq!(
                db.actor_json(&teacher, "select public.saved_job_views()")
                    .await?
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or_default(),
                20
            );
            db.actor(
                &teacher,
                &format!("select public.remove_job_view('{}',1)", ids[0]),
            )
            .await?;
            let replacement_id = random_uuid();
            db.actor(
                &teacher,
                &format!(
                    "select public.save_job_view('{replacement_id}','Fictional replacement quota','{{}}',0)"
                ),
            )
            .await?;
            assert_eq!(
                db.actor_json(&teacher, "select public.saved_job_views()")
                    .await?
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or_default(),
                20
            );

            checks += 1;
            println!("PASS Saved view quotas and stale removals preserve twenty private bounded records");
        }

        // 9. Calendar titles come only from own confirmed allocations and declared expertise remains valid after attestation expiry
        {
            let id = "d7000000-0000-4000-8000-000000000002";
            let accepted = db
                .actor_json(
                    &teacher,
                    &format!("select public.claim_job('{id}','{}',1)", random_uuid()),
                )
                .await?;
            assert_eq!(accepted["status"], "confirmed");

            let titles_sql = format!(
                "select public.assignment_job_titles(array['{id}'::uuid,'d7000000-0000-4000-8000-000000000001'::uuid])"
            );
            assert_eq!(
                db.actor_json(&teacher, &titles_sql).await?,
                json!([{"id": id, "title": "Discovery item 0002"}])
            );
            assert_eq!(db.actor_json(&peer, &titles_sql).await?, json!([]));
            assert_eq!(db.actor_json(&manager, &titles_sql).await?, json!([]));

            let summary = db.actor_json(&teacher, "select public.job_dashboard()").await?;
            assert_eq!(summary["assignment_count"], 1);
            assert_eq!(summary["next_session_count"], 1);
            assert_eq!(summary["next_assignments"][0]["job"]["id"], id);

            db.sql(&format!(
                "update public.lecturer_topics set verified=true,valid_until=now()+interval '1 day'\n\
                 where user_id='{teacher}' and topic_id='{topic}'"
            ))
            .await?;
            let summary = db.actor_json(&teacher, "select public.job_dashboard()").await?;
            assert_eq!(summary["matching"], true);
            assert_eq!(
                summary["suggestions"][0]["id"],
                "d7000000-0000-4000-8000-000000000001"
            );

            db.sql(&format!(
                "update public.lecturer_topics set valid_until=now()-interval '1 day' where user_id='{teacher}'and topic_id='{topic}'"
            ))
            .await?;
            assert_eq!(
                db.actor_json(&teacher, "select public.job_dashboard()").await?["matching"],
                true
            );

            db.sql(
                "insert into public.job_sessions(job_id,starts_at,ends_at)values('d7000000-0000-4000-8000-000000000001','2060-01-10T08:00:00Z','2060-01-10T10:00:00Z')",
            )
            .await?;
            assert_eq!(
                json_items(
                    &discovery_rpc(
                        &db,
                        &teacher,
                        &json!({
                            "topic_ids": [topic],
                            "from": "2060-01-05",
                            "to": "2060-01-06",
                            "zone": "UTC",
                        }),
                        None,
                        50,
                        "aal1",
                    )
                    .await?
                )?
                .len(),
                0,
                "A gap between sessions is not a matching teaching day"
            );

            checks += 1;
            println!("PASS Calendar titles come only from own confirmed allocations and declared expertise remains valid after attestation expiry");
        }

        // 10. Role removal commits before waiting saved-view creates or deletes, with fresh authorization after the profile lock
        {
            let subject = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email)values('{subject}','discovery-revocation@example.invalid')"
            ))
            .await?;

            for operation in ["save", "remove"] {
                db.actor_with_aal(
                    &manager,
                    "aal1",
                    &format!("select public.set_account_roles('{subject}',array['lecturer'])"),
                )
                .await?;
                let id = random_uuid();
                let label = format!("job_view_revocation_{operation}");
                if operation == "remove" {
                    db.actor(
                        &subject,
                        &format!(
                            "select public.save_job_view('{id}','Fictional retained revoked view','{{}}',0)"
                        ),
                    )
                    .await?;
                }

                // This transaction has already performed the REAL public role mutation,
                // holding the profile FOR UPDATE, but its revocation is not committed.
                let revocation_handle = {
                    let db = db.clone();
                    let manager = manager.clone();
                    let subject = subject.clone();
                    let label = label.clone();
                    tokio::spawn(async move {
                        db.actor_with_aal(
                            &manager,
                            "aal1",
                            &format!(
                                "select set_config('application_name','{label}',true);select public.set_account_roles('{subject}',array['guest']);select pg_sleep(3)"
                            ),
                        )
                        .await
                    })
                };

                wait_until(
                    &db,
                    &format!(
                        "select exists(select 1 from pg_stat_activity where datname=current_database()and application_name='{label}'and wait_event='PgSleep')"
                    ),
                    "Role mutation reached its controlled pre-commit barrier",
                )
                .await?;

                assert_eq!(
                    db.sql(&format!(
                        "select exists(select 1 from public.user_roles where user_id='{subject}'and role='lecturer')"
                    ))
                    .await?,
                    "t",
                    "The mutation starts while the old role is still visible"
                );

                let mutation_call = if operation == "save" {
                    format!("save_job_view('{id}','Fictional rejected revoked create','{{}}',0)")
                } else {
                    format!("remove_job_view('{id}',1)")
                };
                let mutation_handle = {
                    let db = db.clone();
                    let subject = subject.clone();
                    let label = label.clone();
                    tokio::spawn(async move {
                        db.actor(
                            &subject,
                            &format!(
                                "select set_config('application_name','{label}_waiting',true);select public.{mutation_call}"
                            ),
                        )
                        .await
                    })
                };

                wait_until(
                    &db,
                    &format!(
                        "select exists(select 1 from pg_stat_activity where datname=current_database()and application_name='{label}_waiting'and wait_event_type='Lock')"
                    ),
                    "Saved-view mutation actually waits behind the profile revocation",
                )
                .await?;

                let role_result = revocation_handle
                    .await
                    .map_err(|err| QaError::new(format!("revocation task panicked: {err}")))?;
                assert!(
                    role_result.is_ok(),
                    "revocation failed: {:?}",
                    role_result.err()
                );

                let mutation_result = mutation_handle
                    .await
                    .map_err(|err| QaError::new(format!("mutation task panicked: {err}")))?;
                let mutation_err =
                    mutation_result.expect_err("expected 42501 after role revocation");
                assert!(mutation_err.matches("42501"), "{mutation_err}");

                assert_eq!(
                    db.sql(&format!(
                        "select string_agg(role,',')from public.user_roles where user_id='{subject}'"
                    ))
                    .await?,
                    "guest"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)from private.saved_job_views where id='{id}'"
                    ))
                    .await?,
                    if operation == "save" { "0" } else { "1" },
                    "Revoked creates write nothing and revoked removals preserve the observed view"
                );
                if operation == "remove" {
                    assert_eq!(
                        db.sql(&format!(
                            "select version from private.saved_job_views where id='{id}'"
                        ))
                        .await?,
                        "1"
                    );
                }
            }

            assert_eq!(
                db.sql(
                    "select bool_and(p.provolatile='v')from pg_proc p join pg_namespace n on n.oid=p.pronamespace where n.nspname in('private','public')and p.proname in('save_job_view','remove_job_view')",
                )
                .await?,
                "t"
            );
            db.actor_with_aal(
                &manager,
                "aal1",
                &format!("select public.set_account_roles('{subject}',array['lecturer'])"),
            )
            .await?;

            checks += 1;
            println!("PASS Role removal commits before waiting saved-view creates or deletes, with fresh authorization after the profile lock");
        }

        // 11. Dashboard counts only open offers while retaining draft, expired and near-term management counts
        {
            let teacher_before = db
                .actor_json(&teacher, "select public.job_dashboard()")
                .await?;
            let manager_before = db
                .actor_json(&manager, "select public.job_dashboard()")
                .await?;

            db.sql(
                "
                insert into public.jobs (
                    title, customer_name, delivery_type, status, claim_deadline, amount,
                    total_amount, currency, rate_unit, terms
                ) values
                    ('Dashboard future', 'Fictional academy', 'online', 'published', null, 100, 100, 'EUR', 'fixed_total', 'Fixture'),
                    ('Dashboard started', 'Fictional academy', 'online', 'published', null, 100, 100, 'EUR', 'fixed_total', 'Fixture'),
                    ('Dashboard expired', 'Fictional academy', 'online', 'published', now() - interval '1 day', 100, 100, 'EUR', 'fixed_total', 'Fixture'),
                    ('Dashboard unscheduled', 'Fictional academy', 'online', 'published', null, 100, 100, 'EUR', 'fixed_total', 'Fixture'),
                    ('Dashboard draft', 'Fictional academy', 'online', 'draft', null, 100, 100, 'EUR', 'fixed_total', 'Fixture'),
                    ('Dashboard archived', 'Fictional academy', 'online', 'archived', null, 100, 100, 'EUR', 'fixed_total', 'Fixture');
                insert into public.job_sessions(job_id, starts_at, ends_at)
                    select id, now() + interval '2 days', now() + interval '2 days 1 hour'
                    from public.jobs
                    where title in ('Dashboard future', 'Dashboard started', 'Dashboard expired', 'Dashboard archived');
                insert into public.job_sessions(job_id, starts_at, ends_at)
                    select id, now() - interval '1 day', now() - interval '23 hours'
                    from public.jobs where title = 'Dashboard started';
            ",
            )
            .await?;

            let teaching = db
                .actor_json(&teacher, "select public.job_dashboard()")
                .await?;
            let management = db
                .actor_json(&manager, "select public.job_dashboard()")
                .await?;
            assert_eq!(
                json_num(&teaching["open_count"])?,
                json_num(&teacher_before["open_count"])? + 1.0
            );
            assert_eq!(teaching["management"], Value::Null);
            assert_eq!(
                teaching["next_session_count"],
                teacher_before["next_session_count"]
            );
            assert_eq!(
                teaching["next_assignments"],
                teacher_before["next_assignments"]
            );
            assert_eq!(
                json_num(&management["open_count"])?,
                json_num(&manager_before["open_count"])? + 1.0
            );
            assert_eq!(
                management["management"],
                json!({
                    "drafts": manager_before["management"]["drafts"]
                        .as_i64()
                        .ok_or_else(|| QaError::new("expected integer drafts"))?
                        + 1,
                    "expired": manager_before["management"]["expired"]
                        .as_i64()
                        .ok_or_else(|| QaError::new("expected integer expired"))?
                        + 1,
                    "upcoming": manager_before["management"]["upcoming"]
                        .as_i64()
                        .ok_or_else(|| QaError::new("expected integer upcoming"))?
                        + 3,
                })
            );
            for who in [&client, &learner] {
                let err = db
                    .actor_json(who, "select public.job_dashboard()")
                    .await
                    .expect_err("expected 42501 for non-staff job_dashboard");
                assert!(err.matches("42501"), "{err}");
            }

            checks += 1;
            println!("PASS Dashboard counts only open offers while retaining draft, expired and near-term management counts");
        }

        // 12. Dashboard preview gives each upcoming allocation a row before repeat dates and distinguishes internal billing
        {
            let long = random_uuid();
            let later = random_uuid();
            let internal = random_uuid();
            let company = random_uuid();
            let template = random_uuid();
            let run = random_uuid();

            let before = db
                .actor_json(&teacher, "select public.job_dashboard()")
                .await?;
            db.sql(&format!(
                "
                insert into public.organisations(id,name) values ({company_q},'Fictional teaching company');
                insert into private.company_lecturers(organisation_id,lecturer_id) values ({company_q},{teacher_q});
                insert into public.course_templates(id,title) values ({template_q},'Fictional internal course');
                insert into public.course_runs(id,template_id,organisation_id,own_lecturers_only)
                  values ({run_q},{template_q},{company_q},true);
                insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms,requires_contract,company_internal)
                  values
                    ({long_q},null,'Fictional six-day assignment','Fictional','online','published',100,'EUR','per_day',600,'Terms',false,false),
                    ({later_q},null,'Fictional later assignment','Fictional','online','published',50,'EUR','fixed_total',50,'Terms',false,false),
                    ({internal_q},{run_q},'Fictional internal assignment','Fictional','online','published',0,'EUR','fixed_total',0,'Terms',false,true);
                insert into public.job_sessions(job_id,starts_at,ends_at)
                  select {long_q},now()+d*interval '1 day',now()+d*interval '1 day'+interval '1 hour' from generate_series(3,8) d;
                insert into public.job_sessions(job_id,starts_at,ends_at)
                  values ({later_q},now()+interval '9 days',now()+interval '9 days 1 hour');
                insert into public.course_sessions(course_run_id,starts_at,ends_at)
                  values ({run_q},now()+interval '10 days',now()+interval '10 days 1 hour');
                insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
                  select {internal_q},id,starts_at,ends_at from public.course_sessions where course_run_id={run_q};
            ",
                company_q = q(&company),
                teacher_q = q(&teacher),
                template_q = q(&template),
                run_q = q(&run),
                long_q = q(&long),
                later_q = q(&later),
                internal_q = q(&internal),
            ))
            .await?;

            takeover_company_fixture(&db, &manager, &company).await?;
            for id in [&long, &later, &internal] {
                let claim = db
                    .actor_json(
                        &teacher,
                        &format!(
                            "select public.claim_job({},{},1)",
                            q(id),
                            q(&random_uuid())
                        ),
                    )
                    .await?;
                assert_eq!(claim["status"], "confirmed");
            }

            let summary = db
                .actor_json(&teacher, "select public.job_dashboard()")
                .await?;
            let rows = summary["next_assignments"]
                .as_array()
                .ok_or_else(|| QaError::new("expected next_assignments array"))?;
            assert_eq!(
                json_num(&summary["next_session_count"])?,
                json_num(&before["next_session_count"])? + 8.0
            );
            assert_eq!(rows.len(), 5);

            let row_job_ids = dedup_preserve_order(
                rows.iter()
                    .filter_map(|row| row["job"]["id"].as_str().map(str::to_owned)),
            );
            let mut expected_job_ids = vec![long.clone(), later.clone(), internal.clone()];
            if let Some(before_rows) = before["next_assignments"].as_array() {
                for row in before_rows {
                    if let Some(jid) = row["job"]["id"].as_str() {
                        expected_job_ids.push(jid.to_owned());
                    }
                }
            }
            assert_eq!(row_job_ids, expected_job_ids);

            let first = db
                .sql(&format!(
                    "select to_jsonb(starts_at) from public.job_sessions where job_id={} order by starts_at,id limit 1",
                    q(&long)
                ))
                .await?;
            assert_eq!(rows[0]["starts_at"], serde_json::from_str::<Value>(&first)?);
            assert_eq!(rows[0]["job"]["company_internal"], false);

            let internal_row = rows
                .iter()
                .find(|row| row["job"]["id"] == internal)
                .ok_or_else(|| QaError::new("expected internal assignment row"))?;
            assert_eq!(
                internal_row["job"],
                json!({
                    "id": internal,
                    "title": "Fictional internal assignment",
                    "company_internal": true,
                })
            );

            let long_row = rows
                .iter()
                .find(|row| row["job"]["id"] == long)
                .ok_or_else(|| QaError::new("expected long assignment row"))?;
            assert_eq!(long_row["accepted_fee"]["currency"], "EUR");
            assert_num_eq(&long_row["accepted_fee"]["total_amount"], 600.0, "long fee");
            assert_eq!(
                long_row["accepted_fee"]
                    .as_object()
                    .map(Map::len)
                    .unwrap_or_default(),
                2
            );

            let later_row = rows
                .iter()
                .find(|row| row["job"]["id"] == later)
                .ok_or_else(|| QaError::new("expected later assignment row"))?;
            assert_eq!(later_row["accepted_fee"]["currency"], "EUR");
            assert_num_eq(&later_row["accepted_fee"]["total_amount"], 50.0, "later fee");
            assert_eq!(
                later_row["accepted_fee"]
                    .as_object()
                    .map(Map::len)
                    .unwrap_or_default(),
                2
            );

            assert_eq!(internal_row["accepted_fee"], Value::Null);
            assert_eq!(
                db.actor_json(&peer, "select public.job_dashboard()")
                    .await?["next_assignments"],
                json!([])
            );
            assert_eq!(
                db.actor_json(&manager, "select public.job_dashboard()")
                    .await?["next_assignments"],
                json!([])
            );

            checks += 1;
            println!("PASS Dashboard preview gives each upcoming allocation a row before repeat dates and distinguishes internal billing");
        }

        // 13. Existing-token revocation and complete anonymous/helper grants remain authoritative
        {
            db.sql(&format!(
                "delete from public.user_roles where user_id='{teacher}'"
            ))
            .await?;
            let err = discovery_rpc(&db, &teacher, &json!({}), None, 50, "aal1")
                .await
                .expect_err("expected 42501 after teacher role deletion");
            assert!(err.matches("42501"), "{err}");

            let err = db
                .actor(&teacher, "select public.saved_job_views()")
                .await
                .expect_err("expected 42501 for saved_job_views after role deletion");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "update public.profiles set active=false where id='{peer}'"
            ))
            .await?;
            let err = discovery_rpc(&db, &peer, &json!({}), None, 50, "aal1")
                .await
                .expect_err("expected 42501 for inactive peer");
            assert!(err.matches("42501"), "{err}");

            assert_eq!(
                db.sql(
                    "select count(*)from pg_proc p join pg_namespace n on n.oid=p.pronamespace where n.nspname in('public','private')and has_function_privilege('anon',p.oid,'execute')and p.oid not in(to_regprocedure('public.require_portal_access()'),to_regprocedure('private.require_portal_access()'),to_regprocedure('public.installation_capabilities()'),to_regprocedure('private.installation_capability_projection()'),coalesce(to_regprocedure('public.academy_public_branding()')::oid,0),coalesce(to_regprocedure('private.academy_public_branding()')::oid,0),coalesce(to_regprocedure('public.academy_public_brand_links()')::oid,0),coalesce(to_regprocedure('private.academy_public_brand_links()')::oid,0),coalesce(to_regprocedure('public.academy_public_logo()')::oid,0),coalesce(to_regprocedure('private.academy_public_logo()')::oid,0),coalesce(to_regprocedure('public.academy_pwa_icon()')::oid,0),coalesce(to_regprocedure('private.academy_pwa_icon()')::oid,0))",
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(
                    "select count(*)from pg_proc p join pg_namespace n on n.oid=p.pronamespace where n.nspname='private'and p.proname in('job_discovery_filters','job_discovery_candidates','job_discovery_item')and has_function_privilege('authenticated',p.oid,'execute')",
                )
                .await?,
                "0"
            );

            checks += 1;
            println!("PASS Existing-token revocation and complete anonymous/helper grants remain authoritative");
        }

        println!("{checks} job-discovery PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_job_discovery failed");
}

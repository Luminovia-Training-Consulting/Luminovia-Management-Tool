//! Ported from `scripts/course-json-rate-totals-db-tests.mjs`.
//! Verify optional portable unit-rate totals through the staff and company RPCs.

use serde_json::{Map, Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn first_session() -> Value {
    json!({
        "starts_at": "2064-05-04T10:00:00+02:00",
        "ends_at": "2064-05-04T11:30:00+02:00",
    })
}

fn second_session() -> Value {
    json!({
        "starts_at": "2064-05-05T10:00:00+02:00",
        "ends_at": "2064-05-05T10:30:00+02:00",
    })
}

#[derive(Default)]
struct PackOptions {
    title: Option<&'static str>,
    sessions: Option<Vec<Value>>,
    linked: Option<bool>,
    basis: Option<&'static str>,
    pricing: Option<Map<String, Value>>,
    offer: Option<Map<String, Value>>,
}

fn pack(unit: &str, amount: f64, options: PackOptions) -> Value {
    let mut pricing = Map::new();
    pricing.insert(
        "basis".to_owned(),
        Value::String(options.basis.unwrap_or("gross").to_owned()),
    );
    pricing.insert("amount".to_owned(), json!(amount));
    pricing.insert("rate_unit".to_owned(), Value::String(unit.to_owned()));
    pricing.insert("currency".to_owned(), Value::String("EUR".to_owned()));
    if let Some(extra) = options.pricing {
        for (k, v) in extra {
            pricing.insert(k, v);
        }
    }

    let mut offer = Map::new();
    offer.insert(
        "linked_course".to_owned(),
        Value::Bool(options.linked.unwrap_or(false)),
    );
    offer.insert(
        "audience".to_owned(),
        Value::String("marketplace".to_owned()),
    );
    offer.insert(
        "terms".to_owned(),
        Value::String("Fictional assignment terms.".to_owned()),
    );
    offer.insert("pricing".to_owned(), Value::Object(pricing));
    if let Some(extra) = options.offer {
        for (k, v) in extra {
            offer.insert(k, v);
        }
    }

    json!({
        "format": "luminovia.course",
        "version": 1,
        "course": {
            "title": options.title.unwrap_or("Fictional quantity-tested course"),
            "description": "Fictional learning objectives and exercises.",
        },
        "run": {
            "time_zone": "Europe/Berlin",
            "delivery_type": "online",
            "sessions": options.sessions.unwrap_or_else(|| vec![first_session()]),
        },
        "offer": Value::Object(offer),
    })
}

async fn rpc(db: &TestDatabase, who: &str, name: &str, args: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            "aal2",
            &format!(
                "\n      set local request.path = {};\n      set local request.method = 'POST';\n      select public.require_portal_access();\n      select to_jsonb(public.{name}({args}));",
                q(&format!("/rpc/{name}")),
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

#[allow(clippy::too_many_arguments)]
async fn load(
    db: &TestDatabase,
    customer: &str,
    payload: &Value,
    who: &str,
    org: &str,
    request: &str,
    batch: bool,
    publish: bool,
) -> Result<Value, QaError> {
    let company = who == customer;
    let name = format!(
        "{}import_course_json{}",
        if company { "company_" } else { "" },
        if batch { "_batch_item" } else { "" }
    );
    let trailing = format!(
        "{}{}",
        if company {
            String::new()
        } else {
            format!(",{publish}")
        },
        if batch { ",false" } else { "" }
    );
    let payload_str = serde_json::to_string(payload)?;
    rpc(
        db,
        who,
        &name,
        &format!(
            "{},{},{}::jsonb{trailing}",
            q(request),
            q(org),
            q(&payload_str)
        ),
    )
    .await
}

async fn exported_price(db: &TestDatabase, who: &str, id: &str) -> Result<Value, QaError> {
    let exported = rpc(
        db,
        who,
        "course_json_export",
        &format!("null,null,{},false,false,false", q(id)),
    )
    .await?;
    Ok(exported["offer"]["pricing"].clone())
}

async fn customer_price(db: &TestDatabase, id: &str) -> Result<f64, QaError> {
    let raw = db
        .sql(&format!(
            "select payload->>'gross_total_amount' from private.client_course_requests where id={}",
            q(id)
        ))
        .await?;
    raw.parse::<f64>()
        .map_err(|e| QaError::new(format!("Invalid gross_total_amount '{raw}': {e}")))
}

fn assert_cents_eq(actual: Option<f64>, expected: f64) {
    assert_eq!(
        actual.map(f64::to_bits),
        Some(expected.to_bits()),
        "expected {expected}, got {actual:?}"
    );
}

#[tokio::test]
async fn db_course_json_rate_totals() {
    if !qa::require_portal_test_mode("db_course_json_rate_totals") {
        return;
    }

    with_default_test_database("course_json_rate_totals", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let customer = random_uuid();
        let provider = random_uuid();
        let other_provider = random_uuid();

        db.sql(&format!(
            "\n    insert into auth.users(id,email_confirmed_at) values ({},now()),({},now()),({},now());\n    insert into public.user_roles(user_id,role) values ({},'admin'),({},'management'),({},'client');\n    insert into public.organisations(id,name) values ({},'Fictional provider'),({},'Fictional other provider');\n    insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});\n  ",
            q(&admin),
            q(&manager),
            q(&customer),
            q(&admin),
            q(&manager),
            q(&customer),
            q(&provider),
            q(&other_provider),
            q(&customer),
            q(&provider),
        ))
        .await?;
        let doc_id = random_uuid();
        let ver_id = random_uuid();
        let client_id = random_uuid();
        let digest = "a".repeat(64);
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values ({0},{1},{1},'personal','organisation_contract','Fictional company agreement.pdf','application/pdf',1,'clean',{2});
             insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256,scanner_version) values ({3},{0},{1},{2},1,{4},'Fictional company agreement.pdf','application/pdf',1,'clean',{5},'Luminovia file format validation v1');
             update public.documents set current_version_id={3} where id={0};
             insert into private.organisation_contract_files(document_id,version_id,organisation_id,expected_sha256,retained_at) values ({0},{3},{6},{5},clock_timestamp());",
            q(&doc_id),
            q(&customer),
            q(&client_id),
            q(&ver_id),
            q(&format!("{customer}/{ver_id}")),
            q(&digest),
            q(&provider),
        ))
        .await?;

        let overnight = json!({
            "starts_at": "2064-05-04T21:00:00Z",
            "ends_at": "2064-05-04T22:00:00.000001Z",
        });
        let daily_package = pack(
            "per_day",
            125.01,
            PackOptions {
                basis: Some("net"),
                title: Some("Fictional midnight block"),
                sessions: Some(vec![first_session(), overnight]),
                ..Default::default()
            },
        );
        let daily_key = random_uuid();
        let daily = load(
            &db,
            &customer,
            &daily_package,
            &manager,
            &provider,
            &daily_key,
            false,
            true,
        )
        .await?;
        assert_eq!(daily["published"], true);
        let daily_job_id = daily["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("daily.job_id must be string"))?;
        assert_cents_eq(
            exported_price(&db, &manager, daily_job_id).await?["total_amount"].as_f64(),
            250.02,
        );
        assert_eq!(
            load(
                &db,
                &customer,
                &daily_package,
                &manager,
                &provider,
                &daily_key,
                false,
                true,
            )
            .await?,
            daily
        );

        let mut explicit_equivalent = daily_package.clone();
        explicit_equivalent["offer"]["pricing"]["total_amount"] = json!(250.02);
        let conflict_err = load(
            &db,
            &customer,
            &explicit_equivalent,
            &manager,
            &provider,
            &daily_key,
            false,
            true,
        )
        .await
        .expect_err("expected PT409 on explicit equivalent");
        assert!(conflict_err.matches("PT409"), "{conflict_err}");

        let mut legacy_pricing = Map::new();
        legacy_pricing.insert("total_amount".to_owned(), json!(199.99));
        let explicit_legacy = load(
            &db,
            &customer,
            &pack(
                "per_day",
                125.01,
                PackOptions {
                    basis: Some("net"),
                    pricing: Some(legacy_pricing),
                    ..Default::default()
                },
            ),
            &admin,
            &provider,
            &random_uuid(),
            false,
            false,
        )
        .await?;
        let explicit_legacy_job_id = explicit_legacy["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("explicit_legacy.job_id must be string"))?;
        assert_cents_eq(
            exported_price(&db, &admin, explicit_legacy_job_id).await?["total_amount"].as_f64(),
            199.99,
        );

        let training = json!({
            "configuration": {
                "unit_minutes": 30,
                "components": [
                    {
                        "kind": "preparation",
                        "label": "Fictional allowance",
                        "basis": "teaching_hour",
                        "treatment": "custom",
                        "customer_rate": "10.00",
                        "agreed_rate": "4.00",
                        "reason": "Fictional rate.",
                    },
                ],
            },
            "unpaid_breaks": [
                {
                    "starts_at": "2064-05-04T08:00:00Z",
                    "ends_at": "2064-05-04T09:30:00Z",
                    "minutes": 15,
                },
            ],
            "physical_sessions": [],
        });
        let mut training_offer = Map::new();
        training_offer.insert("training_components".to_owned(), training);
        let training_package = pack(
            "per_teaching_unit",
            20.01,
            PackOptions {
                linked: Some(true),
                title: Some("Fictional thirty-minute units"),
                sessions: Some(vec![first_session(), second_session()]),
                offer: Some(training_offer),
                ..Default::default()
            },
        );
        let linked = load(
            &db,
            &customer,
            &training_package,
            &admin,
            &provider,
            &random_uuid(),
            true,
            false,
        )
        .await?;
        assert!(
            linked["course_run_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty()),
            "expected linked.course_run_id"
        );
        let linked_job_id = linked["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("linked.job_id must be string"))?;
        assert_cents_eq(
            exported_price(&db, &admin, linked_job_id).await?["total_amount"].as_f64(),
            70.04,
        );
        let manager_err = load(
            &db,
            &customer,
            &training_package,
            &manager,
            &provider,
            &random_uuid(),
            false,
            false,
        )
        .await
        .expect_err("expected 42501 for manager on training package");
        assert!(manager_err.matches("42501"), "{manager_err}");

        let mut bad_break = training_package.clone();
        bad_break["offer"]["training_components"]["unpaid_breaks"][0]["minutes"] = json!(91);
        let bad_break_err = load(
            &db,
            &customer,
            &bad_break,
            &admin,
            &provider,
            &random_uuid(),
            false,
            false,
        )
        .await
        .expect_err("expected 22023 course_json_price_quantity_invalid");
        assert!(
            bad_break_err.matches("22023")
                && bad_break_err.matches("course_json_price_quantity_invalid"),
            "{bad_break_err}"
        );

        let mut course_only = pack(
            "per_hour",
            49.99,
            PackOptions {
                linked: Some(true),
                title: Some("Fictional saved course available through planning"),
                ..Default::default()
            },
        );
        let plan_offer = course_only
            .as_object_mut()
            .and_then(|obj| obj.remove("offer"))
            .ok_or_else(|| QaError::new("pack missing offer"))?;
        let saved_course = load(
            &db,
            &customer,
            &course_only,
            &admin,
            &provider,
            &random_uuid(),
            false,
            false,
        )
        .await?;
        let saved_course_run_id = saved_course["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("saved_course.course_run_id must be string"))?;
        let saved_run = rpc(
            &db,
            &admin,
            "course_catalogue_json_read",
            &format!("'course_run',{}", q(saved_course_run_id)),
        )
        .await?;
        let plan = json!({
            "format": "luminovia.platform.plan",
            "version": 1,
            "operations": [
                {
                    "key": "derived-offer",
                    "kind": "job",
                    "action": "create",
                    "values": {
                        "organisation_id": provider,
                        "run_id": saved_run["id"],
                        "run_revision": saved_run["revision"],
                        "offer": plan_offer,
                    },
                },
            ],
        });
        let planned = rpc(
            &db,
            &admin,
            "platform_json_plan",
            &format!(
                "{}::jsonb,{},true",
                q(&serde_json::to_string(&plan)?),
                q(&random_uuid())
            ),
        )
        .await?;
        let planned_job_id = planned["results"][0]["id"]
            .as_str()
            .ok_or_else(|| QaError::new("planned.results[0].id must be string"))?;
        assert_cents_eq(
            exported_price(&db, &admin, planned_job_id).await?["total_amount"].as_f64(),
            74.99,
        );

        let hourly_package = pack(
            "per_hour",
            49.99,
            PackOptions {
                title: Some("Fictional hourly request"),
                ..Default::default()
            },
        );
        let company_key = random_uuid();
        let customer_draft = load(
            &db,
            &customer,
            &hourly_package,
            &customer,
            &provider,
            &company_key,
            true,
            false,
        )
        .await?;
        assert_eq!(customer_draft["job_id"], Value::Null);
        assert_eq!(customer_draft["published"], false);
        let draft_request_id = customer_draft["client_request_id"]
            .as_str()
            .ok_or_else(|| QaError::new("customer_draft.client_request_id must be string"))?;
        assert_cents_eq(Some(customer_price(&db, draft_request_id).await?), 74.99);
        assert_eq!(
            load(
                &db,
                &customer,
                &hourly_package,
                &customer,
                &provider,
                &company_key,
                true,
                false,
            )
            .await?,
            customer_draft
        );

        let other_org_err = load(
            &db,
            &customer,
            &hourly_package,
            &customer,
            &other_provider,
            &random_uuid(),
            false,
            false,
        )
        .await
        .expect_err("expected 42501 for customer on other provider");
        assert!(other_org_err.matches("42501"), "{other_org_err}");

        let customer_units = load(
            &db,
            &customer,
            &pack("per_teaching_unit", 19.99, PackOptions::default()),
            &customer,
            &provider,
            &random_uuid(),
            false,
            false,
        )
        .await?;
        let units_request_id = customer_units["client_request_id"]
            .as_str()
            .ok_or_else(|| QaError::new("customer_units.client_request_id must be string"))?;
        assert_cents_eq(Some(customer_price(&db, units_request_id).await?), 39.98);

        let mut override_pricing = Map::new();
        override_pricing.insert("total_amount".to_owned(), json!(99.02));
        let customer_override = load(
            &db,
            &customer,
            &pack(
                "per_hour",
                49.99,
                PackOptions {
                    pricing: Some(override_pricing),
                    ..Default::default()
                },
            ),
            &customer,
            &provider,
            &random_uuid(),
            false,
            false,
        )
        .await?;
        let override_request_id = customer_override["client_request_id"]
            .as_str()
            .ok_or_else(|| QaError::new("customer_override.client_request_id must be string"))?;
        assert_cents_eq(Some(customer_price(&db, override_request_id).await?), 99.02);

        for who in [&admin, &customer] {
            let fixed_err = load(
                &db,
                &customer,
                &pack("fixed_total", 200.0, PackOptions::default()),
                who,
                &provider,
                &random_uuid(),
                false,
                false,
            )
            .await
            .expect_err("expected 22023 for fixed_total without total_amount");
            assert!(fixed_err.matches("22023"), "{fixed_err}");

            let mut null_pricing = Map::new();
            null_pricing.insert("total_amount".to_owned(), Value::Null);
            let null_total_err = load(
                &db,
                &customer,
                &pack(
                    "per_hour",
                    49.99,
                    PackOptions {
                        pricing: Some(null_pricing),
                        ..Default::default()
                    },
                ),
                who,
                &provider,
                &random_uuid(),
                false,
                false,
            )
            .await
            .expect_err("expected 22023 for null total_amount");
            assert!(null_total_err.matches("22023"), "{null_total_err}");

            let overflow_err = load(
                &db,
                &customer,
                &pack("per_hour", 9_999_999_999.99, PackOptions::default()),
                who,
                &provider,
                &random_uuid(),
                false,
                false,
            )
            .await
            .expect_err("expected 22023 course_json_price_total_invalid");
            assert!(
                overflow_err.matches("22023")
                    && overflow_err.matches("course_json_price_total_invalid"),
                "{overflow_err}"
            );

            let excess_precision = json!({
                "starts_at": "2064-05-04T10:00:00+02:00",
                "ends_at": "2064-05-04T11:30:00.0000001+02:00",
            });
            let precision_err = load(
                &db,
                &customer,
                &pack(
                    "per_hour",
                    49.99,
                    PackOptions {
                        sessions: Some(vec![excess_precision]),
                        ..Default::default()
                    },
                ),
                who,
                &provider,
                &random_uuid(),
                false,
                false,
            )
            .await
            .expect_err("expected 22023 course_json_price_quantity_invalid");
            assert!(
                precision_err.matches("22023")
                    && precision_err.matches("course_json_price_quantity_invalid"),
                "{precision_err}"
            );
        }

        assert_eq!(
            db.sql(
                "select has_function_privilege('authenticated','private.course_json_rate_total(text,numeric,text,jsonb,jsonb,jsonb)','EXECUTE')"
            )
            .await?,
            "f"
        );
        println!(
            "PASS Staff, linked and batch/company rate-only JSON totals preserve exact cents, roles, explicit totals and request identity"
        );
        Ok(())
    })
    .await
    .expect("db_course_json_rate_totals failed");
}

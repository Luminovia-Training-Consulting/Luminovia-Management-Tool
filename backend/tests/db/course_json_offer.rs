use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::{takeover_company_fixture, takeover_lecturer_fixtures};
use crate::qa::util::{QaError, random_uuid};
use crate::qa::{self};

const CURRENCY: &str = "CHF";
const TERMS: &str = "Fictional revised order terms.";

fn required_topic() -> Value {
    json!({
        "kind": "topic",
        "label_de": "JSON-Fachthema",
        "label_en": "JSON subject",
    })
}

fn merge_object(mut base: Value, patch: Value) -> Value {
    if let (Some(base_map), Value::Object(patch_map)) = (base.as_object_mut(), patch) {
        for (k, v) in patch_map {
            base_map.insert(k, v);
        }
    }
    base
}

fn without_keys(mut obj: Value, keys: &[&str]) -> Value {
    if let Some(map) = obj.as_object_mut() {
        for k in keys {
            map.remove(*k);
        }
    }
    obj
}

fn course_package(month: &str, offer_overrides: Value) -> Value {
    let base_offer = json!({
        "linked_course": false,
        "audience": "marketplace",
        "terms": TERMS,
        "requires_contract": false,
        "claim_deadline": "2063-12-01T10:00:00+01:00",
        "pricing": {
            "basis": "net",
            "amount": 125,
            "total_amount": 250,
            "currency": CURRENCY,
            "rate_unit": "per_hour",
        },
    });
    json!({
        "format": "luminovia.course",
        "version": 1,
        "course": {
            "title": "Fictional portable course",
            "description": "Shared course description",
        },
        "run": {
            "time_zone": "Europe/Berlin",
            "delivery_type": "online",
            "sessions": [
                {
                    "starts_at": format!("2064-{month}-01T10:00:00+01:00"),
                    "ends_at": format!("2064-{month}-01T12:00:00+01:00"),
                }
            ],
        },
        "offer": merge_object(base_offer, offer_overrides),
    })
}

fn json_eq_js(a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Value::Number(na), Value::Number(nb)) => {
            if let (Some(ia), Some(ib)) = (na.as_i128(), nb.as_i128()) {
                return ia == ib;
            }
            if let (Some(fa), Some(fb)) = (na.as_f64(), nb.as_f64()) {
                return fa == fb;
            }
            false
        }
        (Value::Array(aa), Value::Array(bb)) => {
            aa.len() == bb.len() && aa.iter().zip(bb).all(|(x, y)| json_eq_js(x, y))
        }
        (Value::Object(ma), Value::Object(mb)) => {
            ma.len() == mb.len()
                && ma
                    .iter()
                    .all(|(k, va)| mb.get(k).is_some_and(|vb| json_eq_js(va, vb)))
        }
        _ => false,
    }
}

fn assert_json_eq(actual: &Value, expected: &Value) {
    assert!(
        json_eq_js(actual, expected),
        "JSON mismatch:\n  actual:   {actual}\n  expected: {expected}"
    );
}

fn assert_err_matches(err: QaError, patterns: &[&str]) {
    assert!(
        patterns.iter().any(|p| err.matches(p)),
        "expected error matching {patterns:?}, got: {err}"
    );
}

fn str_field<'a>(val: &'a Value, key: &str) -> Result<&'a str, QaError> {
    val.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| QaError::new(format!("Expected string field '{key}' in {val}")))
}

async fn rpc(db: &Arc<TestDatabase>, who: &str, query: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(who, "aal2", &format!("select to_jsonb(public.{query})"))
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn uuid_array_sql(ids: &[&str]) -> String {
    let quoted: Vec<String> = ids.iter().map(|id| q(id)).collect();
    format!("array[{}]::uuid[]", quoted.join(","))
}

fn with_account(pkg: &Value, account_id: &str, display_name: &str) -> Value {
    let mut next = pkg.clone();
    next["offer"]["assignee"] = json!({
        "display_name": display_name,
        "account_id": account_id,
    });
    next
}

fn priced_internal_package(pkg: &Value, amount: Value) -> Value {
    let mut next = pkg.clone();
    next["offer"]["internal_customer_price"] = amount;
    next
}

fn select_job(pkg: &Value, id: &str) -> Value {
    let mut next = pkg.clone();
    next["offer"]["existing_job_id"] = json!(id);
    next
}

/// Ported from `scripts/course-json-offer-db-tests.mjs`.
#[tokio::test]
async fn db_course_json_offers() {
    if !qa::require_portal_test_mode("db_course_json_offers") {
        return;
    }

    with_default_test_database("course_json_offers", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let duplicate = random_uuid();
        let company = random_uuid();
        let custom_topic = random_uuid();
        let contact = random_uuid();
        let other_company = random_uuid();
        let archived_company = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&manager, "management"),
            (&lecturer, "lecturer"),
            (&duplicate, "lecturer"),
            (&contact, "client"),
        ];
        let instructor = "Fictional JSON Instructor";
        let users_values = roles
            .iter()
            .map(|(id, _)| format!("({}, {}, now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
               {users_values};
             insert into public.user_roles(user_id,role) values
               {roles_values};
             update public.profiles set display_name = {instr} where id = {lec};
             insert into public.organisations(id,name,archived_at) values
               ({comp},'Fictional JSON company',null),
               ({other},'Other fictional JSON company',null),
               ({arch},'Archived fictional JSON company',now());
             insert into public.client_organisation_memberships(user_id,organisation_id)
               values ({cont},{comp});
             insert into public.topics(id,kind,label_de,label_en)
               values ({topic},'topic','JSON-Fachthema','JSON subject');
             insert into private.compensation_policy(singleton,version,regular_percent,senior_percent,updated_by)
               values (true,1,55,65,{adm})
               on conflict (singleton) do update set regular_percent=55,senior_percent=65;",
            instr = q(instructor),
            lec = q(&lecturer),
            comp = q(&company),
            other = q(&other_company),
            arch = q(&archived_company),
            cont = q(&contact),
            topic = q(&custom_topic),
            adm = q(&admin),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

        let load = |value: &Value, publish: bool, who: &str, request: &str| {
            let db = Arc::clone(&db);
            let query = format!(
                "import_course_json({},{},{}::jsonb,{publish})",
                q(request),
                q(&company),
                q(&value.to_string()),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &query).await }
        };
        let load_batch = |value: &Value, request: &str| {
            let db = Arc::clone(&db);
            let query = format!(
                "import_course_json_batch_item({},{},{}::jsonb,false,false)",
                q(request),
                q(&company),
                q(&value.to_string()),
            );
            let who = admin.clone();
            async move { rpc(&db, &who, &query).await }
        };

        let mut previous = course_package("12", json!({}));
        previous["course"]["title"] = json!("Fictional removed import");
        let previous_request = random_uuid();
        db.sql(&format!(
            "insert into private.course_json_import_receipts(actor_id,request_id,request_digest,job_id,published)
             values ({},{},extensions.digest(convert_to(jsonb_build_array(
               {}::uuid,false,{}::jsonb)::text,'UTF8'),'sha256'),{},false)",
            q(&admin),
            q(&previous_request),
            q(&company),
            q(&previous.to_string()),
            q(&random_uuid()),
        ))
        .await?;
        assert_err_matches(
            load_batch(&previous, &previous_request).await.unwrap_err(),
            &["PT410: course_json_targets_removed"],
        );
        let different_source = merge_object(
            previous.clone(),
            json!({ "organisation_name": "Different source" }),
        );
        assert_err_matches(
            load_batch(&different_source, &previous_request)
                .await
                .unwrap_err(),
            &["PT409"],
        );
        let recovery_request = random_uuid();
        let recovered = load_batch(&previous, &recovery_request).await?;
        assert!(
            recovered
                .get("job_id")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty()),
            "expected recovered.job_id"
        );
        assert_json_eq(&load_batch(&previous, &recovery_request).await?, &recovered);
        assert_err_matches(
            load_batch(&previous, &random_uuid()).await.unwrap_err(),
            &["PT409: course_json_existing_match"],
        );

        let dump = |job: &str, assignee: bool, who: &str| {
            let db = Arc::clone(&db);
            let query = format!("course_json_export(null,null,{},false,false,{assignee})", q(job));
            let who = who.to_owned();
            async move { rpc(&db, &who, &query).await }
        };
        let state = |job: &str| {
            let db = Arc::clone(&db);
            let stmt = format!("select status from public.jobs where id={}", q(job));
            async move { db.sql(&stmt).await }
        };
        let finance_courses = |from: &str, until: &str| {
            let db = Arc::clone(&db);
            let query = format!(
                "staff_lecturer_finance_assignments({},{},{})",
                q(&lecturer),
                q(from),
                q(until),
            );
            let who = admin.clone();
            async move { rpc(&db, &who, &query).await }
        };

        let draft = load(
            &course_package("01", json!({ "publication": "published" })),
            false,
            &admin,
            &random_uuid(),
        )
        .await?;
        let draft_job_id = str_field(&draft, "job_id")?.to_owned();
        assert_eq!(state(&draft_job_id).await?, "draft");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={}",
                q(&draft_job_id)
            ))
            .await?,
            "0"
        );
        let standalone = dump(&draft_job_id, false, &admin).await?;
        assert_eq!(standalone["offer"]["linked_course"], json!(false));
        assert_eq!(standalone["offer"]["title"], json!("Fictional portable course"));
        assert_eq!(
            standalone["offer"]["description"],
            json!("Shared course description")
        );
        assert_eq!(standalone["offer"]["publication"], json!("draft"));
        assert_eq!(standalone["offer"]["terms"], json!(TERMS));
        let deadline_ts: jiff::Timestamp = str_field(&standalone["offer"], "claim_deadline")?
            .parse()
            .map_err(|e| QaError::new(format!("invalid claim_deadline timestamp: {e}")))?;
        let expected_deadline_ts: jiff::Timestamp = "2063-12-01T09:00:00Z"
            .parse()
            .map_err(|e| QaError::new(format!("invalid expected timestamp: {e}")))?;
        assert_eq!(deadline_ts, expected_deadline_ts);
        assert_err_matches(
            load(
                &course_package("01", json!({ "claim_deadline": "tomorrow" })),
                false,
                &admin,
                &random_uuid(),
            )
            .await
            .unwrap_err(),
            &["course_json_offer_deadline_invalid"],
        );
        assert_json_eq(
            &standalone["offer"]["pricing"],
            &course_package("01", json!({}))["offer"]["pricing"],
        );
        let published = load(&standalone, true, &admin, &random_uuid()).await?;
        let published_job_id = str_field(&published, "job_id")?.to_owned();
        assert_eq!(state(&published_job_id).await?, "published");
        assert_eq!(
            dump(&published_job_id, false, &admin).await?["offer"]["publication"],
            json!("published")
        );

        // The creator of an ordinary legacy net offer may have different finance
        // authority than the administrator transferring it to a new course.
        let linked_net_package = course_package("08", json!({ "linked_course": true }));
        let linked_net = load(&linked_net_package, false, &manager, &random_uuid()).await?;
        let linked_net_job_id = str_field(&linked_net, "job_id")?.to_owned();
        let exported_net = dump(&linked_net_job_id, false, &manager).await?;
        assert_eq!(exported_net["offer"]["linked_course"], json!(true));
        assert_json_eq(
            &exported_net["offer"]["pricing"],
            &linked_net_package["offer"]["pricing"],
        );
        let imported_net = load(&exported_net, false, &admin, &random_uuid()).await?;
        let imported_net_job_id = str_field(&imported_net, "job_id")?.to_owned();
        assert_eq!(state(&imported_net_job_id).await?, "draft");
        assert_json_eq(
            &dump(&imported_net_job_id, false, &admin).await?["offer"]["pricing"],
            &exported_net["offer"]["pricing"],
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.job_commission_offers where job_id={}",
                q(&imported_net_job_id)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.client_course_requests where job_id={}",
                q(&imported_net_job_id)
            ))
            .await?,
            "0"
        );
        let mut net_with_pct = exported_net.clone();
        net_with_pct["offer"]["pricing"]["platform_percent"] = json!(50);
        assert_err_matches(
            load(&net_with_pct, false, &admin, &random_uuid())
                .await
                .unwrap_err(),
            &["22023"],
        );

        // The normal form and its API still require gross pricing for this caller.
        let unpublished = load(
            &without_keys(linked_net_package.clone(), &["offer"]),
            false,
            &admin,
            &random_uuid(),
        )
        .await?;
        let unpublished_run_id = str_field(&unpublished, "course_run_id")?.to_owned();
        let interactive = rpc(
            &db,
            &admin,
            &format!("course_run_job_defaults({})", q(&unpublished_run_id)),
        )
        .await?;
        let net_form = json!({
            "source_revision": interactive["source_revision"],
            "amount": 125,
            "total_amount": 250,
            "currency": CURRENCY,
            "rate_unit": "per_hour",
            "status": "draft",
            "terms": TERMS,
        });
        assert_err_matches(
            rpc(
                &db,
                &admin,
                &format!(
                    "create_course_run_job({},{}::jsonb,null,{})",
                    q(&unpublished_run_id),
                    q(&net_form.to_string()),
                    q(&random_uuid()),
                ),
            )
            .await
            .unwrap_err(),
            &["Use full customer fee for commission offers"],
        );

        let mut long_terms = String::from("Fictional custom terms.");
        while long_terms.len() < 11995 {
            long_terms.push('x');
        }
        long_terms.push_str(" done");
        let paid = course_package(
            "02",
            json!({
                "linked_course": true,
                "title": "Fictional job-specific title",
                "terms": long_terms,
                "topics": [required_topic()],
                "pricing": {
                    "basis": "gross",
                    "amount": 400,
                    "total_amount": 800,
                    "currency": CURRENCY,
                    "rate_unit": "per_hour",
                    "platform_percent": 36.5,
                },
            }),
        );
        let linked_request = random_uuid();
        let linked = load(&paid, false, &admin, &linked_request).await?;
        assert_json_eq(&load(&paid, false, &admin, &linked_request).await?, &linked);
        let linked_job_id = str_field(&linked, "job_id")?.to_owned();
        let linked_run_id = str_field(&linked, "course_run_id")?.to_owned();
        let linked_file = dump(&linked_job_id, false, &admin).await?;
        assert_eq!(linked_file["offer"]["linked_course"], json!(true));
        assert_eq!(linked_file["offer"]["title"], paid["offer"]["title"]);
        assert_eq!(linked_file["offer"]["terms"], paid["offer"]["terms"]);
        assert_json_eq(&linked_file["offer"]["pricing"], &paid["offer"]["pricing"]);
        assert_json_eq(&linked_file["offer"]["topics"], &json!([required_topic()]));
        let course_topics = linked_file["course"]
            .get("topics")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(course_topics, Vec::<Value>::new());
        assert_err_matches(
            dump(&linked_job_id, false, &manager).await.unwrap_err(),
            &["42501"],
        );
        db.sql(&format!(
            "insert into public.course_sessions(course_run_id,starts_at,ends_at)
             values ({},'2064-02-02T09:00:00Z','2064-02-02T11:00:00Z');",
            q(&linked_run_id)
        ))
        .await?;
        assert_err_matches(
            dump(&linked_job_id, false, &admin).await.unwrap_err(),
            &["course_json_offer_split_schedule_unsupported"],
        );

        let staffed = course_package("03", json!({ "assignee": { "display_name": instructor } }));
        assert_err_matches(
            load(&staffed, false, &admin, &random_uuid())
                .await
                .unwrap_err(),
            &["course_json_assignee_publication_required"],
        );
        let staffed_request = random_uuid();
        let assignment = load(&staffed, true, &admin, &staffed_request).await?;
        let assignment_job_id = str_field(&assignment, "job_id")?.to_owned();
        assert_eq!(state(&assignment_job_id).await?, "filled");
        assert_json_eq(
            &load(&staffed, true, &admin, &staffed_request).await?,
            &assignment,
        );
        assert_json_eq(
            &dump(&assignment_job_id, true, &admin).await?["offer"]["assignee"],
            &json!({ "display_name": instructor }),
        );
        assert!(
            dump(&assignment_job_id, false, &admin).await?["offer"]
                .get("assignee")
                .is_none()
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id={} and lecturer_id={} and status='confirmed'",
                q(&assignment_job_id),
                q(&lecturer),
            ))
            .await?,
            "1"
        );
        // Publication with a named lecturer commits a real manual claim, which
        // appears with its agreed original-currency compensation in staff finance.
        let future_finance = finance_courses("2064-03-01", "2064-03-01").await?;
        let future_finance_course = &future_finance["items"][0];
        assert_eq!(future_finance_course["job_id"], json!(assignment_job_id));
        assert_eq!(future_finance_course["title"], staffed["course"]["title"]);
        assert_eq!(
            json!([
                future_finance_course["state"],
                future_finance_course["currency"],
                future_finance_course["confirmed_fee"],
            ]),
            json!(["upcoming", "CHF", "250.00"])
        );
        let verified_job_count = db.sql("select count(*) from public.jobs").await?;
        assert_err_matches(
            load(&staffed, true, &admin, &random_uuid())
                .await
                .unwrap_err(),
            &["course_json_assignee_ineligible"],
        );
        assert_eq!(
            db.sql("select count(*) from public.jobs").await?,
            verified_job_count
        );
        db.sql(&format!(
            "update public.profiles set display_name = {} where id = {}",
            q(instructor),
            q(&duplicate)
        ))
        .await?;
        assert_err_matches(
            load(
                &course_package("04", json!({ "assignee": { "display_name": instructor } })),
                true,
                &admin,
                &random_uuid(),
            )
            .await
            .unwrap_err(),
            &["course_json_assignee_unresolved"],
        );
        assert_eq!(
            db.sql("select count(*) from public.jobs").await?,
            verified_job_count
        );

        let unavailable = course_package(
            "05",
            json!({ "assignee": { "display_name": "Unregistered lecturer" } }),
        );
        assert_err_matches(
            load(&unavailable, true, &admin, &random_uuid())
                .await
                .unwrap_err(),
            &["course_json_assignee_unresolved"],
        );
        assert_eq!(
            db.sql("select count(*) from public.jobs").await?,
            verified_job_count
        );

        let gross_standalone = load(
            &course_package("06", json!({ "pricing": paid["offer"]["pricing"] })),
            false,
            &admin,
            &random_uuid(),
        )
        .await?;
        let gross_standalone_job_id = str_field(&gross_standalone, "job_id")?.to_owned();
        assert_eq!(state(&gross_standalone_job_id).await?, "draft");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={}",
                q(&gross_standalone_job_id)
            ))
            .await?,
            "0"
        );
        let gross_standalone_file = dump(&gross_standalone_job_id, false, &admin).await?;
        assert_eq!(gross_standalone_file["offer"]["linked_course"], json!(false));
        assert_json_eq(
            &gross_standalone_file["offer"]["pricing"],
            &paid["offer"]["pricing"],
        );

        db.sql(&format!(
            "insert into private.company_lecturers(organisation_id,lecturer_id) values({},{})",
            q(&company),
            q(&lecturer)
        ))
        .await?;
        let internal = load(
            &course_package(
                "07",
                json!({ "linked_course": true, "audience": "company", "pricing": Value::Null }),
            ),
            true,
            &admin,
            &random_uuid(),
        )
        .await?;
        let internal_job_id = str_field(&internal, "job_id")?.to_owned();
        assert_eq!(state(&internal_job_id).await?, "published");
        let internal_file = dump(&internal_job_id, false, &admin).await?;
        assert_eq!(internal_file["offer"]["audience"], json!("company"));
        assert!(
            internal_file["offer"]
                .get("pricing")
                .is_none_or(Value::is_null)
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.job_commission_offers where job_id={}",
                q(&internal_job_id)
            ))
            .await?,
            "0"
        );
        // Named internal packages confirm staffing without publishing a priced marketplace offer.
        db.sql(&format!(
            "update public.profiles set display_name = 'Fictional second teacher' where id = {}",
            q(&duplicate)
        ))
        .await?;
        let internal_staffing_package = course_package(
            "08",
            json!({
                "linked_course": true,
                "audience": "company",
                "pricing": Value::Null,
                "assignee": { "display_name": instructor },
            }),
        );
        let internal_staffed =
            load(&internal_staffing_package, true, &admin, &random_uuid()).await?;
        let internal_staffed_job_id = str_field(&internal_staffed, "job_id")?.to_owned();
        assert_eq!(state(&internal_staffed_job_id).await?, "filled");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims claim join public.jobs job on job.id=claim.job_id
                 where claim.job_id={} and claim.lecturer_id={}
                 and claim.status='confirmed' and job.company_internal",
                q(&internal_staffed_job_id),
                q(&lecturer),
            ))
            .await?,
            "1"
        );

        // Recorded staffing has no claim on the marketplace or on billing.
        let mut recorded = course_package(
            "09",
            json!({
                "linked_course": true,
                "audience": "company",
                "publication": "recorded",
                "terms": "Fiktiver bereits organisierter Unterricht. Kalendersatz 45 EUR je Stunde.",
                "assignee": { "display_name": instructor },
            }),
        );
        recorded["offer"] = without_keys(
            recorded["offer"].clone(),
            &["claim_deadline", "requires_contract", "pricing"],
        );
        let future_only = recorded.clone();
        assert_err_matches(
            load(&future_only, true, &admin, &random_uuid())
                .await
                .unwrap_err(),
            &["course_json_recorded_schedule_invalid"],
        );
        recorded["run"]["sessions"] = json!([
            { "starts_at": "2020-09-11T08:00:00Z", "ends_at": "2020-09-11T10:00:00Z" }
        ]);
        assert_err_matches(
            load(&recorded, false, &admin, &random_uuid())
                .await
                .unwrap_err(),
            &["course_json_recorded_terms_invalid"],
        );
        let historical_request = random_uuid();
        let historical = load(&recorded, true, &admin, &historical_request).await?;
        assert_json_eq(
            &load(&recorded, true, &admin, &historical_request).await?,
            &historical,
        );
        let historical_job_id = str_field(&historical, "job_id")?.to_owned();
        let historical_run_id = str_field(&historical, "course_run_id")?.to_owned();
        assert_eq!(state(&historical_job_id).await?, "filled");
        assert_eq!(
            db.sql(&format!(
                "select published from public.course_runs where id={}",
                q(&historical_run_id)
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims claim join public.assignment_sessions slot on claim.id=slot.claim_id
                 where claim.job_id={} and claim.lecturer_id={} and claim.status='confirmed'
                 and claim.total_amount=0 and slot.starts_at='2020-09-11T08:00:00Z'",
                q(&historical_job_id),
                q(&lecturer),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.job_commission_offers where job_id={}",
                q(&historical_job_id)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.notifications where resource_id={}",
                q(&historical_job_id)
            ))
            .await?,
            "0"
        );
        let historical_finance = finance_courses("2020-09-11", "2020-09-11").await?;
        let historical_finance_course = &historical_finance["items"][0];
        assert_eq!(historical_finance_course["job_id"], json!(historical_job_id));
        assert_eq!(historical_finance_course["title"], recorded["course"]["title"]);
        assert_eq!(
            json!([
                historical_finance_course["state"],
                historical_finance_course["company_internal"],
                historical_finance_course["confirmed_fee"],
            ]),
            json!(["completed", true, "0.00"])
        );
        assert_json_eq(
            &historical_finance["summary"]["currencies"][0]["missing_gross"],
            &json!(0),
        );

        let prices = |entries: Value, who: &str| {
            let db = Arc::clone(&db);
            let query = format!("save_internal_course_prices({}::jsonb)", q(&entries.to_string()));
            let who = who.to_owned();
            async move { rpc(&db, &who, &query).await }
        };
        let customer_price = json!({
            "job_id": historical_job_id,
            "amount": 5250,
            "expected": Value::Null,
        });
        assert_err_matches(
            prices(json!([customer_price]), &lecturer)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_json_eq(&prices(json!([customer_price]), &admin).await?, &json!(1));
        assert_json_eq(&prices(json!([customer_price]), &admin).await?, &json!(0));
        assert_err_matches(
            prices(
                json!([merge_object(customer_price.clone(), json!({ "amount": 5500 }))]),
                &admin,
            )
            .await
            .unwrap_err(),
            &["PT409"],
        );
        let rate = json!({ "mode": "per_teaching_unit", "rate": 2625, "pause": 30 });
        let priced = merge_object(
            customer_price.clone(),
            json!({ "expected": 5250, "calculation": rate }),
        );
        assert_err_matches(
            prices(
                json!([merge_object(priced.clone(), json!({ "amount": 5251 }))]),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        assert_json_eq(&prices(json!([priced]), &admin).await?, &json!(1));
        assert_json_eq(&prices(json!([priced]), &admin).await?, &json!(0));
        assert_json_eq(&prices(json!([customer_price]), &admin).await?, &json!(0));
        assert_json_eq(
            &rpc(&db, &admin, &format!("internal_course_price({})", q(&historical_job_id))).await?
                ["calculation"],
            &rate,
        );
        assert_json_eq(
            &prices(
                json!([merge_object(
                    priced.clone(),
                    json!({ "calculation": merge_object(rate.clone(), json!({ "units": 2 })) })
                )]),
                &admin,
            )
            .await?,
            &json!(1),
        );

        // The historical course runs 10:00–12:00 Berlin time. Breaks arrive
        // out of order and are deducted once, in elapsed local teaching time.
        let breaks = json!([
            { "index": 0, "start": "11:00", "end": "11:15" },
            { "index": 0, "start": "10:30", "end": "10:45" },
        ]);
        let hourly = json!({ "mode": "per_hour", "rate": 3500, "breaks": breaks });
        // An old empty editor must not silently report saving a different basis
        // just because another operator recorded the same total.
        assert_err_matches(
            prices(
                json!([merge_object(customer_price.clone(), json!({ "calculation": hourly }))]),
                &admin,
            )
            .await
            .unwrap_err(),
            &["PT409"],
        );
        assert_json_eq(
            &prices(
                json!([merge_object(priced.clone(), json!({ "calculation": hourly }))]),
                &admin,
            )
            .await?,
            &json!(1),
        );
        assert_json_eq(
            &rpc(&db, &admin, &format!("internal_course_price({})", q(&historical_job_id))).await?
                ["calculation"],
            &hourly,
        );
        assert_err_matches(
            prices(
                json!([merge_object(
                    priced.clone(),
                    json!({ "amount": 5250.01, "calculation": hourly })
                )]),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        let capped = json!({ "mode": "per_teaching_unit", "rate": 5250, "max_units": 1 });
        // The proposed total also matches without any deduction, so these failures
        // must be due to invalid windows or incompatible fields.
        let break0 = &breaks[0];
        let invalid_calculations = [
            json!({ "breaks": [] }),
            json!({ "breaks": [merge_object(break0.clone(), json!({ "index": 1 }))] }),
            json!({ "breaks": [merge_object(break0.clone(), json!({ "start": "09:59" }))] }),
            json!({ "breaks": [merge_object(break0.clone(), json!({ "end": "12:01" }))] }),
            json!({ "breaks": [merge_object(break0.clone(), json!({ "start": "11:15" }))] }),
            json!({ "breaks": [merge_object(break0.clone(), json!({ "start": "10:69" }))] }),
            json!({
                "breaks": [
                    breaks[0].clone(),
                    breaks[1].clone(),
                    { "index": 0, "start": "10:40", "end": "10:50" },
                ]
            }),
            json!({ "breaks": breaks, "pause": 0 }),
            json!({ "breaks": breaks, "units": 2 }),
            json!({ "max_units": 32.01, "units": 1 }),
            json!({ "mode": "per_hour", "rate": 2625 }),
        ];
        for invalid in invalid_calculations {
            assert_err_matches(
                prices(
                    json!([merge_object(
                        priced.clone(),
                        json!({ "calculation": merge_object(capped.clone(), invalid) })
                    )]),
                    &admin,
                )
                .await
                .unwrap_err(),
                &["22023"],
            );
        }
        assert_json_eq(
            &prices(
                json!([merge_object(
                    priced.clone(),
                    json!({ "calculation": merge_object(capped.clone(), json!({ "units": 2 })) })
                )]),
                &admin,
            )
            .await?,
            &json!(1),
        );
        assert_json_eq(
            &prices(
                json!([merge_object(
                    priced.clone(),
                    json!({ "calculation": { "mode": "per_day", "rate": 5250 } })
                )]),
                &admin,
            )
            .await?,
            &json!(1),
        );
        let priced_internal = &finance_courses("2020-09-11", "2020-09-11").await?["items"][0];
        assert_eq!(
            json!([
                priced_internal["confirmed_fee"],
                priced_internal["gross"],
                priced_internal["platform"],
            ]),
            json!(["0.00", "5250.00", "5250.00"])
        );
        let period = rpc(
            &db,
            &admin,
            "finance_forecast('2020-09-01','2020-10-01','confirmed'::text)",
        )
        .await?;
        let err = rpc(
            &db,
            &admin,
            "finance_forecast('2020-09-01','2020-10-01','browser_confirmed'::text)",
        )
        .await
        .expect_err("expected PostgreSQL to reject reader-only browser_confirmed projection");
        assert_err_matches(err, &["22023"]);
        let preview_months: Vec<Value> = period["months"]
            .as_array()
            .ok_or_else(|| QaError::new("expected period.months array"))?
            .iter()
            .map(|m| {
                json!([
                    m["accepted_gross_known"],
                    m["accepted_lecturer_cost"],
                    m["accepted_margin_known"],
                ])
            })
            .collect();
        assert_json_eq(&Value::Array(preview_months), &json!([[5250, 0, 5250]]));
        let period_months: Vec<Value> = period["months"]
            .as_array()
            .ok_or_else(|| QaError::new("expected period.months array"))?
            .iter()
            .map(|month| {
                json!([
                    month["accepted_lecturer_cost"],
                    month["accepted_gross_known"],
                    month["accepted_margin_known"],
                    month["confirmed_count"],
                    month["internal_count"],
                    month["unpriced_internal_count"],
                ])
            })
            .collect();
        assert_json_eq(
            &Value::Array(period_months),
            &json!([[0, 5250, 5250, 1, 1, 0]]),
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.invoice_items item join public.job_claims claim on claim.id=item.claim_id
                 where claim.job_id={}",
                q(&historical_job_id)
            ))
            .await?,
            "0"
        );
        let historical_export = dump(&historical_job_id, true, &admin).await?["offer"].clone();
        assert_eq!(historical_export["publication"], json!("recorded"));
        assert_eq!(
            historical_export["assignee"]["display_name"],
            json!(instructor)
        );
        assert!(historical_export.get("pricing").is_none());
        assert!(
            dump(&historical_job_id, false, &admin).await?["offer"]
                .get("assignee")
                .is_none()
        );

        let mut ongoing = recorded.clone();
        // The lecturer has a valid agreement for this company but has not selected the offer topic.
        ongoing["offer"]["topics"] = json!([required_topic()]);
        let mut ongoing_sessions = vec![json!({
            "starts_at": "2020-09-12T08:00:00Z",
            "ends_at": "2020-09-12T10:00:00Z",
        })];
        if let Some(future_sessions) = future_only["run"]["sessions"].as_array() {
            ongoing_sessions.extend(future_sessions.iter().cloned());
        }
        ongoing["run"]["sessions"] = Value::Array(ongoing_sessions);
        let in_progress = load(&ongoing, true, &admin, &random_uuid()).await?;
        let in_progress_job_id = str_field(&in_progress, "job_id")?.to_owned();
        assert_eq!(state(&in_progress_job_id).await?, "filled");
        let ongoing_finance_course =
            &finance_courses("2064-09-01", "2064-09-01").await?["items"][0];
        assert_eq!(ongoing_finance_course["job_id"], json!(in_progress_job_id));
        assert_eq!(
            json!([
                ongoing_finance_course["state"],
                ongoing_finance_course["fee_in_period"],
            ]),
            json!(["in_progress", false])
        );
        assert_eq!(
            db.sql(&format!(
                "select private.job_subject_matches({},{})",
                q(&in_progress_job_id),
                q(&lecturer)
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_sessions where job_id={}",
                q(&in_progress_job_id)
            ))
            .await?,
            "2"
        );

        let mut block = recorded.clone();
        block["run"]["sessions"] = json!([
            { "starts_at": "2019-10-24T08:00:00Z", "ends_at": "2019-10-24T09:30:00Z" },
            { "starts_at": "2019-10-24T11:00:00Z", "ends_at": "2019-10-24T12:30:00Z" },
            { "starts_at": "2019-10-25T08:00:00Z", "ends_at": "2019-10-25T08:45:00Z" },
        ]);
        let split_day = load(&block, true, &admin, &random_uuid()).await?;
        let split_day_job_id = str_field(&split_day, "job_id")?.to_owned();
        let split_price = json!({
            "job_id": split_day_job_id,
            "amount": 140,
            "expected": Value::Null,
            "calculation": {
                "mode": "per_teaching_unit",
                "rate": 40,
                "max_units": 2.5,
                "breaks": [{ "index": 1, "start": "13:15", "end": "14:00" }],
            },
        });
        // (2 + 1) capped at 2.5, plus 1 UE on the following day.
        assert_err_matches(
            prices(
                json!([merge_object(split_price.clone(), json!({ "amount": 160 }))]),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        assert_json_eq(&prices(json!([split_price]), &admin).await?, &json!(1));
        block["run"]["sessions"] = json!([
            { "starts_at": "2019-10-26T23:00:00Z", "ends_at": "2019-10-27T03:00:00Z" }
        ]);
        let fold = load(&block, true, &admin, &random_uuid()).await?;
        let fold_job_id = str_field(&fold, "job_id")?.to_owned();
        assert_err_matches(
            prices(
                json!([{
                    "job_id": fold_job_id,
                    "amount": 5250,
                    "expected": Value::Null,
                    "calculation": merge_object(
                        capped.clone(),
                        json!({ "breaks": [{ "index": 0, "start": "02:10", "end": "02:15" }] })
                    ),
                }]),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );

        block["run"]["sessions"] = json!([
            { "starts_at": "2019-10-28T21:00:00Z", "ends_at": "2019-10-28T23:00:00Z" }
        ]);
        let midnight = load(&block, true, &admin, &random_uuid()).await?;
        let midnight_job_id = str_field(&midnight, "job_id")?.to_owned();
        assert_json_eq(
            &prices(
                json!([merge_object(
                    customer_price.clone(),
                    json!({ "job_id": midnight_job_id, "calculation": capped })
                )]),
                &admin,
            )
            .await?,
            &json!(1),
        );
        block["run"]["sessions"] = json!([
            { "starts_at": "2019-10-29T21:00:00Z", "ends_at": "2019-10-30T00:00:00Z" }
        ]);
        let overnight = load(&block, true, &admin, &random_uuid()).await?;
        let overnight_job_id = str_field(&overnight, "job_id")?.to_owned();
        assert_err_matches(
            prices(
                json!([merge_object(
                    customer_price.clone(),
                    json!({ "job_id": overnight_job_id, "calculation": capped })
                )]),
                &admin,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );

        // An explicit account distinguishes two active lecturers with the same name.
        takeover_lecturer_fixtures(&db, &[&duplicate], true).await?;
        db.sql(&format!(
            "update public.profiles set display_name={} where id={}",
            q(instructor),
            q(&duplicate)
        ))
        .await?;
        let mut account_package = internal_staffing_package.clone();
        account_package["run"]["sessions"] = json!([
            { "starts_at": "2064-12-10T09:00:00Z", "ends_at": "2064-12-10T11:00:00Z" }
        ]);
        let account_batch = |value: &Value, who: &str, request: &str, destination: &str| {
            let db = Arc::clone(&db);
            let query = format!(
                "import_course_json_batch_item({},{},{}::jsonb,true,false)",
                q(request),
                q(destination),
                q(&value.to_string()),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &query).await }
        };
        let before_account_choices = db.sql("select count(*) from public.jobs").await?;
        assert_err_matches(
            account_batch(&account_package, &admin, &random_uuid(), &company)
                .await
                .unwrap_err(),
            &["course_json_assignee_unresolved"],
        );
        assert_err_matches(
            account_batch(
                &with_account(&account_package, &lecturer, "Fictional former display name"),
                &admin,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["course_json_assignee_unresolved"],
        );
        assert_err_matches(
            account_batch(
                &with_account(&account_package, "invalid UUID", instructor),
                &admin,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            account_batch(
                &with_account(&account_package, &lecturer, instructor),
                &lecturer,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["42501"],
        );
        assert_eq!(
            db.sql("select count(*) from public.jobs").await?,
            before_account_choices
        );
        let account_request = random_uuid();
        let named_account = with_account(&account_package, &lecturer, instructor);
        let account_receipt =
            account_batch(&named_account, &admin, &account_request, &company).await?;
        assert_json_eq(
            &account_batch(&named_account, &admin, &account_request, &company).await?,
            &account_receipt,
        );
        assert_err_matches(
            account_batch(
                &with_account(&account_package, &duplicate, instructor),
                &admin,
                &account_request,
                &company,
            )
            .await
            .unwrap_err(),
            &["PT409"],
        );
        let account_receipt_job_id = str_field(&account_receipt, "job_id")?.to_owned();
        assert_eq!(state(&account_receipt_job_id).await?, "filled");
        assert_eq!(
            db.sql(&format!(
                "select lecturer_id from public.job_claims where job_id={} and status='confirmed'",
                q(&account_receipt_job_id)
            ))
            .await?,
            lecturer
        );
        assert_json_eq(
            &dump(&account_receipt_job_id, true, &admin).await?["offer"]["assignee"],
            &json!({ "display_name": instructor }),
        );
        let direct_company = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values ({},'Fictional direct staffing company')",
            q(&direct_company)
        ))
        .await?;
        let direct = account_batch(
            &with_account(&account_package, &duplicate, instructor),
            &admin,
            &random_uuid(),
            &direct_company,
        )
        .await?;
        let direct_job_id = str_field(&direct, "job_id")?.to_owned();
        assert_eq!(state(&direct_job_id).await?, "filled");
        assert_eq!(
            db.sql(&format!(
                "select lecturer_id from public.job_claims where job_id={} and status='confirmed'",
                q(&direct_job_id)
            ))
            .await?,
            duplicate
        );
        let mut past_direct = recorded.clone();
        past_direct["run"]["sessions"] = json!([
            { "starts_at": "2020-09-10T08:00:00Z", "ends_at": "2020-09-10T10:00:00Z" }
        ]);
        let direct_recorded = account_batch(
            &with_account(&past_direct, &duplicate, instructor),
            &admin,
            &random_uuid(),
            &direct_company,
        )
        .await?;
        let direct_recorded_job_id = str_field(&direct_recorded, "job_id")?.to_owned();
        assert_eq!(
            db.sql(&format!(
                "select lecturer_id from public.job_claims where job_id={} and status='confirmed'",
                q(&direct_recorded_job_id)
            ))
            .await?,
            duplicate
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_lecturers where organisation_id={}",
                q(&direct_company)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql("select count(*) from private.course_json_staffing_context")
                .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select private.job_lecturer_blocked({},{})",
                q(&direct_job_id),
                q(&lecturer)
            ))
            .await?,
            "t"
        );
        db.sql(&format!(
            "insert into private.company_lecturer_blocks(organisation_id,lecturer_id,blocked,version)
             values ({},{},true,1)",
            q(&direct_company),
            q(&duplicate)
        ))
        .await?;
        let mut blocked_direct = account_package.clone();
        blocked_direct["run"]["sessions"] = json!([
            { "starts_at": "2064-12-11T09:00:00Z", "ends_at": "2064-12-11T11:00:00Z" }
        ]);
        assert_err_matches(
            account_batch(
                &with_account(&blocked_direct, &duplicate, instructor),
                &admin,
                &random_uuid(),
                &direct_company,
            )
            .await
            .unwrap_err(),
            &["course_json_assignee_ineligible"],
        );
        assert_eq!(
            db.sql("select count(*) from private.course_json_staffing_context")
                .await?,
            "0"
        );

        // An independent lecturer can be selected explicitly for a priced offer even
        // when another active teacher has the same name. The commercial allocation
        // still owns the live agreement, calendar, exact fee and ledger checks.
        let marketplace = course_package(
            "12",
            json!({
                "title": "Fictional marketplace lecturer assignment",
                "pricing": paid["offer"]["pricing"],
            }),
        );
        let priced_account = with_account(&marketplace, &duplicate, instructor);
        let picker = |who: &str, ids: &[&str], search: &str, limit: i64| {
            let db = Arc::clone(&db);
            let query = format!(
                "course_json_marketplace_lecturer_candidates({},{},{limit})",
                uuid_array_sql(ids),
                q(search),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &query).await }
        };
        let mut sorted_ids = [lecturer.clone(), duplicate.clone()];
        sorted_ids.sort();
        let both_accounts = Value::Array(
            sorted_ids
                .iter()
                .map(|id| json!({ "id": id, "display_name": instructor }))
                .collect(),
        );
        assert_json_eq(
            &picker(&admin, &[&company], "  fIcTiOnAl JSON Instructor  ", 30).await?,
            &both_accounts,
        );
        let first_account = json!([both_accounts[0].clone()]);
        assert_json_eq(
            &picker(&manager, &[&company], instructor, 1).await?,
            &first_account,
        );
        assert_err_matches(
            db.actor(
                &admin,
                &format!(
                    "set local request.method='GET';\n    select public.course_json_marketplace_lecturer_candidates(p_search=>{})",
                    q(instructor)
                ),
            )
            .await
            .unwrap_err(),
            &["PT405"],
        );
        assert_err_matches(
            picker(&contact, &[&company], "  fIcTiOnAl JSON Instructor  ", 30)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            picker(&lecturer, &[&company], "  fIcTiOnAl JSON Instructor  ", 30)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            picker(
                &admin,
                &[&archived_company],
                "  fIcTiOnAl JSON Instructor  ",
                30,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            picker(&admin, &[&company], &"%".repeat(121), 30)
                .await
                .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            picker(&admin, &[&company], "", 51).await.unwrap_err(),
            &["22023"],
        );
        assert_json_eq(&picker(&admin, &[&company], "%", 30).await?, &json!([]));
        db.sql(&format!(
            "insert into private.company_lecturer_blocks(organisation_id,lecturer_id,blocked,version)
             values ({},{},true,1), ({},{},true,1)",
            q(&other_company),
            q(&duplicate),
            q(&company),
            q(&duplicate),
        ))
        .await?;
        let only_lecturer = json!([{ "id": lecturer, "display_name": instructor }]);
        assert_json_eq(
            &picker(
                &manager,
                &[&company, &other_company],
                "  fIcTiOnAl JSON Instructor  ",
                30,
            )
            .await?,
            &only_lecturer,
        );
        assert_json_eq(
            &picker(&admin, &[], "  fIcTiOnAl JSON Instructor  ", 30).await?,
            &both_accounts,
        );
        let before_priced_account = db.sql("select count(*) from public.jobs").await?;
        assert_err_matches(
            account_batch(&priced_account, &admin, &random_uuid(), &company)
                .await
                .unwrap_err(),
            &["course_json_assignee_ineligible"],
        );
        let blocked_net_account = with_account(&course_package("12", json!({})), &duplicate, instructor);
        assert_err_matches(
            account_batch(&blocked_net_account, &admin, &random_uuid(), &company)
                .await
                .unwrap_err(),
            &["course_json_assignee_ineligible"],
        );
        assert_err_matches(
            account_batch(&priced_account, &contact, &random_uuid(), &company)
                .await
                .unwrap_err(),
            &["42501"],
        );
        let company_request = with_account(
            &course_package(
                "12",
                json!({
                    "pricing": {
                        "basis": "gross",
                        "amount": 400,
                        "total_amount": 800,
                        "currency": CURRENCY,
                        "rate_unit": "per_hour",
                    },
                }),
            ),
            &duplicate,
            instructor,
        );
        assert_err_matches(
            rpc(
                &db,
                &contact,
                &format!(
                    "company_import_course_json({},{},{}::jsonb)",
                    q(&random_uuid()),
                    q(&company),
                    q(&company_request.to_string()),
                ),
            )
            .await
            .unwrap_err(),
            &["PT403"],
        );
        takeover_company_fixture(&db, &admin, &company).await?;
        assert_err_matches(
            rpc(
                &db,
                &contact,
                &format!(
                    "company_import_course_json({},{},{}::jsonb)",
                    q(&random_uuid()),
                    q(&company),
                    q(&company_request.to_string()),
                ),
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        assert_eq!(
            db.sql("select count(*) from public.jobs").await?,
            before_priced_account
        );
        db.sql(&format!(
            "update private.company_lecturer_blocks set blocked=false,version=2
             where organisation_id={} and lecturer_id={};",
            q(&company),
            q(&duplicate)
        ))
        .await?;
        assert_json_eq(
            &picker(&manager, &[&company], "  fIcTiOnAl JSON Instructor  ", 30).await?,
            &both_accounts,
        );
        assert_json_eq(
            &picker(
                &manager,
                &[&company, &other_company],
                "  fIcTiOnAl JSON Instructor  ",
                30,
            )
            .await?,
            &only_lecturer,
        );
        assert_err_matches(
            account_batch(
                &with_account(&marketplace, &duplicate, "Former name"),
                &admin,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["course_json_assignee_unresolved"],
        );
        let missing_account_id = merge_object(
            marketplace.clone(),
            json!({
                "offer": merge_object(
                    marketplace["offer"].clone(),
                    json!({ "assignee": { "display_name": instructor } })
                )
            }),
        );
        assert_err_matches(
            account_batch(&missing_account_id, &admin, &random_uuid(), &company)
                .await
                .unwrap_err(),
            &["course_json_assignee_unresolved"],
        );
        let priced_request = random_uuid();
        let priced_receipt =
            account_batch(&priced_account, &admin, &priced_request, &company).await?;
        assert_json_eq(
            &account_batch(&priced_account, &admin, &priced_request, &company).await?,
            &priced_receipt,
        );
        let priced_receipt_job_id = str_field(&priced_receipt, "job_id")?.to_owned();
        assert_eq!(state(&priced_receipt_job_id).await?, "filled");
        let ledger_row = db
            .sql_json(&format!(
                "select jsonb_build_array(
                   claim.lecturer_id, claim.total_amount, ledger.gross_total_amount, ledger.platform_total_amount,
                   ledger.lecturer_net_total_amount, ledger.currency, claim.contract_id is not null)
                 from public.job_claims claim join private.claim_revenue_ledger ledger on ledger.claim_id=claim.id
                 where claim.job_id={} and claim.status='confirmed'",
                q(&priced_receipt_job_id)
            ))
            .await?;
        assert_json_eq(
            &ledger_row,
            &json!([duplicate, 508, 800, 292, 508, CURRENCY, true]),
        );
        let mut unassigned_marketplace = marketplace.clone();
        unassigned_marketplace["offer"]["title"] =
            json!("Fictional unassigned marketplace offer");
        let public_receipt =
            account_batch(&unassigned_marketplace, &admin, &random_uuid(), &company).await?;
        let public_receipt_job_id = str_field(&public_receipt, "job_id")?.to_owned();
        assert_eq!(state(&public_receipt_job_id).await?, "published");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id={}",
                q(&public_receipt_job_id)
            ))
            .await?,
            "0"
        );

        // Recorded blocks keep their original staffing-only behavior with an ID.
        let mut historical_account = with_account(&recorded, &lecturer, instructor);
        historical_account["run"]["sessions"] = json!([
            { "starts_at": "2020-09-13T08:00:00Z", "ends_at": "2020-09-13T10:00:00Z" }
        ]);
        let historical_account_receipt =
            account_batch(&historical_account, &admin, &random_uuid(), &company).await?;
        let historical_account_job_id = str_field(&historical_account_receipt, "job_id")?.to_owned();
        assert_eq!(state(&historical_account_job_id).await?, "filled");
        assert_eq!(
            db.sql(&format!(
                "select lecturer_id from public.job_claims where job_id={} and status='confirmed'",
                q(&historical_account_job_id)
            ))
            .await?,
            lecturer
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.job_commission_offers where job_id={}",
                q(&historical_account_job_id)
            ))
            .await?,
            "0"
        );

        // The internal order is a single staffing and revenue transaction. A
        // customer price must never become the lecturer's claim or an invoice.
        let mut upcoming = historical_account.clone();
        upcoming["offer"]["publication"] = json!("published");
        upcoming["run"]["sessions"] = json!([
            { "starts_at": "2064-12-15T08:00:00Z", "ends_at": "2064-12-15T10:00:00Z" }
        ]);
        let priced_upcoming = priced_internal_package(&upcoming, json!(5500));
        let before_prices = db.sql("select count(*) from public.jobs").await?;
        for invalid in [json!(0), json!(-1), json!(0.001), json!(1000001), json!("5500")] {
            assert_err_matches(
                account_batch(
                    &priced_internal_package(&upcoming, invalid),
                    &admin,
                    &random_uuid(),
                    &company,
                )
                .await
                .unwrap_err(),
                &["22023"],
            );
        }
        assert_err_matches(
            account_batch(
                &priced_internal_package(&priced_account, json!(5500)),
                &admin,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            account_batch(&priced_upcoming, &lecturer, &random_uuid(), &company)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_eq!(
            db.sql("select count(*) from public.jobs").await?,
            before_prices
        );

        let mut prior = historical_account.clone();
        prior["run"]["sessions"] = json!([
            { "starts_at": "2020-07-14T08:00:00Z", "ends_at": "2020-07-14T10:00:00Z" }
        ]);
        for (payload, amount) in [
            (priced_internal_package(&prior, json!(9460)), 9460_i64),
            (priced_upcoming.clone(), 5500_i64),
        ] {
            let request = random_uuid();
            let receipt = account_batch(&payload, &admin, &request, &company).await?;
            let receipt_job_id = str_field(&receipt, "job_id")?.to_owned();
            assert_eq!(state(&receipt_job_id).await?, "filled");
            assert_json_eq(
                &account_batch(&payload, &admin, &request, &company).await?,
                &receipt,
            );
            assert_err_matches(
                account_batch(
                    &priced_internal_package(&payload, json!(amount + 1)),
                    &admin,
                    &request,
                    &company,
                )
                .await
                .unwrap_err(),
                &["PT409"],
            );
            let day = &str_field(&payload["run"]["sessions"][0], "starts_at")?[..10];
            let items = finance_courses(day, day).await?["items"]
                .as_array()
                .cloned()
                .ok_or_else(|| QaError::new("expected items array"))?;
            let rows: Vec<Value> = items
                .iter()
                .map(|row| {
                    json!([
                        row["job_id"],
                        row["confirmed_fee"],
                        row["gross"],
                        row["platform"],
                    ])
                })
                .collect();
            let amount_str = format!("{amount}.00");
            assert_eq!(
                Value::Array(rows),
                json!([[receipt_job_id, "0.00", amount_str, amount_str]])
            );
            assert_json_eq(
                &rpc(&db, &admin, &format!("internal_course_price({})", q(&receipt_job_id))).await?,
                &json!({ "currency": "EUR", "amount": amount, "calculation": Value::Null }),
            );
            assert_err_matches(
                rpc(
                    &db,
                    &lecturer,
                    &format!("internal_course_price({})", q(&receipt_job_id)),
                )
                .await
                .unwrap_err(),
                &["42501"],
            );
            assert_json_eq(
                &dump(&receipt_job_id, true, &admin).await?["offer"]["internal_customer_price"],
                &json!(amount),
            );
        }

        // A package uploaded again after a legacy import must attach the missing
        // price only to the same account, never duplicate the course or reprice it.
        let backfill = priced_internal_package(&historical_account, json!(3500));
        let before_backfill = db.sql("select count(*) from public.jobs").await?;
        assert_err_matches(
            account_batch(
                &with_account(&backfill, &duplicate, instructor),
                &admin,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["PT409"],
        );
        assert_eq!(
            rpc(
                &db,
                &admin,
                &format!("internal_course_price({})", q(&historical_account_job_id)),
            )
            .await?["amount"],
            Value::Null
        );
        let repaired = account_batch(&backfill, &admin, &random_uuid(), &company).await?;
        let repaired_job_id = str_field(&repaired, "job_id")?.to_owned();
        assert_eq!(repaired["job_id"], historical_account_receipt["job_id"]);
        assert_eq!(
            repaired["course_run_id"],
            historical_account_receipt["course_run_id"]
        );
        assert_err_matches(
            account_batch(
                &priced_internal_package(&backfill, json!(3800)),
                &admin,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["PT409"],
        );
        assert_json_eq(
            &rpc(&db, &admin, &format!("internal_course_price({})", q(&repaired_job_id))).await?
                ["amount"],
            &json!(3500),
        );
        assert_eq!(
            db.sql("select count(*) from public.jobs").await?,
            before_backfill
        );
        println!("PASS Internal course import, confirmed revenue, zero personal fee and exact-account price recovery");

        // Parallel delivery is an explicit new command. Repeating that command
        // returns its receipt. A different lecturer can use the same time slot.
        let second = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email_confirmed_at) values ({},now());
             insert into public.user_roles(user_id,role) values({},'lecturer');
             update public.profiles set display_name='Second lecturer' where id={}",
            q(&second),
            q(&second),
            q(&second),
        ))
        .await?;
        takeover_lecturer_fixtures(&db, &[&second], true).await?;
        let parallel = with_account(&priced_upcoming, &second, "Second lecturer");
        let explicit_copy = |value: &Value, request: &str| {
            let db = Arc::clone(&db);
            let query = format!(
                "import_course_json_batch_item({},{},{}::jsonb,true,true)",
                q(request),
                q(&company),
                q(&value.to_string()),
            );
            let who = admin.clone();
            async move { rpc(&db, &who, &query).await }
        };
        let original = account_batch(&priced_upcoming, &admin, &random_uuid(), &company).await?;
        assert_err_matches(
            account_batch(&parallel, &admin, &random_uuid(), &company)
                .await
                .unwrap_err(),
            &["PT409"],
        );
        let copy_request = random_uuid();
        let copy = explicit_copy(&parallel, &copy_request).await?;
        let copy_job_id = str_field(&copy, "job_id")?.to_owned();
        let original_job_id = str_field(&original, "job_id")?.to_owned();
        assert_ne!(copy["course_run_id"], original["course_run_id"]);
        assert_ne!(copy["job_id"], original["job_id"]);
        assert_json_eq(&explicit_copy(&parallel, &copy_request).await?, &copy);
        assert_err_matches(
            account_batch(&parallel, &admin, &copy_request, &company)
                .await
                .unwrap_err(),
            &["PT409"],
        );
        assert_json_eq(
            &account_batch(&priced_upcoming, &admin, &random_uuid(), &company).await?,
            &original,
        );
        assert_json_eq(
            &account_batch(&parallel, &admin, &random_uuid(), &company).await?,
            &copy,
        );
        assert_json_eq(
            &account_batch(
                &select_job(&parallel, &copy_job_id),
                &admin,
                &random_uuid(),
                &company,
            )
            .await?,
            &copy,
        );
        assert_err_matches(
            account_batch(
                &select_job(&parallel, &original_job_id),
                &admin,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["PT409"],
        );
        assert_err_matches(
            explicit_copy(&select_job(&parallel, &copy_job_id), &random_uuid())
                .await
                .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            explicit_copy(&parallel, &random_uuid()).await.unwrap_err(),
            &["course_json_assignee_ineligible", "23P01"],
        );
        let before_backfill_num: i64 = before_backfill
            .parse()
            .map_err(|e| QaError::new(format!("invalid before_backfill count: {e}")))?;
        let jobs_after_parallel: i64 = db
            .sql("select count(*) from public.jobs")
            .await?
            .parse()
            .map_err(|e| QaError::new(format!("invalid jobs count: {e}")))?;
        assert_eq!(jobs_after_parallel, before_backfill_num + 1);

        let mut vacant = upcoming.clone();
        vacant["run"]["sessions"] = json!([
            { "starts_at": "2064-12-19T08:00:00Z", "ends_at": "2064-12-19T10:00:00Z" }
        ]);
        vacant["offer"] = without_keys(vacant["offer"].clone(), &["assignee"]);
        let open = account_batch(&vacant, &admin, &random_uuid(), &company).await?;
        let open_job_id = str_field(&open, "job_id")?.to_owned();
        let reviewed = with_account(
            &priced_internal_package(&vacant, json!(5500)),
            &lecturer,
            instructor,
        );
        assert_err_matches(
            account_batch(&reviewed, &admin, &random_uuid(), &company)
                .await
                .unwrap_err(),
            &["PT409"],
        );
        assert_err_matches(
            account_batch(
                &select_job(&reviewed, &random_uuid()),
                &admin,
                &random_uuid(),
                &company,
            )
            .await
            .unwrap_err(),
            &["PT409"],
        );
        assert_eq!(state(&open_job_id).await?, "published");
        let staffed_existing = account_batch(
            &select_job(&reviewed, &open_job_id),
            &admin,
            &random_uuid(),
            &company,
        )
        .await?;
        assert_eq!(staffed_existing["job_id"], open["job_id"]);
        assert_eq!(state(&open_job_id).await?, "filled");
        assert_eq!(
            db.sql(&format!(
                "select lecturer_id from public.job_claims where job_id={} and status='confirmed'",
                q(&open_job_id)
            ))
            .await?,
            lecturer
        );
        assert_json_eq(
            &rpc(&db, &admin, &format!("internal_course_price({})", q(&open_job_id))).await?
                ["amount"],
            &json!(5500),
        );
        println!("PASS Reviewed parallel runs, explicit open assignment and safe receipt retries");

        // Both administrative roles can complete a staff batch beyond the customer quota.
        db.sql(&format!(
            "insert into private.client_course_requests(organisation_id, requested_by, client_id, payload)
             select {}, actor_id, gen_random_uuid(), '{{}}'::jsonb
             from unnest(array[{}::uuid,{}::uuid]) actor_ids(actor_id)
             cross join generate_series(1, 20)",
            q(&company),
            q(&admin),
            q(&manager),
        ))
        .await?;
        let publish_batch_offer = |who: &str, month: &str, request: &str| {
            let db = Arc::clone(&db);
            let offer = course_package(month, json!({ "pricing": paid["offer"]["pricing"] }));
            let query = format!(
                "import_course_json_batch_item({},{},{}::jsonb,true,false)",
                q(request),
                q(&company),
                q(&offer.to_string()),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &query).await }
        };
        let batch_request = random_uuid();
        let batch_offer = publish_batch_offer(&admin, "10", &batch_request).await?;
        let batch_offer_job_id = str_field(&batch_offer, "job_id")?.to_owned();
        assert_eq!(state(&batch_offer_job_id).await?, "published");
        let manager_batch_offer = publish_batch_offer(&manager, "11", &random_uuid()).await?;
        let manager_batch_offer_job_id = str_field(&manager_batch_offer, "job_id")?.to_owned();
        assert_eq!(state(&manager_batch_offer_job_id).await?, "published");
        db.sql(&format!(
            "insert into private.client_course_requests(organisation_id, requested_by, client_id, payload)
             select {}, {}, gen_random_uuid(), '{{}}'::jsonb
             from generate_series(1, 120 - (select count(*)::integer from private.client_course_requests where requested_by={}))",
            q(&company),
            q(&admin),
            q(&admin),
        ))
        .await?;
        assert_err_matches(
            publish_batch_offer(&admin, "12", &random_uuid())
                .await
                .unwrap_err(),
            &["54000"],
        );
        assert_json_eq(
            &publish_batch_offer(&admin, "10", &batch_request).await?,
            &batch_offer,
        );

        // The import's roster read does not grant discovery or permission to edit it.
        db.sql("delete from public.role_permissions where role='management' and permission='organisations.manage'")
            .await?;
        let manager_roster =
            rpc(&db, &manager, &format!("company_lecturer_roster({})", q(&company))).await?;
        assert_json_eq(
            &manager_roster["members"],
            &json!([{ "id": lecturer, "display_name": instructor }]),
        );
        assert_eq!(manager_roster["candidates"], json!([]));
        assert_eq!(manager_roster["can_add"], json!(false));
        assert_json_eq(
            &picker(&manager, &[&company], "  fIcTiOnAl JSON Instructor  ", 30).await?,
            &both_accounts,
        );
        assert_err_matches(
            rpc(
                &db,
                &manager,
                &format!("set_company_lecturer({},{},false)", q(&company), q(&duplicate)),
            )
            .await
            .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            rpc(&db, &lecturer, &format!("company_lecturer_roster({})", q(&company)))
                .await
                .unwrap_err(),
            &["42501"],
        );

        // Import review uses one name-and-ID projection for all destinations. Verify
        // it against the two existing selectors using fictional reviewed accounts.
        let roster_picker = |who: &str, roster_ids: &[&str], market_ids: &[&str], search: &str, limit: i64| {
            let db = Arc::clone(&db);
            let query = format!(
                "course_json_lecturer_candidates({},{},{},{limit})",
                uuid_array_sql(roster_ids),
                uuid_array_sql(market_ids),
                q(search),
            );
            let who = who.to_owned();
            async move { rpc(&db, &who, &query).await }
        };
        let former = random_uuid();
        let first_market = random_uuid();
        let literal = random_uuid();
        let extra_users = [&former, &first_market, &literal]
            .iter()
            .map(|id| format!("({}, {}, now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let extra_ids_in = [&former, &first_market, &literal]
            .iter()
            .map(|id| q(id))
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
               {extra_users};
             update public.profiles set display_name = case id
               when {former_q} then 'Former fictional lecturer'
               when {market_q} then 'An independent synthetic lecturer'
               else '  Élias %_ Übung  ' end
               where id in ({extra_ids_in});
             insert into public.user_roles(user_id,role) values
               ({market_q},'lecturer'),({lit_q},'senior_lecturer');
             insert into private.company_lecturers(organisation_id,lecturer_id) values
               ({other_q},{lec_q}),({other_q},{dup_q}),
               ({other_q},{former_q}),({comp_q},{former_q}),
               ({other_q},{lit_q}),({comp_q},{lit_q});",
            former_q = q(&former),
            market_q = q(&first_market),
            lit_q = q(&literal),
            other_q = q(&other_company),
            lec_q = q(&lecturer),
            dup_q = q(&duplicate),
            comp_q = q(&company),
        ))
        .await?;
        let other_roster = rpc(
            &db,
            &manager,
            &format!("company_lecturer_roster({})", q(&other_company)),
        )
        .await?;
        let other_members = other_roster["members"]
            .as_array()
            .ok_or_else(|| QaError::new("expected otherRoster.members array"))?;
        assert!(
            !other_members
                .iter()
                .any(|m| m["id"].as_str() == Some(&former))
        );
        let current_roster =
            rpc(&db, &manager, &format!("company_lecturer_roster({})", q(&company))).await?;
        let current_members = current_roster["members"]
            .as_array()
            .ok_or_else(|| QaError::new("expected currentRoster.members array"))?;
        let other_member_ids: BTreeSet<&str> = other_members
            .iter()
            .filter_map(|m| m["id"].as_str())
            .collect();
        let shared_rows: Vec<Value> = current_members
            .iter()
            .filter(|m| {
                m["id"]
                    .as_str()
                    .is_some_and(|id| other_member_ids.contains(id))
            })
            .cloned()
            .collect();
        let shared_ids: BTreeSet<&str> = shared_rows
            .iter()
            .filter_map(|m| m["id"].as_str())
            .collect();
        let shared_rows_val = Value::Array(shared_rows.clone());

        assert_json_eq(
            &roster_picker(&manager, &[&company, &other_company], &[], "", 30).await?,
            &shared_rows_val,
        );
        assert_json_eq(
            &roster_picker(&manager, &[&other_company, &company, &company], &[], "", 30).await?,
            &shared_rows_val,
        );
        assert_json_eq(
            &roster_picker(&manager, &[&company, &other_company], &[], "", 1).await?,
            &json!(shared_rows[..1]),
        );
        assert_json_eq(
            &roster_picker(&manager, &[&company, &other_company], &[], "  %_ ÜBung  ", 30)
                .await?,
            &json!([{ "id": literal, "display_name": "  Élias %_ Übung  " }]),
        );
        assert_json_eq(
            &roster_picker(&manager, &[&company], &[&other_company], "ÉLIAS %_", 30).await?,
            &json!([{ "id": literal, "display_name": "Élias %_ Übung" }]),
        );
        for limit in [1_i64, 30, 50] {
            let old_market = picker(&manager, &[&other_company], "", limit).await?;
            assert_json_eq(
                &roster_picker(&manager, &[], &[&other_company], "", limit).await?,
                &old_market,
            );
            let old_market_arr = old_market
                .as_array()
                .ok_or_else(|| QaError::new("expected oldMarket array"))?;
            let filtered: Vec<Value> = old_market_arr
                .iter()
                .filter(|row| {
                    row["id"]
                        .as_str()
                        .is_some_and(|id| shared_ids.contains(id))
                })
                .cloned()
                .collect();
            assert_json_eq(
                &roster_picker(
                    &manager,
                    &[&company, &other_company],
                    &[&other_company],
                    "",
                    limit,
                )
                .await?,
                &Value::Array(filtered),
            );
        }
        let empty_company = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values ({},'Fictional empty roster')",
            q(&empty_company)
        ))
        .await?;
        assert_json_eq(
            &roster_picker(
                &manager,
                &[&empty_company, &company],
                &[&other_company],
                "",
                30,
            )
            .await?,
            &json!([]),
        );
        assert_err_matches(
            roster_picker(&contact, &[&company], &[], "", 30)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            roster_picker(&lecturer, &[&company], &[], "", 30)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_json_eq(
            &roster_picker(&admin, &[], &[], instructor, 30).await?,
            &both_accounts,
        );
        assert_err_matches(
            roster_picker(&contact, &[], &[], "", 30)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            roster_picker(&admin, &[&archived_company], &[&other_company], "", 30)
                .await
                .unwrap_err(),
            &["22023"],
        );
        let unknown_org = random_uuid();
        assert_err_matches(
            roster_picker(&admin, &[&company], &[&unknown_org], "", 30)
                .await
                .unwrap_err(),
            &["22023"],
        );
        let too_many_companies = vec![company.as_str(); 121];
        assert_err_matches(
            roster_picker(&admin, &too_many_companies, &[], "", 30)
                .await
                .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            roster_picker(&admin, &[&company], &[], &"x".repeat(121), 30)
                .await
                .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            roster_picker(&admin, &[&company], &[], "", 51)
                .await
                .unwrap_err(),
            &["22023"],
        );
        assert_err_matches(
            db.actor(
                &admin,
                &format!(
                    "set local request.method='GET';\n    select public.course_json_lecturer_candidates({},{})",
                    uuid_array_sql(&[&company]),
                    uuid_array_sql(&[]),
                ),
            )
            .await
            .unwrap_err(),
            &["PT405"],
        );
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.course_json_lecturer_candidates(uuid[],uuid[],text,integer)','EXECUTE')").await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('service_role','public.course_json_lecturer_candidates(uuid[],uuid[],text,integer)','EXECUTE')").await?,
            "f"
        );
        db.sql("delete from public.role_permissions where role='management' and permission='jobs.manage'")
            .await?;
        assert_err_matches(
            picker(&manager, &[&company], "  fIcTiOnAl JSON Instructor  ", 30)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_err_matches(
            roster_picker(&manager, &[&company], &[], "", 30)
                .await
                .unwrap_err(),
            &["42501"],
        );
        assert_eq!(
            db.sql("select has_function_privilege('anon','public.course_json_marketplace_lecturer_candidates(uuid[],text,integer)','EXECUTE')").await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('service_role','public.course_json_marketplace_lecturer_candidates(uuid[],text,integer)','EXECUTE')").await?,
            "f"
        );
        assert_eq!(
            db.sql("select has_function_privilege('authenticated','private.course_json_assignee_id(jsonb,boolean)','EXECUTE')").await?,
            "f"
        );

        println!("Portable offers, private pricing, native publication, company account selection and recorded staffing verified.");
        Ok(())
    })
    .await
    .expect("db_course_json_offers failed");
}

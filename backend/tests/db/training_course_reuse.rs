//! Ported from `scripts/training-course-reuse-db-tests.mjs`.
//! Native course reuse must stay atomic, tenant-scoped and free of live access data.

use serde_json::{Value, json};
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn to_utc_iso_string(raw: &str) -> Result<String, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|e| QaError::new(format!("parse RFC3339 timestamp '{raw}': {e}")))?
        .to_offset(UtcOffset::UTC);
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        dt.year(),
        u8::from(dt.month()),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
        dt.millisecond()
    ))
}

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

fn assert_rejected_any<T: std::fmt::Debug>(res: Result<T, QaError>, patterns: &[&str]) {
    let err = res.expect_err(&format!("expected failure matching one of {patterns:?}"));
    assert!(
        patterns.iter().any(|p| err.matches(p)),
        "expected one of {patterns:?}, got {err}"
    );
}

#[allow(clippy::too_many_arguments)]
async fn call_copy(
    db: &TestDatabase,
    source: &str,
    person: &str,
    action: &str,
    plan: &Value,
    revision: Option<&str>,
    request: Option<&str>,
    zone: &str,
) -> Result<Value, QaError> {
    let rev_sql = match revision {
        Some(r) => q(r),
        None => "null".to_owned(),
    };
    let req_sql = match request {
        Some(r) => q(r),
        None => "null".to_owned(),
    };
    db.actor_json(
        person,
        &format!(
            "set local timezone to {};
      select public.copy_training_course('{source}',{},{},
      {rev_sql},{req_sql})",
            q(zone),
            q(action),
            q(&plan.to_string()),
        ),
    )
    .await
}

#[tokio::test]
async fn db_training_course_reuse() {
    if !qa::require_portal_test_mode("db_training_course_reuse") {
        return;
    }

    with_default_test_database("training_reuse", |db| async move {
        let admin = random_uuid();
        let lecturer = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let contact = random_uuid();
        let foreign_contact = random_uuid();
        let venue = random_uuid();
        let foreign_venue = random_uuid();
        let template = random_uuid();
        let source = random_uuid();
        let session = random_uuid();
        let alternate_session = random_uuid();
        let source_job = random_uuid();

        let delivery_defaults = json!({
            "mode": "hybrid",
            "venue_id": venue,
            "meeting_platform": "meet",
            "meeting_url": "https://example.invalid/private",
            "meeting_id": "existing-id",
            "meeting_access": "old-secret",
            "teaching_instructions": "old-door-code",
        })
        .to_string();
        let override_cfg = json!({
            "mode": "online",
            "venue_id": foreign_venue,
            "meeting_platform": "teams",
            "meeting_url": "https://example.invalid/override",
        })
        .to_string();

        db.sql(&format!(
            "
    insert into auth.users(id) values ('{admin}'),('{lecturer}');
    insert into public.user_roles(user_id,role) values ('{admin}','admin'),('{lecturer}','lecturer');
    insert into public.organisations(id,name) values ('{company}','Fictional first customer'),('{other_company}','Fictional second customer');
    insert into public.organisation_contacts(id,organisation_id,name) values
      ('{contact}','{company}','Fictional contact'),('{foreign_contact}','{other_company}','Foreign contact');
    insert into public.course_templates(id,title,description,owner_organisation_id) values
      ('{template}','Fictional source course','Selected course description','{company}');
    insert into public.course_runs(id,template_id,organisation_id,delivery_type,time_zone,published,venue)
    values ('{source}','{template}','{company}','onsite','Europe/Berlin',true,'https://example.invalid/access?token=old-secret');
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
      ('{session}','{source}','2040-03-14 08:30Z','2040-03-14 11:30Z'),
      ('{alternate_session}','{source}','2040-03-16 11:00Z','2040-03-16 13:00Z');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
    values ('{source_job}','{source}','Fictional source offer','Fictional first customer','onsite','draft',200,200,'EUR','fixed_total','Existing terms');
    insert into private.course_preparation_items(run_id,label,client_visible,done,updated_by)
    values ('{source}','Alternate projection setup',false,true,'{admin}');
    insert into private.course_workspace_settings(run_id,contact_id,version) values ('{source}','{contact}',3);
    insert into private.training_venues(id,organisation_id,details) values
      ('{venue}','{company}','{{\"name\":\"Fictional classroom\",\"city\":\"Berlin\",\"country\":\"DE\",\"time_zone\":\"Europe/Berlin\",\"house_number\":\"1\",\"reception\":\"private-access\"}}'),
      ('{foreign_venue}','{other_company}','{{\"name\":\"Foreign room\",\"city\":\"Berlin\",\"country\":\"DE\",\"time_zone\":\"Europe/Berlin\"}}');
    insert into private.training_course_delivery(course_run_id,defaults,overrides_enabled)
    values ('{source}',{},true);
    insert into private.training_session_delivery(course_session_id,config)
    values ('{alternate_session}',{});
  ",
            q(&delivery_defaults),
            q(&override_cfg),
        ))
        .await?;

        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium('{company}',true,0,'{}')",
                random_uuid()
            ),
        )
        .await?;

        let admin_document = random_uuid();
        let admin_version = random_uuid();
        let admin_share = random_uuid();
        let lecturer_document = random_uuid();
        let lecturer_version = random_uuid();
        let lecturer_share = random_uuid();
        let sha = "a".repeat(64);
        for (owner, document, version, link) in [
            (&admin, &admin_document, &admin_version, &admin_share),
            (
                &lecturer,
                &lecturer_document,
                &lecturer_version,
                &lecturer_share,
            ),
        ] {
            let doc_client_id = random_uuid();
            let ver_client_id = random_uuid();
            db.sql(&format!(
                "
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values ('{document}','{owner}','{owner}','personal','material','Fictional.pdf','application/pdf',10,'clean','{doc_client_id}');
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
        values ('{version}','{document}','{owner}','{ver_client_id}',1,'fictional/{version}.pdf','Fictional.pdf','application/pdf',10,'clean','{sha}');
      update public.documents set current_version_id = '{version}' where id = '{document}';
      insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
        values ('{link}','{source}','{version}','staff','material','{owner}');
    "
            ))
            .await?;
        }

        let options = json!({
            "template": "copy",
            "title": "Independent content copy",
            "schedule": "shift",
            "first_day": "2040-07-10",
            "delivery": true,
            "venue": true,
            "preparation": true,
            "contact": true,
            "materials": true,
        });

        assert_rejected_any(
            call_copy(&db, &source, &lecturer, "preview", &options, None, None, "UTC").await,
            &["insufficient_privilege", "42501"],
        );

        let review =
            call_copy(&db, &source, &admin, "preview", &options, None, None, "UTC").await?;
        assert_eq!(
            call_copy(
                &db,
                &source,
                &admin,
                "preview",
                &options,
                None,
                None,
                "Australia/Brisbane",
            )
            .await?,
            review
        );
        assert_eq!(review["title"], options["title"]);
        assert_eq!(review["preparation_count"], 1);
        assert_eq!(review["structured_delivery"], true);
        assert_eq!(review["contact"], true);
        assert_eq!(review["material_count"], 1);
        assert_eq!(
            to_utc_iso_string(
                review["sessions"][0]["starts_at"]
                    .as_str()
                    .expect("sessions[0].starts_at"),
            )?,
            "2040-07-10T07:30:00.000Z"
        );
        assert_eq!(
            to_utc_iso_string(
                review["sessions"][1]["starts_at"]
                    .as_str()
                    .expect("sessions[1].starts_at"),
            )?,
            "2040-07-12T10:00:00.000Z"
        );

        let preview_text = review.to_string();
        for forbidden in [
            "private-access",
            "old-secret",
            "existing-id",
            "private",
            "Forbidden room",
            "old-door-code",
        ] {
            assert!(
                !preview_text.contains(forbidden),
                "preview leaked {forbidden}: {preview_text}"
            );
        }

        db.sql(&format!(
            "update private.course_preparation_items set label = 'Revised projection setup' where run_id = '{source}'"
        ))
        .await?;
        let request = random_uuid();
        let review_rev = review["revision"].as_str().expect("review.revision");
        assert_rejected(
            call_copy(
                &db,
                &source,
                &admin,
                "save",
                &options,
                Some(review_rev),
                Some(&request),
                "UTC",
            )
            .await,
            "review the new preview",
        );
        assert_eq!(
            db.sql("select count(*) from public.course_runs").await?,
            "1"
        );

        let fresh =
            call_copy(&db, &source, &admin, "preview", &options, None, None, "UTC").await?;
        let fresh_rev = fresh["revision"].as_str().expect("fresh.revision");
        let copied = call_copy(
            &db,
            &source,
            &admin,
            "save",
            &options,
            Some(fresh_rev),
            Some(&request),
            "Europe/Berlin",
        )
        .await?;
        assert_eq!(
            call_copy(
                &db,
                &source,
                &admin,
                "save",
                &options,
                Some(fresh_rev),
                Some(&request),
                "UTC",
            )
            .await?,
            copied
        );
        let mut modified_options = options.clone();
        modified_options["contact"] = json!(false);
        assert_rejected(
            call_copy(
                &db,
                &source,
                &admin,
                "save",
                &modified_options,
                Some(fresh_rev),
                Some(&request),
                "UTC",
            )
            .await,
            "committed values",
        );

        let target = copied["course_run_id"]
            .as_str()
            .expect("copied.course_run_id")
            .to_owned();
        assert_ne!(target, source);
        let run = db
            .sql_json(&format!(
                "select to_jsonb(run) from public.course_runs run where id='{target}'"
            ))
            .await?;
        assert_eq!(run["organisation_id"], company);
        assert_eq!(run["published"], false);
        assert_eq!(run["venue"], "");
        assert_eq!(run["archived_at"], Value::Null);
        assert_eq!(
            db.sql(&format!(
                "select version_id from private.course_resources where run_id = '{target}'"
            ))
            .await?,
            admin_version
        );
        assert_ne!(
            db.sql(&format!(
                "select id from private.course_resources where run_id = '{target}'"
            ))
            .await?,
            admin_share
        );

        let run_template_id = run["template_id"]
            .as_str()
            .expect("run.template_id")
            .to_owned();
        assert_ne!(run_template_id, template);
        assert_eq!(
            db.sql(&format!(
                "select description from public.course_templates where id='{run_template_id}'"
            ))
            .await?,
            "Selected course description"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where course_run_id='{target}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select contact_id from private.course_workspace_settings where run_id='{target}'"
            ))
            .await?,
            contact
        );
        assert_eq!(
            db.sql(&format!(
                "select done::text||':'||label from private.course_preparation_items where run_id='{target}'"
            ))
            .await?,
            "false:Revised projection setup"
        );

        let delivery = db
            .sql_json(&format!(
                "select defaults from private.training_course_delivery where course_run_id='{target}'"
            ))
            .await?;
        assert_eq!(delivery["venue_id"], venue);
        assert_eq!(delivery["venue"]["house_number"], "1");
        assert_eq!(delivery["meeting_platform"], "meet");
        let delivery_text = delivery.to_string();
        for forbidden in [
            "private-access",
            "old-secret",
            "existing-id",
            "meeting_url",
            "meeting_id",
        ] {
            assert!(
                !delivery_text.contains(forbidden),
                "delivery leaked {forbidden}: {delivery_text}"
            );
        }

        let override_row = db
            .sql_json(&format!(
                "select o.config from private.training_session_delivery o
    join public.course_sessions s on s.id=o.course_session_id where s.course_run_id='{target}'"
            ))
            .await?;
        assert_eq!(
            override_row,
            json!({
                "mode": "online",
                "meeting_platform": "teams",
                "venue_id": Value::Null,
                "venue": Value::Null,
            })
        );
        println!(
            "PASS Review, shifted local times, stale source rejection, idempotence, tenant-scoped delivery and stripped credentials"
        );
        println!(
            "PASS Exact own scanned material share reused and unrelated personal material stays on source"
        );

        db.sql(&format!(
            "update private.course_workspace_settings set contact_id='{foreign_contact}' where run_id='{source}'"
        ))
        .await?;
        let mut none = options.clone();
        none["template"] = json!("blank");
        none["title"] = json!("Clear draft");
        none["schedule"] = json!("none");
        none["delivery"] = json!(false);
        none["venue"] = json!(false);

        let blank_review =
            call_copy(&db, &source, &admin, "preview", &none, None, None, "UTC").await?;
        assert_eq!(blank_review["contact"], false);
        let blank_rev = blank_review["revision"]
            .as_str()
            .expect("blank_review.revision");
        let blank_req = random_uuid();
        let blank = call_copy(
            &db,
            &source,
            &admin,
            "save",
            &none,
            Some(blank_rev),
            Some(&blank_req),
            "UTC",
        )
        .await?;
        let blank_id = blank["course_run_id"]
            .as_str()
            .expect("blank.course_run_id");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_sessions where course_run_id='{blank_id}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_workspace_settings where run_id='{blank_id}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select description from public.course_templates t join public.course_runs r on t.id = r.template_id where r.id='{blank_id}'"
            ))
            .await?,
            ""
        );
        println!("PASS Blank course copy excludes sessions and unrelated customer contacts");

        // Match the selected receipts after the second copy so an overly broad
        // predicate cannot pass, regardless of how the deletion scope is serialized.
        let receipt_selector = db
            .sql(&format!(
                "select private.deletion_selector(private.deletion_scope('course_run','{target}'),
    'private.training_course_copy_requests')"
            ))
            .await?;
        let receipts = db
            .sql_json(&format!(
                "select coalesce(jsonb_agg(jsonb_build_array(x.actor_id,x.request_id,x.target_run_id)), '[]'::jsonb)
      from private.training_course_copy_requests x where {receipt_selector}"
            ))
            .await?;
        assert_eq!(receipts, json!([[admin, request, target]]));
        println!("PASS Course deletion selects only the exact copy receipt");

        assert_eq!(
            db.sql(
                "select private.training_copy_session_instant(timestamp '2040-01-01 02:45','Europe/Berlin') at time zone 'UTC'",
            )
            .await?,
            "2040-01-01 01:45:00"
        );
        assert_rejected(
            db.sql(
                "select private.training_copy_session_instant(
    (date '2040-03-31' - extract(dow from date '2040-03-31')::integer) + time '02:45','Europe/Berlin')",
            )
            .await,
            "missing or ambiguous",
        );
        assert_rejected(
            db.sql(
                "select private.training_copy_session_instant(
    (date '2040-10-31' - extract(dow from date '2040-10-31')::integer) + time '02:45','Europe/Berlin')",
            )
            .await,
            "missing or ambiguous",
        );
        println!("PASS DST folds and gaps reject from server-side shifted scheduling");

        let management = random_uuid();
        db.sql(&format!(
            "
    insert into auth.users(id) values ('{management}');
    insert into public.user_roles(user_id,role) values ('{management}','management');
    insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
      select '{source_job}',id,starts_at,ends_at from public.course_sessions where course_run_id = '{source}';
    insert into private.job_matching_requirements(job_id,qualification_topics,teaching_languages)
      values ('{source_job}','{{}}',array['de']);
  "
        ))
        .await?;
        db.actor(
            &admin,
            &format!("select public.set_job_commission('{source_job}',200,200,20)"),
        )
        .await?;
        let original_price = db
            .actor_json(
                &admin,
                &format!("select public.training_offer_compensation('{source_job}','read')"),
            )
            .await?;
        let orig_terms_version = original_price["terms_version"]
            .as_i64()
            .expect("original_price.terms_version");
        let template_price = json!({
            "configuration": {
                "unit_minutes": 60,
                "components": [
                    {
                        "kind": "travel",
                        "label": "",
                        "basis": "fixed_total",
                        "treatment": "pass_through",
                        "customer_rate": "45.00",
                        "reason": "",
                    },
                ],
            },
            "unpaid_breaks": {},
        });
        db.actor(
            &admin,
            &format!(
                "select public.training_offer_compensation('{source_job}','save',{orig_terms_version},
    {})",
                q(&template_price.to_string()),
            ),
        )
        .await?;

        let finance_options =
            call_copy(&db, &source, &admin, "options", &json!({}), None, None, "UTC").await?;
        assert_eq!(
            finance_options,
            json!([
                { "id": source_job, "title": "Fictional source offer", "currency": "EUR" }
            ])
        );
        assert_eq!(
            call_copy(
                &db,
                &source,
                &management,
                "options",
                &json!({}),
                None,
                None,
                "UTC"
            )
            .await?,
            json!([])
        );

        let mut offer_plan = options.clone();
        offer_plan["offer_id"] = json!(source_job);
        offer_plan["offer_requirements"] = json!(true);
        assert_rejected_any(
            call_copy(
                &db,
                &source,
                &management,
                "preview",
                &offer_plan,
                None,
                None,
                "UTC",
            )
            .await,
            &["insufficient_privilege", "42501"],
        );
        let offer_review = call_copy(
            &db,
            &source,
            &admin,
            "preview",
            &offer_plan,
            None,
            None,
            "UTC",
        )
        .await?;
        assert_eq!(offer_review["offer"]["base_total"].as_f64(), Some(200.0));
        let offer_rev = offer_review["revision"]
            .as_str()
            .expect("offer_review.revision");
        let offer_req = random_uuid();
        let copied_offer_run = call_copy(
            &db,
            &source,
            &admin,
            "save",
            &offer_plan,
            Some(offer_rev),
            Some(&offer_req),
            "UTC",
        )
        .await?;
        let copied_offer_run_id = copied_offer_run["course_run_id"]
            .as_str()
            .expect("copied_offer_run.course_run_id");

        let with_offer = db
            .sql_json(&format!(
                "select to_jsonb(job) from public.jobs job
    where course_run_id='{copied_offer_run_id}'"
            ))
            .await?;
        let with_offer_id = with_offer["id"].as_str().expect("with_offer.id");
        assert_ne!(with_offer_id, source_job);
        assert_eq!(with_offer["status"], "draft");
        assert_ne!(with_offer["terms"], "Existing terms");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where job_id='{with_offer_id}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select gross_total_amount from private.job_commission_offers where job_id='{with_offer_id}'"
            ))
            .await?,
            "200.00"
        );
        assert_eq!(
            db.sql(&format!(
                "select training_components->'configuration'->'components'->0->>'customer_rate'
    from private.job_commission_offers where job_id='{with_offer_id}'"
            ))
            .await?,
            "45.00"
        );
        assert_eq!(
            db.sql(&format!(
                "select teaching_languages[1] from private.job_matching_requirements where job_id='{with_offer_id}'"
            ))
            .await?,
            "de"
        );
        println!(
            "PASS Optional paid offer draft copies scoped base pricing, compensation and requirements without prior terms or claims"
        );
        Ok(())
    })
    .await
    .expect("db_training_course_reuse failed");
}

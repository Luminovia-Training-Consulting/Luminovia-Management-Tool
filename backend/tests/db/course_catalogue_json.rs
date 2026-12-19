//! Ported from `scripts/course-catalogue-json-db-tests.mjs`.
//! Native catalogue JSON commands preserve reviewed fields and existing domain authority.

use std::sync::Arc;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa::academy::format_utc_millis;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use crate::qa::{QaError, require_portal_test_mode};

fn to_utc_iso_millis(raw: &str) -> Result<String, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .map_err(|e| QaError::new(format!("Invalid RFC3339 timestamp '{raw}': {e}")))?;
    let ms = (dt.unix_timestamp_nanos() / 1_000_000) as i64;
    format_utc_millis(ms)
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching {pattern}, got {err}"
    );
}

#[tokio::test]
async fn db_course_catalogue_json() {
    if !require_portal_test_mode("db_course_catalogue_json") {
        return;
    }

    with_default_test_database("catalogue_json", |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let client = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let session = random_uuid();
        let historic_topic = random_uuid();
        let active_topic = random_uuid();

        db.sql(&format!(
            "
    insert into auth.users(id) values ({}),({}),({}),({});
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'management'),({},'lecturer'),({},'client');
    insert into public.organisations(id,name) values ({},'Fictional JSON company'),({},'Fictional comparison company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});
    insert into public.topics(id,kind,label_de,label_en) values
      ({},'topic','Fiktives Altthema JSON','Fictional historic JSON topic'),
      ({},'topic','Fiktives aktuelles Thema JSON','Fictional active JSON topic');
    insert into public.course_templates(id,title,description,syllabus) values
      ({},'Fictional JSON course','Existing description','Existing syllabus');
    insert into public.course_template_topics(template_id,topic_id) values ({},{});
    update public.topics set archived_at=clock_timestamp() where id={};
    insert into public.course_runs(id,template_id,organisation_id,time_zone,published,venue)
      values ({},{},{},'Australia/Brisbane',false,'Fictional online venue');
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
      ({},{},'2042-06-07 09:00+10','2042-06-07 12:00+10');
  ",
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&client),
            q(&admin),
            q(&manager),
            q(&lecturer),
            q(&client),
            q(&org),
            q(&other_org),
            q(&client),
            q(&org),
            q(&historic_topic),
            q(&active_topic),
            q(&template),
            q(&template),
            q(&historic_topic),
            q(&historic_topic),
            q(&run),
            q(&template),
            q(&org),
            q(&session),
            q(&run),
        ))
        .await?;

        let rpc = |who: &str, name: &str, args: String| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            let name = name.to_owned();
            async move {
                db.actor_json(
                    &who,
                    &format!(
                        "
    set local request.path = {};
    set local request.method = 'POST';
    select public.require_portal_access();
    select public.{name}({args})
  ",
                        q(&format!("/rpc/{name}")),
                    ),
                )
                .await
            }
        };

        let read = |kind: &str, id: &str, who: &str| {
            rpc(
                who,
                "course_catalogue_json_read",
                format!("{},{}", q(kind), q(id)),
            )
        };
        let apply = |current: &Value, patch: Value, request: String, who: &str| {
            let kind = current["kind"].as_str().unwrap_or_default().to_owned();
            let id = current["id"].as_str().unwrap_or_default().to_owned();
            let revision = current["revision"].as_str().unwrap_or_default().to_owned();
            let who = who.to_owned();
            let fut_db = Arc::clone(&db);
            async move {
                let patch_json = serde_json::to_string(&patch)?;
                fut_db
                    .actor_json(
                        &who,
                        &format!(
                            "
    set local request.path = {};
    set local request.method = 'POST';
    select public.require_portal_access();
    select public.course_catalogue_json_apply({},{},{},{}::jsonb,{})
  ",
                            q("/rpc/course_catalogue_json_apply"),
                            q(&kind),
                            q(&id),
                            q(&revision),
                            q(&patch_json),
                            q(&request),
                        ),
                    )
                    .await
            }
        };

        assert_err_matches(read("company", &org, &client).await, "42501");
        assert_err_matches(read("course_template", &template, &lecturer).await, "42501");

        let company = read("company", &org, &manager).await?;
        let request = random_uuid();
        let company_patch = json!({
            "city": "Fictional city",
            "assignment_customer_visibility": { "mode": "scheduled", "lead_hours": 72 },
        });
        let updated_company =
            apply(&company, company_patch.clone(), request.clone(), &manager).await?;
        assert_eq!(
            updated_company["values"]["name"], company["values"]["name"],
            "partial patch retains omitted company values"
        );
        assert_eq!(updated_company["values"]["city"], "Fictional city");
        assert_eq!(
            updated_company["values"]["assignment_customer_visibility"],
            company_patch["assignment_customer_visibility"]
        );
        assert_eq!(
            apply(&company, company_patch, request.clone(), &manager).await?,
            updated_company
        );
        assert_err_matches(
            apply(
                &company,
                json!({ "city": "Different request contents" }),
                request,
                &manager,
            )
            .await,
            "PT409",
        );
        assert_err_matches(
            apply(
                &company,
                json!({ "name": "Stale edit" }),
                random_uuid(),
                &manager,
            )
            .await,
            "PT409",
        );
        assert_err_matches(
            apply(
                &updated_company,
                json!({ "archived": "true" }),
                random_uuid(),
                &manager,
            )
            .await,
            "22023",
        );
        let tz_err = apply(
            &updated_company,
            json!({
                "time_zone": "Not/AZone",
                "assignment_customer_visibility": {
                    "mode": "on_confirmation",
                    "lead_hours": 10,
                },
            }),
            random_uuid(),
            &manager,
        )
        .await
        .expect_err("expected 22023 or 23514");
        assert!(
            tz_err.matches("22023") || tz_err.matches("23514"),
            "expected 22023 or 23514, got {tz_err}"
        );
        assert_eq!(
            read("company", &org, &manager).await?,
            updated_company,
            "earlier settings change rolled back with invalid company fields"
        );
        assert_eq!(read("company", &other_org, &manager).await?["values"]["city"], "");

        let standard = read("company_lms", &org, &manager).await?;
        assert_eq!(standard["values"]["entitled"], false);
        assert_eq!(standard["editable"], json!(["entitled", "delegated"]));
        assert_err_matches(
            apply(&standard, json!({ "entitled": true }), random_uuid(), &client).await,
            "42501",
        );
        assert_eq!(
            read("company_lms", &org, &admin).await?["editable"],
            standard["editable"]
        );
        assert_eq!(
            apply(&standard, json!({ "entitled": true }), random_uuid(), &manager).await?["values"]
                ["active"],
            true
        );
        let entitled = read("company_lms", &org, &manager).await?;
        let paused = apply(
            &entitled,
            json!({ "delegated": true, "active": false }),
            random_uuid(),
            &manager,
        )
        .await?;
        assert_eq!(
            paused["values"],
            json!({ "entitled": true, "delegated": true, "active": false })
        );
        assert_err_matches(
            apply(&paused, json!({ "active": true }), random_uuid(), &client).await,
            "42501",
        );
        let reactivated = apply(&paused, json!({ "active": true }), random_uuid(), &manager).await?;
        assert_eq!(reactivated["values"]["active"], true);
        let active_as_admin = read("company_lms", &org, &admin).await?;
        assert_err_matches(
            apply(
                &active_as_admin,
                json!({ "entitled": false, "active": true }),
                random_uuid(),
                &admin,
            )
            .await,
            "22023",
        );

        let profile = read("lecturer", &lecturer, &manager).await?;
        let updated_profile = apply(
            &profile,
            json!({
                "display_name": "Fictional lecturer",
                "locale": "en",
                "expertise_topic_ids": [active_topic],
            }),
            random_uuid(),
            &manager,
        )
        .await?;
        assert_eq!(
            updated_profile["values"]["display_name"],
            "Fictional lecturer"
        );
        assert_eq!(
            updated_profile["values"]["expertise_topic_ids"],
            json!([active_topic])
        );
        assert_eq!(
            updated_profile["values"]["time_zone"],
            profile["values"]["time_zone"]
        );
        assert_err_matches(
            apply(
                &updated_profile,
                json!({ "roles": ["admin"] }),
                random_uuid(),
                &manager,
            )
            .await,
            "42501",
        );
        db.sql(&format!(
            "update public.lecturer_topics set verified=true where user_id={} and topic_id={}",
            q(&lecturer),
            q(&active_topic),
        ))
        .await?;
        assert_err_matches(
            apply(
                &updated_profile,
                json!({ "display_name": "Stale lecturer edit" }),
                random_uuid(),
                &manager,
            )
            .await,
            "PT409",
        );
        let verified = read("lecturer", &lecturer, &manager).await?;
        assert_err_matches(
            apply(
                &verified,
                json!({
                    "display_name": "Rolled back lecturer edit",
                    "expertise_topic_ids": [],
                }),
                random_uuid(),
                &manager,
            )
            .await,
            "PT409",
        );
        assert_eq!(read("lecturer", &lecturer, &manager).await?, verified);

        let content = read("course_template", &template, &manager).await?;
        let pricing = json!({ "amount": 520, "currency": "EUR", "rate_unit": "per_day" });
        let updated_content = apply(
            &content,
            json!({
                "title": "Retitled JSON course",
                "planning_budget": pricing,
                "exam_required": true,
            }),
            random_uuid(),
            &manager,
        )
        .await?;
        assert_eq!(
            updated_content["values"]["topic_ids"],
            json!([historic_topic]),
            "historical taxonomy links survive unrelated edits"
        );
        assert_eq!(
            updated_content["values"]["syllabus"],
            content["values"]["syllabus"]
        );
        assert_eq!(updated_content["values"]["planning_budget"]["amount"].as_f64(), pricing["amount"].as_f64());
        assert_eq!(updated_content["values"]["planning_budget"]["currency"], pricing["currency"]);
        assert_eq!(updated_content["values"]["planning_budget"]["rate_unit"], pricing["rate_unit"]);
        let content_text = apply(
            &updated_content,
            json!({ "description": "Updated content and preserved planning budget" }),
            random_uuid(),
            &manager,
        )
        .await?;
        assert_eq!(content_text["values"]["planning_budget"]["amount"].as_f64(), pricing["amount"].as_f64());
        assert_eq!(content_text["values"]["planning_budget"]["currency"], pricing["currency"]);
        assert_eq!(content_text["values"]["planning_budget"]["rate_unit"], pricing["rate_unit"]);
        assert_eq!(
            apply(
                &content_text,
                json!({ "planning_budget": null }),
                random_uuid(),
                &manager,
            )
            .await?["values"]["planning_budget"],
            Value::Null
        );

        let old_run = read("course_run", &run, &manager).await?;
        let revised = apply(
            &old_run,
            json!({ "teaching_language": "de", "exam_required": true }),
            random_uuid(),
            &manager,
        )
        .await?;
        assert_eq!(revised["values"]["exam_required"], true);
        assert_eq!(revised["values"]["teaching_language"], "de");
        assert_eq!(revised["values"]["published"], false);
        assert_eq!(
            db.sql(&format!(
                "select id from public.course_sessions where course_run_id={}",
                q(&run),
            ))
            .await?,
            session
        );
        let revised_start = revised["values"]["sessions"][0]["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing revised session starts_at"))?;
        assert_eq!(
            to_utc_iso_millis(revised_start)?,
            "2042-06-06T23:00:00.000Z"
        );
        assert_err_matches(
            apply(&revised, json!({ "published": true }), random_uuid(), &manager).await,
            "42501",
        );
        assert_err_matches(
            apply(
                &revised,
                json!({
                    "sessions": [
                        { "starts_at": "2042-06-07T09:00:00", "ends_at": "2042-06-07T12:00:00" }
                    ],
                }),
                random_uuid(),
                &manager,
            )
            .await,
            "22023",
        );

        let initial_slots = json!([
            {
                "starts_at": "2042-06-09T15:00:00+10:00",
                "ends_at": "2042-06-09T17:00:00+10:00",
            }
        ]);
        let linked_draft = json!({
            "format": "luminovia.course",
            "version": 1,
            "course": { "title": "Linked catalogue JSON schedule" },
            "run": {
                "time_zone": "Australia/Brisbane",
                "delivery_type": "online",
                "sessions": initial_slots,
            },
            "offer": {
                "linked_course": true,
                "audience": "marketplace",
                "terms": "Fictional offer terms",
                "pricing": {
                    "basis": "gross",
                    "amount": 500,
                    "total_amount": 500,
                    "currency": "EUR",
                    "rate_unit": "fixed_total",
                    "platform_percent": 50,
                },
            },
        });
        let linked_draft_str = serde_json::to_string(&linked_draft)?;
        let linked = rpc(
            &admin,
            "import_course_json",
            format!(
                "{},{},{}::jsonb,false",
                q(&random_uuid()),
                q(&org),
                q(&linked_draft_str),
            ),
        )
        .await?;
        let linked_run_id = linked["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing linked course_run_id"))?;
        let linked_job_id = linked["job_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing linked job_id"))?;
        let current_linked = read("course_run", linked_run_id, &admin).await?;
        let revised_slots = json!([
            {
                "starts_at": "2042-06-10T10:00:00+10:00",
                "ends_at": "2042-06-10T12:00:00+10:00",
            }
        ]);
        let revised_linked = apply(
            &current_linked,
            json!({ "sessions": revised_slots }),
            random_uuid(),
            &admin,
        )
        .await?;
        let revised_linked_start = revised_linked["values"]["sessions"][0]["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing revised linked session starts_at"))?;
        assert_eq!(
            to_utc_iso_millis(revised_linked_start)?,
            "2042-06-10T00:00:00.000Z"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id={}",
                q(linked_job_id),
            ))
            .await?,
            "draft"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*)
    from public.job_sessions job join public.course_sessions course on course.id=job.course_session_id
    where job.job_id={} and course.starts_at='2042-06-10T00:00:00Z' and job.starts_at=course.starts_at",
                q(linked_job_id),
            ))
            .await?,
            "1"
        );

        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.course_catalogue_json_read(text,uuid)','execute')"
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('service_role','public.course_catalogue_json_apply(text,uuid,text,jsonb,uuid)','execute')"
            )
            .await?,
            "f"
        );

        Ok(())
    })
    .await
    .expect("db_course_catalogue_json failed");
}

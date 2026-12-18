//! Ported from `scripts/job-schedule-editor-db-tests.mjs`.
//! Verify the public offer editor against actual job, course and claim records.

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    takeover::takeover_lecturer_fixtures,
    util::random_uuid,
};
use serde_json::{Value, json};
use std::sync::Arc;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

fn parse_timestamp(raw: &str) -> OffsetDateTime {
    OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .unwrap_or_else(|err| panic!("invalid timestamp {raw:?}: {err}"))
}

fn slot(day: &str, start: &str, end: &str) -> Value {
    json!({
        "starts_at": format!("2042-04-{day}T{start}:00:00Z"),
        "ends_at": format!("2042-04-{day}T{end}:00:00Z"),
    })
}

fn merge_obj(base: &Value, patch: Value) -> Value {
    let mut map = base.as_object().expect("base object").clone();
    if let Value::Object(p) = patch {
        for (k, v) in p {
            map.insert(k, v);
        }
    }
    Value::Object(map)
}

async fn run_payload(db: &TestDatabase, run_id: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "
      select jsonb_build_object(
        'template_id', run.template_id, 'organisation_id', run.organisation_id,
        'time_zone', run.time_zone, 'delivery_type', run.delivery_type,
        'venue', run.venue, 'published', run.published,
        'sessions', (select jsonb_agg(jsonb_build_object('starts_at', starts_at, 'ends_at', ends_at) order by starts_at)
          from public.course_sessions where course_run_id = run.id)
      ) from public.course_runs run where id = {}
    ",
        q(run_id)
    ))
    .await
}

async fn save_run(
    db: &TestDatabase,
    who: &str,
    run_id: &str,
    body: &Value,
) -> Result<String, QaError> {
    db.actor_with_aal(
        who,
        "aal1",
        &format!(
            "select public.save_course_run({},{}::jsonb)",
            q(run_id),
            q(&body.to_string())
        ),
    )
    .await
}

#[tokio::test]
async fn db_job_schedule_editor() {
    if !qa::require_portal_test_mode("db_job_schedule_editor") {
        return;
    }

    with_default_test_database("job_schedule_editor", |db: Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let company = random_uuid();
        let original_topic = random_uuid();
        let next_topic = random_uuid();

        let user_values = [&admin, &manager, &lecturer, &company]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email) values
    {user_values};
    insert into public.user_roles(user_id,role) values
    ({admin_q},'admin'),({manager_q},'management'),({lecturer_q},'lecturer'),({company_q},'client');
    insert into public.topics(id,label_de,label_en,kind) values
    ({orig_q},'Prüfthema Alt','Original topic','topic'),({next_q},'Prüfthema Neu','Next topic','topic');
    insert into public.lecturer_topics(user_id,topic_id,verified) values
    ({lecturer_q},{orig_q},true),({lecturer_q},{next_q},true);
  ",
            admin_q = q(&admin),
            manager_q = q(&manager),
            lecturer_q = q(&lecturer),
            company_q = q(&company),
            orig_q = q(&original_topic),
            next_q = q(&next_topic),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

        let first = slot("01", "08", "12");
        let next = slot("03", "09", "14");
        let added = slot("04", "08", "12");

        let create = |status: &str| {
            let db = db.clone();
            let admin = admin.clone();
            let body = json!({
                "title": "Fictional future teaching offer",
                "description": "Existing description",
                "delivery_type": "onsite",
                "location": "Training room A",
                "customer_name": "Fictional Training",
                "time_zone": "Europe/Berlin",
                "currency": "EUR",
                "rate_unit": "fixed_total",
                "amount": 100,
                "total_amount": 100,
                "terms": "Training delivery under agreed terms",
                "status": status,
                "sessions": [first, slot("02", "08", "12")],
                "topic_ids": [original_topic],
            });
            async move {
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!(
                        "
    select public.create_capacity_job({}::jsonb, 1, {});
  ",
                        q(&body.to_string()),
                        q(&random_uuid()),
                    ),
                )
                .await
            }
        };

        let job = create("published").await?;

        let detail = |who: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let job = job.clone();
            async move {
                let raw = db
                    .actor_with_aal(&who, "aal1", &format!("select public.job_detail({})", q(&job)))
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let lifecycle = || {
            let db = db.clone();
            let manager = manager.clone();
            let job = job.clone();
            async move {
                let raw = db
                    .actor_with_aal(
                        &manager,
                        "aal1",
                        &format!("select public.job_lifecycle({})", q(&job)),
                    )
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        let edit = |who: &str, version: i64, payload: &Value, key: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let job = job.clone();
            let key = key.to_owned();
            let payload_str = payload.to_string();
            async move {
                db.actor_with_aal(
                    &who,
                    "aal1",
                    &format!(
                        "
      select public.manage_job_offer({},'edit',{version},{},{}::jsonb)
    ",
                        q(&job),
                        q(&key),
                        q(&payload_str),
                    ),
                )
                .await
            }
        };

        let initial = detail(&manager).await?;
        let previous = lifecycle().await?;
        let previous_version = previous["version"].as_i64().expect("previous version");
        assert_eq!(previous["can_edit_schedule"], true);

        let payload = json!({
            "description": "Bring printed handouts",
            "location": "Training room B",
            "sessions": [first, next, added],
            "topic_ids": [next_topic],
        });

        let err = edit(&lecturer, previous_version, &payload, &random_uuid())
            .await
            .expect_err("lecturer edit must fail");
        assert!(err.matches("42501"), "{err}");

        let err = edit(&company, previous_version, &payload, &random_uuid())
            .await
            .expect_err("company edit must fail");
        assert!(err.matches("42501"), "{err}");

        let err = edit(
            &manager,
            previous_version,
            &merge_obj(
                &payload,
                json!({ "sessions": [first, slot("01", "10", "14")] }),
            ),
            &random_uuid(),
        )
        .await
        .expect_err("overlapping sessions must fail");
        assert!(err.matches("22023"), "{err}");

        let err = edit(
            &manager,
            previous_version,
            &merge_obj(
                &payload,
                json!({ "claim_deadline": "2042-04-02T08:00:00Z" }),
            ),
            &random_uuid(),
        )
        .await
        .expect_err("late claim_deadline must fail");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            detail(&manager).await?,
            initial,
            "rejected multi-field edits must roll back"
        );

        let key = random_uuid();
        assert_eq!(
            edit(&manager, previous_version, &payload, &key).await?,
            job
        );
        assert_eq!(
            edit(&manager, previous_version, &payload, &key).await?,
            job
        );

        let err = edit(&manager, previous_version, &payload, &random_uuid())
            .await
            .expect_err("stale version edit must fail");
        assert!(err.matches("40001"), "{err}");

        let after = detail(&lecturer).await?;
        assert_eq!(after["description"], payload["description"]);
        // The edit must persist for management, while the exact venue stays
        // protected for lecturers until the assignment disclosure policy permits it.
        assert_eq!(detail(&manager).await?["location"], payload["location"]);
        assert_eq!(after["location"], "");
        assert_eq!(
            after["job_requirements"],
            json!([{ "topic_id": next_topic }])
        );
        let after_sessions = after["job_sessions"]
            .as_array()
            .expect("job_sessions array");
        assert_eq!(after_sessions.len(), 3);
        assert_eq!(after_sessions[0]["id"], initial["job_sessions"][0]["id"]);
        assert_eq!(
            parse_timestamp(
                after_sessions[1]["starts_at"]
                    .as_str()
                    .expect("starts_at")
            ),
            parse_timestamp(next["starts_at"].as_str().expect("next starts_at"))
        );
        assert_eq!(
            after["terms_version"],
            initial["terms_version"]
                .as_i64()
                .expect("initial terms_version")
                + 1
        );
        assert_eq!(
            db.sql(&format!(
                "
    select count(*) from public.jobs j
      join public.job_sessions offer on offer.job_id = j.id
      join public.course_sessions course on course.id = offer.course_session_id and course.course_run_id = j.course_run_id
    where j.id = {} and (course.starts_at, course.ends_at) = (offer.starts_at, offer.ends_at)
  ",
                q(&job)
            ))
            .await?,
            "3"
        );

        // A later enrolment makes even an unaccepted published schedule read-only.
        db.sql(&format!(
            "
    insert into public.course_enrolments(course_run_id,user_id,enrolled_by)
    select course_run_id,{},{} from public.jobs where id = {}
  ",
            q(&company),
            q(&admin),
            q(&job),
        ))
        .await?;
        let protected_course = lifecycle().await?;
        assert_eq!(protected_course["can_edit_schedule"], false);
        let err = edit(
            &manager,
            protected_course["version"]
                .as_i64()
                .expect("protected version"),
            &json!({ "sessions": [next] }),
            &random_uuid(),
        )
        .await
        .expect_err("enrolled course schedule edit must fail");
        assert!(err.matches("22023"), "{err}");
        db.sql(&format!(
            "delete from public.course_enrolments where user_id = {}",
            q(&company)
        ))
        .await?;

        let claim = |version: i64| {
            let db = db.clone();
            let lecturer = lecturer.clone();
            let job = job.clone();
            async move {
                let raw = db
                    .actor_with_aal(
                        &lecturer,
                        "aal1",
                        &format!(
                            "
    select public.claim_job({},{},{version})
  ",
                            q(&job),
                            q(&random_uuid()),
                        ),
                    )
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            }
        };
        assert_eq!(
            claim(
                initial["terms_version"]
                    .as_i64()
                    .expect("initial terms_version")
            )
            .await?["status"],
            "terms_changed"
        );
        assert_eq!(
            claim(
                after["terms_version"]
                    .as_i64()
                    .expect("after terms_version")
            )
            .await?["status"],
            "confirmed"
        );
        assert_eq!(detail(&lecturer).await?["location"], "");

        let settings = db
            .actor_json(&manager, "select public.assignment_customer_settings()")
            .await?;
        db.actor(
            &manager,
            &format!(
                "select public.save_assignment_customer_settings('on_confirmation',168,{})",
                settings["revision"]
            ),
        )
        .await?;
        assert_eq!(detail(&lecturer).await?["location"], payload["location"]);

        let accepted = lifecycle().await?;
        assert_eq!(accepted["can_edit_schedule"], false);
        let accepted_version = accepted["version"].as_i64().expect("accepted version");
        let err = edit(
            &manager,
            accepted_version,
            &json!({ "sessions": [next] }),
            &random_uuid(),
        )
        .await
        .expect_err("accepted job schedule edit must fail");
        assert!(err.matches("22023"), "{err}");

        // A real confirmed job remains available through the venue-only route.
        let accepted_run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id = {}",
                q(&job)
            ))
            .await?;
        let retained = run_payload(&db, &accepted_run).await?;
        let accepted_planning = merge_obj(
            &retained,
            json!({
                "expected_job_version": accepted_version,
                "job_request_id": random_uuid(),
            }),
        );
        let err = save_run(
            &db,
            &manager,
            &accepted_run,
            &merge_obj(
                &accepted_planning,
                json!({
                    "sessions": [next],
                    "venue": "Must roll back",
                }),
            ),
        )
        .await
        .expect_err("confirmed job session change via save_course_run must fail");
        assert!(err.matches("22023"), "{err}");
        assert_eq!(run_payload(&db, &accepted_run).await?, retained);
        assert_eq!(
            save_run(
                &db,
                &manager,
                &accepted_run,
                &merge_obj(
                    &accepted_planning,
                    json!({ "venue": "Updated course meeting room" }),
                ),
            )
            .await?,
            accepted_run
        );

        let draft = create("draft").await?;
        let draft_run = db
            .sql(&format!(
                "select course_run_id from public.jobs where id = {}",
                q(&draft)
            ))
            .await?;
        let new_template = random_uuid();
        let new_company = random_uuid();
        db.sql(&format!(
            "
    insert into public.course_templates(id,title) values ({},'Fictional updated course');
    insert into public.organisations(id,name) values ({},'Fictional replacement company');
  ",
            q(&new_template),
            q(&new_company),
        ))
        .await?;

        let draft_before = db
            .actor_json(
                &manager,
                &format!("select public.job_lifecycle({})", q(&draft)),
            )
            .await?;
        assert_eq!(draft_before["can_edit_course_details"], true);
        assert_eq!(draft_before["can_edit_schedule"], true);
        assert_eq!(draft_before["can_reassign_company"], true);

        let draft_body = merge_obj(
            &run_payload(&db, &draft_run).await?,
            json!({
                "template_id": new_template,
                "organisation_id": new_company,
                "time_zone": "Australia/Brisbane",
                "delivery_type": "online",
                "sessions": [first, next],
                "expected_job_version": draft_before["version"],
                "job_request_id": random_uuid(),
            }),
        );

        let err = save_run(&db, &lecturer, &draft_run, &draft_body)
            .await
            .expect_err("lecturer save_course_run must fail");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            save_run(&db, &manager, &draft_run, &draft_body).await?,
            draft_run
        );
        assert_eq!(
            save_run(&db, &manager, &draft_run, &draft_body).await?,
            draft_run
        );

        let updated = run_payload(&db, &draft_run).await?;
        assert_eq!(updated["template_id"], new_template);
        assert_eq!(updated["organisation_id"], new_company);
        assert_eq!(updated["time_zone"], draft_body["time_zone"]);
        assert_eq!(updated["delivery_type"], draft_body["delivery_type"]);
        let updated_starts: Vec<OffsetDateTime> = updated["sessions"]
            .as_array()
            .expect("updated sessions array")
            .iter()
            .map(|s| parse_timestamp(s["starts_at"].as_str().expect("starts_at")))
            .collect();
        assert_eq!(
            updated_starts,
            vec![
                parse_timestamp(first["starts_at"].as_str().expect("first starts_at")),
                parse_timestamp(next["starts_at"].as_str().expect("next starts_at")),
            ]
        );

        let err = save_run(
            &db,
            &manager,
            &draft_run,
            &merge_obj(
                &draft_body,
                json!({
                    "time_zone": "Asia/Tokyo",
                    "job_request_id": random_uuid(),
                }),
            ),
        )
        .await
        .expect_err("stale job_request_id retry with different version must fail");
        assert!(err.matches("40001"), "{err}");
        assert_eq!(run_payload(&db, &draft_run).await?, updated);
        assert_eq!(
            db.sql_json(&format!(
                "
    select jsonb_build_object('zone', time_zone, 'mode', delivery_type, 'company', customer_name)
    from public.jobs where id = {}
  ",
                q(&draft)
            ))
            .await?,
            json!({
                "zone": "Australia/Brisbane",
                "mode": "online",
                "company": "Fictional replacement company",
            })
        );

        let draft_version: i64 = db
            .sql(&format!(
                "select lifecycle_version from public.jobs where id = {}",
                q(&draft)
            ))
            .await?
            .parse()
            .expect("draft lifecycle_version");
        db.actor(
            &manager,
            &format!(
                "select public.manage_job_offer({}, 'published', {draft_version}, {}, '{{}}'::jsonb)",
                q(&draft),
                q(&random_uuid()),
            ),
        )
        .await?;

        let open = db
            .actor_json(
                &manager,
                &format!("select public.job_lifecycle({})", q(&draft)),
            )
            .await?;
        assert_eq!(open["can_edit_course_details"], false);
        assert_eq!(open["can_edit_schedule"], true);

        let err = save_run(
            &db,
            &manager,
            &draft_run,
            &merge_obj(
                &draft_body,
                json!({
                    "template_id": retained["template_id"],
                    "expected_job_version": open["version"],
                    "job_request_id": random_uuid(),
                }),
            ),
        )
        .await
        .expect_err("changing template_id on published job must fail with course_locked");
        assert!(err.matches("course_locked"), "unexpected error: {err}");

        assert_eq!(
            save_run(
                &db,
                &manager,
                &draft_run,
                &merge_obj(
                    &draft_body,
                    json!({
                        "sessions": [first, added],
                        "expected_job_version": open["version"],
                        "job_request_id": random_uuid(),
                    }),
                ),
            )
            .await?,
            draft_run
        );
        assert_eq!(
            db.sql(&format!(
                "
    select count(*) from public.job_sessions offer
      join public.course_sessions course on course.id = offer.course_session_id
      where offer.job_id = {} and (offer.starts_at, offer.ends_at) = (course.starts_at, course.ends_at)
  ",
                q(&draft)
            ))
            .await?,
            "2"
        );

        println!(
            "PASS versioned published job edits, atomic linked course planning, access and immutable claims."
        );
        Ok(())
    })
    .await
    .expect("db_job_schedule_editor failed");
}

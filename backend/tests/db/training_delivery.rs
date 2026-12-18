//! Ported from `scripts/training-delivery-db-tests.mjs`.
//! Verify course delivery inheritance, venue snapshots and sensitive projections in PostgreSQL.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

fn wire(value: &Value) -> String {
    format!("{}::jsonb", q(&value.to_string()))
}

fn venue_input(details: &Value, is_default: bool) -> String {
    wire(&json!({
        "details": details,
        "archived": false,
        "is_default": is_default,
    }))
}

async fn call_aal2(db: &TestDatabase, who: &str, statement: &str) -> Result<String, QaError> {
    db.actor_with_aal(who, "aal2", &format!("select {statement}"))
        .await
}

async fn call_aal2_json(db: &TestDatabase, who: &str, statement: &str) -> Result<Value, QaError> {
    let raw = call_aal2(db, who, statement).await?;
    Ok(serde_json::from_str(&raw)?)
}

async fn delivery_read(
    db: &TestDatabase,
    who: &str,
    course: &str,
    method: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor(
            who,
            &format!(
                "\n    set local request.path='/rpc/training_delivery_view';\n    set local request.method={};\n    set local request.headers='{{\"accept-profile\":\"public\",\"content-profile\":\"public\"}}';\n    select public.require_portal_access();\n    select public.training_delivery_view({});\n  ",
                q(method),
                q(course),
            ),
        )
        .await?;
    Ok(serde_json::from_str(&raw)?)
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_training_delivery() {
    if !qa::require_portal_test_mode("db_training_delivery") {
        return;
    }

    with_default_test_database("training_delivery", |db| async move {
        let admin = random_uuid();
        let lecturer = random_uuid();
        let learner = random_uuid();
        let unassigned = random_uuid();
        let association = random_uuid();
        let org = random_uuid();
        let other = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let one = random_uuid();
        let two = random_uuid();
        let job = random_uuid();
        let slot = random_uuid();

        let public_venue = json!({
            "name": "Training Hall",
            "city": "Brisbane",
            "country": "Australia",
            "time_zone": "Australia/Brisbane",
            "room": "A",
        });

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      ({},'delivery-admin@example.invalid', now()),({},'delivery-lecturer@example.invalid', now()),
      ({},'delivery-learner@example.invalid', now()),({},'delivery-unassigned@example.invalid', now());
    insert into public.user_roles(user_id,role) values ({},'admin'),({},'lecturer'),
      ({},'participant'),({},'participant');
    insert into public.organisations(id,name) values ({},'Example Training'),({},'Other training');
    insert into public.course_templates(id,title) values ({},'Fictional course');
    insert into public.course_runs(id,template_id,organisation_id) values ({},{},{});
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
      ({},{},now()+interval '1 day',now()+interval '1 day 1 hour'),
      ({},{},now()+interval '2 days',now()+interval '2 days 1 hour');
  ",
            q(&admin),
            q(&lecturer),
            q(&learner),
            q(&unassigned),
            q(&admin),
            q(&lecturer),
            q(&learner),
            q(&unassigned),
            q(&org),
            q(&other),
            q(&template),
            q(&run),
            q(&template),
            q(&org),
            q(&one),
            q(&run),
            q(&two),
            q(&run),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&lecturer], true).await?;

        let create_venue = |org_id: &str, details: &Value| {
            let db = db.clone();
            let admin = admin.clone();
            let stmt = format!(
                "public.save_training_venue({},null,0,{})",
                q(org_id),
                venue_input(details, true),
            );
            async move { call_aal2(&db, &admin, &stmt).await }
        };

        let first = create_venue(&org, &public_venue).await?;
        let mut foreign_venue = public_venue.clone();
        foreign_venue["name"] = json!("Foreign");
        let foreign = create_venue(&other, &foreign_venue).await?;

        let save = |revision: i64, defaults: &Value, overrides_enabled: bool, overrides: Value| {
            let db = db.clone();
            let admin = admin.clone();
            let stmt = format!(
                "public.save_training_delivery({},{revision},{})",
                q(&run),
                wire(&json!({
                    "defaults": defaults,
                    "overrides_enabled": overrides_enabled,
                    "overrides": overrides,
                })),
            );
            async move { call_aal2_json(&db, &admin, &stmt).await }
        };

        let room = json!({
            "mode": "hybrid",
            "venue_id": first,
            "meeting_platform": "teams",
            "meeting_url": "https://meet.example.invalid/course",
            "meeting_access": "private test access",
        });

        let mut foreign_room = room.clone();
        foreign_room["venue_id"] = json!(foreign);
        assert_err_matches(
            save(0, &foreign_room, false, json!({})).await,
            "22023",
        );
        assert_err_matches(
            call_aal2(
                &db,
                &lecturer,
                &format!("public.training_venue_directory({})", q(&org)),
            )
            .await,
            "42501",
        );
        assert_err_matches(create_venue(&org, &public_venue).await, "23505");

        let draft = save(0, &room, true, json!({ two.clone(): { "mode": "online" } })).await?;
        assert_eq!(draft["mode"], "mixed");
        assert_eq!(
            draft["sessions"][1]["effective"]["meeting_url"],
            room["meeting_url"]
        );

        let paused = save(1, &room, false, json!({})).await?;
        assert_eq!(paused["mode"], "hybrid");
        assert_eq!(paused["sessions"][1]["override"]["mode"], "online");

        assert_err_matches(save(1, &room, true, json!({})).await, "PT409");

        let mut updated_venue = public_venue.clone();
        updated_venue["city"] = json!("Logan");
        call_aal2(
            &db,
            &admin,
            &format!(
                "public.save_training_venue({},{},1,{})",
                q(&org),
                q(&first),
                venue_input(&updated_venue, false),
            ),
        )
        .await?;

        let resumed = save(2, &room, true, json!({})).await?;
        assert_eq!(resumed["sessions"][0]["effective"]["venue"]["city"], "Brisbane");
        assert_eq!(resumed["mode"], "mixed");

        let mut incomplete_room = room.clone();
        incomplete_room["meeting_url"] = Value::Null;
        save(3, &incomplete_room, true, json!({})).await?;
        assert_err_matches(
            db.sql(&format!(
                "update public.course_runs set published=true where id={}",
                q(&run)
            ))
            .await,
            "Complete each effective delivery",
        );
        save(4, &room, true, json!({})).await?;

        db.sql(&format!(
            "
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,amount,currency,rate_unit,total_amount,terms,created_by)
    values ({},{},'Fictional offer','Example Training','online',60,'AUD','fixed_total',60,'Fictional terms',{});
    insert into public.job_sessions(id,job_id,course_session_id,starts_at,ends_at)
      select {},{},id,starts_at,ends_at from public.course_sessions where id={};
    update public.jobs set status='published' where id={};
  ",
            q(&job),
            q(&run),
            q(&admin),
            q(&slot),
            q(&job),
            q(&one),
            q(&job),
        ))
        .await?;

        let preview = call_aal2_json(
            &db,
            &lecturer,
            &format!("public.training_offer_delivery({})", q(&job)),
        )
        .await?;
        assert_eq!(
            preview,
            json!({
                "mode": "hybrid",
                "locations": [{ "city": "Brisbane", "country": "Australia" }],
            })
        );

        let marketplace = |mode: &str| {
            let db = db.clone();
            let lecturer = lecturer.clone();
            let stmt = format!(
                "public.job_discovery({},null,30)",
                wire(&json!({ "delivery": mode })),
            );
            async move { call_aal2_json(&db, &lecturer, &stmt).await }
        };

        let matched = marketplace("hybrid").await?;
        let matched_item = matched["items"]
            .as_array()
            .and_then(|arr| arr.iter().find(|item| item["id"].as_str() == Some(job.as_str())))
            .ok_or_else(|| QaError::new("expected job in hybrid marketplace discovery"))?;
        assert_eq!(matched_item["delivery_summary"]["mode"], "hybrid");

        let online_matched = marketplace("online").await?;
        let online_has_job = online_matched["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected items array in online discovery"))?
            .iter()
            .any(|item| item["id"].as_str() == Some(job.as_str()));
        assert!(!online_has_job);

        assert_err_matches(save(5, &room, false, json!({})).await, "PT409");

        let accepted = call_aal2_json(
            &db,
            &lecturer,
            &format!("public.claim_job({},{},1)", q(&job), q(&random_uuid())),
        )
        .await?;
        assert_eq!(accepted["status"], "confirmed");

        let claim_id = accepted["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing accepted.claim_id"))?;
        let snapshot = db
            .sql_json(&format!(
                "select sessions from private.training_assignment_delivery where claim_id={}",
                q(claim_id)
            ))
            .await?;
        assert_eq!(snapshot[0]["config"]["venue"]["city"], "Brisbane");
        assert_eq!(snapshot[0]["config"]["mode"], "hybrid");

        let detail = call_aal2_json(
            &db,
            &lecturer,
            &format!("public.training_delivery_view({})", q(&run)),
        )
        .await?;
        assert_eq!(
            detail["sessions"][0]["effective"]["meeting_url"],
            room["meeting_url"]
        );
        assert_eq!(
            detail["sessions"][1]["effective"]["meeting_url"],
            Value::Null
        );

        // Standard learners can read logistics for their own course with Premium disabled.
        db.sql(&format!(
            "
    insert into private.company_participant_link_requests(
      id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)
    values({},{},{},{},
      (select luminovia_user_id from public.profiles where id={}),
      {},'accepted',now()+interval '14 days');
    insert into private.company_participant_memberships(
      organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
    values({},{},'active',{},{},now(),1);
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
    values({},{},'enrolled',{});
  ",
            q(&association),
            q(&org),
            q(&admin),
            q(&random_uuid()),
            q(&learner),
            q(&learner),
            q(&org),
            q(&learner),
            q(&association),
            q(&admin),
            q(&run),
            q(&learner),
            q(&admin),
        ))
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select private.company_premium_enabled({})::text",
                q(&org)
            ))
            .await?,
            "false"
        );

        let standard = call_aal2_json(
            &db,
            &learner,
            &format!("public.training_delivery_view({})", q(&run)),
        )
        .await?;
        assert_eq!(standard["can_edit"], false);
        assert_eq!(standard["defaults"], Value::Null);
        assert_eq!(
            standard["sessions"][0]["effective"]["meeting_url"],
            room["meeting_url"]
        );
        assert_eq!(
            standard["sessions"][0]["effective"]["venue"]["city"],
            public_venue["city"]
        );

        for method in ["GET", "HEAD", "POST"] {
            assert_eq!(delivery_read(&db, &learner, &run, method).await?, standard);
        }

        let ended = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,template_id,organisation_id)
      values ({},{},{});
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values ({},now()+interval '1 day',now()+interval '1 day 1 hour');",
            q(&ended),
            q(&template),
            q(&org),
            q(&ended),
        ))
        .await?;

        call_aal2(
            &db,
            &admin,
            &format!(
                "public.save_training_delivery({},0,{})",
                q(&ended),
                wire(&json!({
                    "defaults": room,
                    "overrides_enabled": false,
                    "overrides": {},
                })),
            ),
        )
        .await?;

        db.sql(&format!(
            "update public.course_runs set published=true where id={};
    insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
      values({},{},'completed',{});
    update public.course_sessions set starts_at=now()-interval '2 days',ends_at=now()-interval '1 day'
      where course_run_id={};",
            q(&ended),
            q(&ended),
            q(&learner),
            q(&admin),
            q(&ended),
        ))
        .await?;

        let archived_view = delivery_read(&db, &learner, &ended, "GET").await?;
        let archived_details = &archived_view["sessions"][0]["effective"];
        assert_eq!(archived_details["venue"]["city"], "Logan");
        assert_eq!(archived_details["meeting_url"], Value::Null);
        assert_eq!(archived_details["meeting_access"], Value::Null);

        let admin_ended = delivery_read(&db, &admin, &ended, "GET").await?;
        assert_eq!(
            admin_ended["sessions"][0]["effective"]["meeting_url"],
            room["meeting_url"]
        );

        assert_err_matches(
            call_aal2(
                &db,
                &unassigned,
                &format!("public.training_delivery_view({})", q(&run)),
            )
            .await,
            "42501",
        );

        db.sql(&format!(
            "update public.course_enrolments set status='removed' where course_run_id={} and user_id={}",
            q(&run),
            q(&learner),
        ))
        .await?;

        assert_err_matches(
            call_aal2(
                &db,
                &learner,
                &format!("public.training_delivery_view({})", q(&run)),
            )
            .await,
            "42501",
        );

        println!(
            "PASS foreign venues, scoped metadata, explicit inheritance, revision conflicts, retained venue snapshots, publication checks and Standard learner access"
        );
        Ok(())
    })
    .await
    .expect("db_training_delivery failed");
}

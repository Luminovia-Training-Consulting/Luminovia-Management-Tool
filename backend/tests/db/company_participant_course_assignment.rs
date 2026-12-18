//! Ported from `scripts/company-participant-course-assignment-db-tests.mjs`.
//! Verifies multi-course assignment against migrated PostgreSQL and current role checks.

use std::str::FromStr;

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

fn assert_rejects_with(res: Result<impl std::fmt::Debug, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

fn parse_epoch_ms(raw: &str) -> Result<i64, QaError> {
    let ts = jiff::Timestamp::from_str(raw)
        .map_err(|e| QaError::new(format!("invalid timestamp '{raw}': {e}")))?;
    i64::try_from(ts.as_nanosecond() / 1_000_000)
        .map_err(|_| QaError::new("timestamp ms out of i64 range"))
}

fn item_run_ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .expect("items array")
        .iter()
        .map(|item| item["run_id"].as_str().expect("run_id").to_owned())
        .collect()
}

fn sorted_strings(items: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = items.iter().map(|s| (*s).to_owned()).collect();
    out.sort();
    out
}

async fn invoke_actor(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select {expression}")).await
}

async fn pick_courses(
    db: &TestDatabase,
    who: &str,
    org: &str,
    target: &str,
    search: &str,
    limit: i64,
    offset: i64,
) -> Result<Value, QaError> {
    invoke_actor(
        db,
        who,
        &format!(
            "public.company_participant_assignable_courses({},{},{},{limit},{offset})",
            q(org),
            q(target),
            q(search),
        ),
    )
    .await
}

async fn assign_courses(
    db: &TestDatabase,
    who: &str,
    org: &str,
    target: &str,
    ids: &[Option<&str>],
) -> Result<Value, QaError> {
    let array_elems = ids
        .iter()
        .map(|id| match id {
            Some(v) => q(v),
            None => "null".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(",");
    invoke_actor(
        db,
        who,
        &format!(
            "public.assign_company_participant_courses({},{},array[{array_elems}]::uuid[])",
            q(org),
            q(target),
        ),
    )
    .await
}

#[tokio::test]
async fn db_company_participant_course_assignment() {
    if !qa::require_portal_test_mode("db_company_participant_course_assignment") {
        return;
    }

    with_default_test_database("company_participant_batch", |db| async move {
        let admin = random_uuid();
        let company = random_uuid();
        let outsider = random_uuid();
        let learner = random_uuid();
        let unlinked = random_uuid();
        let org = random_uuid();
        let foreign = random_uuid();

        let users = [&admin, &company, &outsider, &learner, &unlinked];
        let roles = ["admin", "client", "client", "participant", "participant"];

        let template = random_uuid();
        let literal_template = random_uuid();
        let room = random_uuid();

        let first = random_uuid();
        let second = random_uuid();
        let removed = random_uuid();
        let existing = random_uuid();
        let completed = random_uuid();
        let draft = random_uuid();
        let archived = random_uuid();
        let past = random_uuid();
        let empty = random_uuid();
        let other = random_uuid();

        let user_values = users
            .iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{},now())", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let role_values = users
            .iter()
            .zip(roles.iter())
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let session_values = [
            (&first, 2),
            (&first, 5),
            (&second, 3),
            (&removed, 4),
            (&existing, 1),
            (&completed, -2),
            (&draft, 1),
            (&archived, 1),
            (&past, -1),
            (&other, 1),
        ]
        .iter()
        .map(|(run, day)| format!("({}::uuid,{day})", q(run)))
        .collect::<Vec<_>>()
        .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n\
               values {user_values};\n\
             insert into public.user_roles(user_id,role)\n\
               values {role_values};\n\
             insert into public.organisations(id,name) values\n\
               ({},'Fictional training company'),({},'Fictional unrelated company');\n\
             insert into public.client_organisation_memberships(user_id,organisation_id)\n\
               values ({},{}),({},{});\n\
             insert into public.course_templates(id,title) values\n\
               ({},'Foundations Workshop'),({},'Review 100% Complete');\n\
             insert into public.course_runs(id,organisation_id,template_id,time_zone,published,archived_at) values\n\
               ({},{},{},'Australia/Brisbane',true,null),\n\
               ({},{},{},'Europe/Berlin',true,null),\n\
               ({},{},{},'Europe/Berlin',true,null),\n\
               ({},{},{},'Europe/Berlin',true,null),\n\
               ({},{},{},'Europe/Berlin',true,null),\n\
               ({},{},{},'Europe/Berlin',false,null),\n\
               ({},{},{},'Europe/Berlin',true,now()),\n\
               ({},{},{},'Europe/Berlin',true,null),\n\
               ({},{},{},'Europe/Berlin',true,null),\n\
               ({},{},{},'Europe/Berlin',true,null);\n\
             insert into public.course_sessions(course_run_id,starts_at,ends_at)\n\
               select run_id, now()+make_interval(days => day), now()+make_interval(days => day, hours => 1)\n\
               from (values {session_values}) fixture(run_id,day);\n\
             insert into public.chat_rooms(id,kind,course_run_id,title,owner_id)\n\
               values ({},'participant_course',{},'Fictional course room',{});",
            q(&org),
            q(&foreign),
            q(&company),
            q(&org),
            q(&outsider),
            q(&foreign),
            q(&template),
            q(&literal_template),
            q(&first),
            q(&org),
            q(&template),
            q(&second),
            q(&org),
            q(&literal_template),
            q(&removed),
            q(&org),
            q(&template),
            q(&existing),
            q(&org),
            q(&template),
            q(&completed),
            q(&org),
            q(&template),
            q(&draft),
            q(&org),
            q(&template),
            q(&archived),
            q(&org),
            q(&template),
            q(&past),
            q(&org),
            q(&template),
            q(&empty),
            q(&org),
            q(&template),
            q(&other),
            q(&foreign),
            q(&template),
            q(&room),
            q(&first),
            q(&admin),
        ))
        .await?;

        let statuses = || {
            let db = db.clone();
            let learner = learner.clone();
            async move {
                db.sql_json(&format!(
                    "select coalesce(jsonb_object_agg(course_run_id,status),'{{}}')\n\
                     from public.course_enrolments where user_id={}",
                    q(&learner),
                ))
                .await
            }
        };
        let changed_count = || {
            let db = db.clone();
            let org = org.clone();
            async move {
                let raw = db
                    .sql(&format!(
                        "select count(*) from private.company_participant_activity\n\
                         where organisation_id={} and kind='course_enrolment_changed'",
                        q(&org),
                    ))
                    .await?;
                raw.parse::<i64>()
                    .map_err(|e| QaError::new(format!("invalid count '{raw}': {e}")))
            }
        };

        assert_rejects_with(
            pick_courses(&db, &company, &org, &learner, "", 30, 0).await,
            "42501",
        );
        assert_rejects_with(
            assign_courses(&db, &company, &org, &learner, &[Some(&first)]).await,
            "42501",
        );

        let public_id = db
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&learner),
            ))
            .await?;
        invoke_actor(
            &db,
            &company,
            &format!(
                "public.request_company_participant_link({},{},{})",
                q(&org),
                q(&public_id),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_rejects_with(
            pick_courses(&db, &company, &org, &learner, "", 30, 0).await,
            "42501",
        );
        invoke_actor(
            &db,
            &learner,
            &format!(
                "public.accept_company_participant_invitation({},1,{})",
                q(&org),
                q(&random_uuid()),
            ),
        )
        .await?;

        db.sql(&format!(
            "insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n\
             values ({},{},'enrolled',{}),\n\
               ({},{},'completed',{}),\n\
               ({},{},'removed',{});",
            q(&existing),
            q(&learner),
            q(&company),
            q(&completed),
            q(&learner),
            q(&company),
            q(&removed),
            q(&learner),
            q(&company),
        ))
        .await?;

        for who in [&learner, &outsider] {
            assert_rejects_with(
                pick_courses(&db, who, &org, &learner, "", 30, 0).await,
                "42501",
            );
            assert_rejects_with(
                assign_courses(&db, who, &org, &learner, &[Some(&first)]).await,
                "42501",
            );
        }
        assert_rejects_with(
            pick_courses(&db, &company, &org, &unlinked, "", 30, 0).await,
            "42501",
        );
        assert_rejects_with(
            assign_courses(&db, &company, &org, &unlinked, &[Some(&first)]).await,
            "42501",
        );

        let long_search = "x".repeat(201);
        assert_rejects_with(
            pick_courses(&db, &company, &org, &learner, &long_search, 30, 0).await,
            "22023",
        );
        assert_rejects_with(
            pick_courses(&db, &company, &org, &learner, "", 101, 0).await,
            "22023",
        );
        assert_rejects_with(
            pick_courses(&db, &company, &org, &learner, "", 1, -1).await,
            "22023",
        );

        let page = pick_courses(&db, &company, &org, &learner, "", 2, 0).await?;
        assert_eq!(page["has_more"], true);
        assert_eq!(item_run_ids(&page), vec![first.clone(), second.clone()]);
        let mut keys: Vec<&str> = page["items"][0]
            .as_object()
            .expect("item object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec!["ends_at", "run_id", "starts_at", "time_zone", "title"]
        );
        assert_eq!(page["items"][0]["time_zone"], "Australia/Brisbane");
        let starts_ms = parse_epoch_ms(page["items"][0]["starts_at"].as_str().expect("starts_at"))?;
        let ends_ms = parse_epoch_ms(page["items"][0]["ends_at"].as_str().expect("ends_at"))?;
        assert_eq!(ends_ms - starts_ms, 73 * 60 * 60 * 1000);

        let last_page = pick_courses(&db, &company, &org, &learner, "", 2, 2).await?;
        assert_eq!(last_page["has_more"], false);
        assert_eq!(item_run_ids(&last_page), vec![removed.clone()]);

        let search_foundations =
            pick_courses(&db, &admin, &org, &learner, "  fOuNDATiONS  ", 30, 0).await?;
        assert_eq!(
            item_run_ids(&search_foundations),
            vec![first.clone(), removed.clone()]
        );

        let search_percent = pick_courses(&db, &company, &org, &learner, "%", 30, 0).await?;
        assert_eq!(item_run_ids(&search_percent), vec![second.clone()]);

        assert_eq!(
            pick_courses(&db, &company, &org, &learner, "no results", 30, 0).await?,
            json!({ "items": [], "has_more": false })
        );

        let before = statuses().await?;
        let fifty_one: Vec<String> = (0..51).map(|_| random_uuid()).collect();
        let fifty_one_opts: Vec<Option<&str>> =
            fifty_one.iter().map(|s| Some(s.as_str())).collect();
        let invalid_inputs: Vec<Vec<Option<&str>>> = vec![
            vec![],
            vec![Some(&first), Some(&first)],
            vec![Some(&first), None],
            fifty_one_opts,
        ];
        for invalid in &invalid_inputs {
            assert_rejects_with(
                assign_courses(&db, &company, &org, &learner, invalid).await,
                "22023",
            );
        }

        let random_stale = random_uuid();
        for stale in [&draft, &archived, &past, &empty, &other, &random_stale] {
            let err = assign_courses(&db, &company, &org, &learner, &[Some(&first), Some(stale)])
                .await
                .expect_err("expected PT409 Course selection changed");
            assert!(
                err.matches("PT409") && err.matches("Course selection changed"),
                "expected PT409 Course selection changed, got: {err}"
            );
            assert_eq!(statuses().await?, before);
        }

        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members where room_id={} and user_id={}",
                q(&room),
                q(&learner),
            ))
            .await?,
            "0"
        );

        let activity_before = changed_count().await?;
        let r1_courses = [
            Some(removed.as_str()),
            Some(first.as_str()),
            Some(completed.as_str()),
            Some(existing.as_str()),
            Some(second.as_str()),
        ];
        let r2_courses = [
            Some(second.as_str()),
            Some(existing.as_str()),
            Some(completed.as_str()),
            Some(first.as_str()),
            Some(removed.as_str()),
        ];
        let (r1, r2) = tokio::join!(
            assign_courses(&db, &company, &org, &learner, &r1_courses),
            assign_courses(&db, &admin, &org, &learner, &r2_courses),
        );
        let receipts = [r1?, r2?];
        let confirmed = sorted_strings(&[&first, &second, &removed]);
        let initial_unchanged = sorted_strings(&[&completed, &existing]);
        let all_unchanged = sorted_strings(&[&completed, &existing, &first, &second, &removed]);

        let winner = receipts
            .iter()
            .find(|r| !r["enrolled"].as_array().expect("enrolled array").is_empty())
            .expect("one concurrent assignment must enroll");
        assert_eq!(
            *winner,
            json!({
                "enrolled": confirmed,
                "unchanged": initial_unchanged,
            })
        );
        let loser = receipts
            .iter()
            .find(|r| r["enrolled"].as_array().expect("enrolled array").is_empty())
            .expect("one concurrent assignment must observe already-enrolled");
        assert_eq!(
            *loser,
            json!({
                "enrolled": [],
                "unchanged": all_unchanged,
            })
        );

        assert_eq!(
            statuses().await?,
            json!({
                completed.clone(): "completed",
                existing.clone(): "enrolled",
                first.clone(): "enrolled",
                second.clone(): "enrolled",
                removed.clone(): "enrolled",
            })
        );
        assert_eq!(changed_count().await?, activity_before + 3);
        assert_eq!(
            pick_courses(&db, &company, &org, &learner, "", 30, 0).await?,
            json!({ "items": [], "has_more": false })
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members\n\
                 where room_id={} and user_id={} and removed_at is null",
                q(&room),
                q(&learner),
            ))
            .await?,
            "1"
        );

        db.sql(&format!(
            "update public.course_runs set published=false where id={};",
            q(&first),
        ))
        .await?;
        assert_eq!(
            assign_courses(&db, &company, &org, &learner, &[Some(&first)]).await?,
            json!({
                "enrolled": [],
                "unchanged": [first],
            })
        );

        invoke_actor(
            &db,
            &admin,
            &format!(
                "public.set_company_premium({},true,0,{})",
                q(&org),
                q(&random_uuid()),
            ),
        )
        .await?;
        invoke_actor(
            &db,
            &admin,
            &format!(
                "public.set_company_premium({},false,1,{})",
                q(&org),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_eq!(
            assign_courses(&db, &company, &org, &learner, &[Some(&first)]).await?,
            json!({
                "enrolled": [],
                "unchanged": [first],
            })
        );
        pick_courses(&db, &company, &org, &learner, "", 30, 0).await?;

        for role in ["anon", "service_role"] {
            for signature in [
                "public.company_participant_assignable_courses(uuid,uuid,text,integer,integer)",
                "public.assign_company_participant_courses(uuid,uuid,uuid[])",
            ] {
                assert_eq!(
                    db.sql(&format!(
                        "select has_function_privilege({},{},'execute')",
                        q(role),
                        q(signature),
                    ))
                    .await?,
                    "f"
                );
            }
        }

        println!(
            "PASS company-scoped course search, atomic assignments, concurrent retries, retained completion and chat synchronization"
        );
        Ok(())
    })
    .await
    .expect("db_company_participant_course_assignment failed");
}

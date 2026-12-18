//! Ported from `scripts/calendar-course-window-db-tests.mjs` and
//! `scripts/testing/calendar-course-window-fixture.mjs`.
//! Checks global course calendar SQL, cursor boundaries, and live RLS in PostgreSQL.

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

const WINDOW_FROM: &str = "2091-03-25T00:00:00Z";
const WINDOW_TO: &str = "2091-03-27T00:00:00Z";

struct CalendarFixture {
    admin_ids: Vec<String>,
    company_ids: Vec<String>,
    own_run: String,
    own_shared_run: String,
    other_run: String,
    unowned_run: String,
    topic: String,
    overlapping: String,
    revoke: String,
    seed: String,
}

struct RunSpec {
    id: String,
    template: String,
    organisation: Option<String>,
    published: bool,
    archived: bool,
}

struct SessionSpec {
    id: String,
    course: String,
    from: String,
    to: String,
}

fn course_calendar_fixture(client_id: &str) -> CalendarFixture {
    let company = random_uuid();
    let other = random_uuid();
    let shared = random_uuid();
    let own = random_uuid();
    let topic = random_uuid();

    let mut runs: Vec<RunSpec> = (0..248)
        .map(|_| RunSpec {
            id: random_uuid(),
            template: shared.clone(),
            organisation: None,
            published: true,
            archived: false,
        })
        .collect();

    let mut push_run =
        |template: &str, organisation: Option<&str>, published: bool, archived: bool| -> String {
            let id = random_uuid();
            runs.push(RunSpec {
                id: id.clone(),
                template: template.to_owned(),
                organisation: organisation.map(str::to_owned),
                published,
                archived,
            });
            id
        };

    let own_run = push_run(&own, Some(&company), true, false);
    let own_shared_run = push_run(&shared, Some(&company), true, false);
    let other_run = push_run(&shared, Some(&other), true, false);
    let _unpublished = push_run(&own, Some(&company), false, false);
    let _archived = push_run(&own, Some(&company), true, true);
    let before_run = push_run(&own, Some(&company), true, false);
    let after_run = push_run(&own, Some(&company), true, false);

    let mut sessions: Vec<SessionSpec> = runs[..runs.len() - 2]
        .iter()
        .map(|r| SessionSpec {
            id: random_uuid(),
            course: r.id.clone(),
            from: "2091-03-25T14:00:00Z".to_owned(),
            to: "2091-03-25T15:00:00Z".to_owned(),
        })
        .collect();

    let overlapping = random_uuid();
    sessions.push(SessionSpec {
        id: overlapping.clone(),
        course: own_run.clone(),
        from: "2091-03-24T23:30:00Z".to_owned(),
        to: "2091-03-25T00:30:00Z".to_owned(),
    });
    sessions.push(SessionSpec {
        id: random_uuid(),
        course: before_run.clone(),
        from: "2091-03-24T23:00:00Z".to_owned(),
        to: WINDOW_FROM.to_owned(),
    });
    sessions.push(SessionSpec {
        id: random_uuid(),
        course: after_run.clone(),
        from: WINDOW_TO.to_owned(),
        to: "2091-03-27T01:00:00Z".to_owned(),
    });

    let mut admin_ids: Vec<String> = runs
        .iter()
        .filter(|r| r.published && !r.archived && r.id != before_run && r.id != after_run)
        .map(|r| r.id.clone())
        .collect();
    admin_ids.sort();

    let mut company_ids = vec![own_run.clone(), own_shared_run.clone()];
    company_ids.sort();

    let run_values = runs
        .iter()
        .map(|r| {
            let org_sql = r
                .organisation
                .as_deref()
                .map_or_else(|| "null".to_owned(), q);
            let arch_sql = if r.archived { "now()" } else { "null" };
            format!(
                "({},{},{org_sql},{},{arch_sql})",
                q(&r.id),
                q(&r.template),
                r.published,
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    let session_values = sessions
        .iter()
        .map(|s| {
            format!(
                "({},{},{},{})",
                q(&s.id),
                q(&s.course),
                q(&s.from),
                q(&s.to)
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    let seed = format!(
        "begin;\n          insert into public.organisations(id,name) values\n            ({},'Fictional calendar company'),({},'Fictional other company');\n          insert into public.client_organisation_memberships(user_id,organisation_id)\n            values ({},{});\n          insert into public.course_templates(id,title,owner_organisation_id) values\n            ({},'Fictional shared template',null),({},'Fictional owned template',{});\n          insert into public.topics(id,label_de,label_en,kind)\n            values ({},{},'Fictional calendar topic','topic');\n          insert into public.course_template_topics(template_id,topic_id) values ({},{});\n          insert into public.course_runs(id,template_id,organisation_id,published,archived_at)\n            values {run_values};\n          insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n            values {session_values};\n          commit;",
        q(&company),
        q(&other),
        q(client_id),
        q(&company),
        q(&shared),
        q(&own),
        q(&company),
        q(&topic),
        q(&format!("Kalender {topic}")),
        q(&own),
        q(&topic),
    );

    let revoke = format!(
        "delete from public.client_organisation_memberships\n            where user_id={} and organisation_id={}",
        q(client_id),
        q(&company),
    );

    CalendarFixture {
        admin_ids,
        company_ids,
        own_run,
        own_shared_run,
        other_run,
        unowned_run: runs[0].id.clone(),
        topic,
        overlapping,
        revoke,
        seed,
    }
}

fn item_ids(items: &Value) -> Vec<String> {
    items
        .as_array()
        .expect("items array")
        .iter()
        .map(|row| row["id"].as_str().expect("row id").to_owned())
        .collect()
}

fn string_array(val: &Value) -> Vec<String> {
    val.as_array()
        .expect("json string array")
        .iter()
        .map(|v| v.as_str().expect("string item").to_owned())
        .collect()
}

async fn fetch_page(db: &TestDatabase, who: &str, after: Option<&str>) -> Result<Value, QaError> {
    let from = q(WINDOW_FROM);
    let to = q(WINDOW_TO);
    let after_sql = after.map_or_else(|| "null".to_owned(), q);
    db.actor_json(
        who,
        &format!("select public.calendar_course_runs(\n        {from},{to},{after_sql})"),
    )
    .await
}

async fn fetch_old_ids(db: &TestDatabase, who: &str) -> Result<Vec<String>, QaError> {
    let from = q(WINDOW_FROM);
    let to = q(WINDOW_TO);
    let val = db
        .actor_json(
            who,
            &format!(
                "select coalesce(jsonb_agg(run.id order by run.id),'[]'::jsonb)\n      from public.course_runs run where run.published and run.archived_at is null and exists (\n        select from public.course_sessions session where session.course_run_id=run.id\n        and session.starts_at<{to} and session.ends_at>{from})"
            ),
        )
        .await?;
    Ok(string_array(&val))
}

#[tokio::test]
async fn db_calendar_course_window() {
    if !qa::require_portal_test_mode("db_calendar_course_window") {
        return;
    }

    with_default_test_database("calendar_course_window", |db| async move {
        let admin = random_uuid();
        let client = random_uuid();
        let lecturer = random_uuid();
        let fixture = course_calendar_fixture(&client);

        db.sql(&format!(
            "insert into auth.users(id,email) values\n        ({},'calendar-window-admin@example.invalid'),\n        ({},'calendar-window-company@example.invalid'),\n        ({},'calendar-window-lecturer@example.invalid');\n      insert into public.user_roles(user_id,role) values\n        ({},'admin'),({},'client'),({},'lecturer');\n      {}",
            q(&admin),
            q(&client),
            q(&lecturer),
            q(&admin),
            q(&client),
            q(&lecturer),
            fixture.seed,
        ))
        .await?;

        let first = fetch_page(&db, &admin, None).await?;
        let first_items = first["items"].as_array().expect("first items");
        assert_eq!(first_items.len(), 250);
        let first_last_id = first_items.last().expect("non-empty")["id"]
            .as_str()
            .expect("last id");
        assert_eq!(first["next_after"].as_str(), Some(first_last_id));

        let second = fetch_page(&db, &admin, first["next_after"].as_str()).await?;
        let second_items = second["items"].as_array().expect("second items");
        assert_eq!(second_items.len(), 1);
        assert!(second["next_after"].is_null());

        let exact_tail = fetch_page(&db, &admin, first_items[0]["id"].as_str()).await?;
        assert!(
            exact_tail["next_after"].is_null(),
            "Exactly 250 remaining rows end the scan"
        );

        let mut admin_rows = first_items.clone();
        admin_rows.extend(second_items.iter().cloned());
        let admin_row_ids: Vec<String> = admin_rows
            .iter()
            .map(|r| r["id"].as_str().expect("id").to_owned())
            .collect();
        assert_eq!(admin_row_ids, fixture.admin_ids);
        assert_eq!(admin_row_ids, fetch_old_ids(&db, &admin).await?);

        let unowned = admin_rows
            .iter()
            .find(|r| r["id"].as_str() == Some(fixture.unowned_run.as_str()))
            .expect("unowned run in admin rows");
        assert!(unowned["organisations"].is_null());

        let company = fetch_page(&db, &client, None).await?;
        assert!(company["next_after"].is_null());
        assert_eq!(item_ids(&company["items"]), fixture.company_ids);
        assert_eq!(item_ids(&company["items"]), fetch_old_ids(&db, &client).await?);

        let own = company["items"]
            .as_array()
            .expect("company items")
            .iter()
            .find(|r| r["id"].as_str() == Some(fixture.own_run.as_str()))
            .expect("own run in company items");
        assert_eq!(
            own["course_sessions"].as_array().expect("sessions").len(),
            2
        );
        assert_eq!(
            own["course_sessions"][0]["id"].as_str(),
            Some(fixture.overlapping.as_str())
        );
        assert_eq!(
            own["course_templates"]["course_template_topics"][0]["topics"]["id"].as_str(),
            Some(fixture.topic.as_str())
        );
        assert_eq!(
            own["organisations"]["name"].as_str(),
            Some("Fictional calendar company")
        );

        let internal = db
            .sql("select edition from private.installation_identity")
            .await?
            == "internal";
        if internal {
            let own_shared = company["items"]
                .as_array()
                .expect("company items")
                .iter()
                .find(|r| r["id"].as_str() == Some(fixture.own_shared_run.as_str()))
                .expect("own shared run in company items");
            assert!(own_shared["course_templates"].is_null());
        }

        let exclusive_template = random_uuid();
        db.sql(&format!(
            "insert into public.course_templates(id, title)\n    values ({}, 'Fictional template used by one company');\n    insert into public.course_runs(template_id, organisation_id)\n    select {}, organisation_id from public.course_runs where id={}",
            q(&exclusive_template),
            q(&exclusive_template),
            q(&fixture.own_run),
        ))
        .await?;
        let owned_template_stmt = format!(
            "select id from public.course_templates where id={}",
            q(&exclusive_template)
        );
        assert_eq!(
            db.actor(&client, &owned_template_stmt).await?,
            exclusive_template
        );
        db.sql(&format!(
            "insert into public.course_runs(template_id, organisation_id)\n    values ({}, null)",
            q(&exclusive_template)
        ))
        .await?;
        if internal {
            assert_eq!(
                db.actor(&client, &owned_template_stmt).await?,
                "",
                "A run without a company prevents exclusive shared-template access"
            );
        }
        println!(
            "PASS Course calendar preserves half-open overlap, nullable metadata and the previous scoped rows across cursor pages"
        );

        assert_eq!(
            db.actor(
                &lecturer,
                &format!(
                    "select count(*) from public.course_sessions\n        where course_run_id={}",
                    q(&fixture.other_run)
                ),
            )
            .await?,
            if internal { "0" } else { "1" }
        );
        let lecturer_page = fetch_page(&db, &lecturer, None).await?;
        let lecturer_ids = item_ids(&lecturer_page["items"]);
        assert_eq!(lecturer_ids, fetch_old_ids(&db, &lecturer).await?);
        assert_eq!(
            lecturer_page["items"].as_array().expect("items"),
            &Vec::<Value>::new(),
            "Session access alone cannot disclose a course customer"
        );

        db.sql(&format!(
            "insert into public.client_organisation_memberships(user_id, organisation_id)\n    select {}, organisation_id from public.course_runs where id={}",
            q(&client),
            q(&fixture.other_run),
        ))
        .await?;
        let expected_after_add = if internal {
            Vec::new()
        } else {
            let mut ids = fixture.company_ids.clone();
            ids.push(fixture.other_run.clone());
            ids.sort();
            ids
        };
        assert_eq!(
            item_ids(&fetch_page(&db, &client, None).await?["items"]),
            expected_after_add,
            "An internal company-only calendar keeps the single-tenant catalogue rule"
        );

        db.sql(&format!(
            "delete from public.client_organisation_memberships\n    where user_id={} and organisation_id=(select organisation_id from public.course_runs where id={})",
            q(&client),
            q(&fixture.other_run),
        ))
        .await?;
        db.sql(&fixture.revoke).await?;
        assert_eq!(
            fetch_page(&db, &client, None).await?,
            json!({ "items": [], "next_after": null })
        );

        db.sql(&format!(
            "insert into public.user_roles(user_id, role) values ({}, 'admin')",
            q(&client)
        ))
        .await?;
        assert_eq!(
            fetch_page(&db, &client, None).await?,
            first,
            "A company role does not narrow the actor's independent administrative access"
        );

        let from = q(WINDOW_FROM);
        let to = q(WINDOW_TO);
        for bad_stmt in [
            format!("select public.calendar_course_runs({to},{from})"),
            format!("select public.calendar_course_runs({from},'infinity')"),
            format!("select public.calendar_course_runs({from},'2092-01-01T00:00:00Z')"),
        ] {
            let err = db
                .actor(&admin, &bad_stmt)
                .await
                .expect_err("expected 22023 for invalid range");
            assert!(err.matches("22023"), "{err}");
        }
        let anon_err = db
            .sql(&format!(
                "begin;set local role anon;select public.calendar_course_runs({from},{to});commit;"
            ))
            .await
            .expect_err("expected 42501 for anon");
        assert!(anon_err.matches("42501"), "{anon_err}");

        println!(
            "PASS Course calendar checks current membership and range bounds under the authenticated caller"
        );
        Ok(())
    })
    .await
    .expect("db_calendar_course_window failed");
}

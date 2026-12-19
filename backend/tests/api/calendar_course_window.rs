//! Ported from `scripts/calendar-course-window-api-check.mjs` and
//! `scripts/testing/calendar-course-window-fixture.mjs`.
//! Compares the real REST embeds with the authenticated GET cursor RPC.

use crate::qa::api::{TestActor, checked, with_api_fixture};
use crate::qa::db::q;
use crate::qa::require_portal_test_mode;
use crate::qa::util::{QaError, random_uuid};
use reqwest::Method;
use serde_json::{Value, json};
use std::sync::Arc;

const WINDOW_FROM: &str = "2091-03-25T00:00:00Z";
const WINDOW_TO: &str = "2091-03-27T00:00:00Z";

struct CalendarRunRow {
    id: String,
    template: String,
    organisation: Option<String>,
    published: bool,
    archived: bool,
}

struct CalendarSessionRow {
    id: String,
    course: String,
    from: &'static str,
    to: &'static str,
}

struct CourseCalendarFixtureData {
    admin_ids: Vec<String>,
    company_ids: Vec<String>,
    revoke: String,
    trim_filler: String,
    seed: String,
    cleanup: String,
}

fn build_course_calendar_fixture(client_id: &str) -> CourseCalendarFixtureData {
    let company = random_uuid();
    let other = random_uuid();
    let shared = random_uuid();
    let own = random_uuid();
    let topic = random_uuid();

    let mut runs: Vec<CalendarRunRow> = (0..248)
        .map(|_| CalendarRunRow {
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
            runs.push(CalendarRunRow {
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
    let _other_run = push_run(&shared, Some(&other), true, false);
    let _unpublished_run = push_run(&own, Some(&company), false, false);
    let _archived_run = push_run(&own, Some(&company), true, true);
    let before_run = push_run(&own, Some(&company), true, false);
    let after_run = push_run(&own, Some(&company), true, false);

    let mut sessions: Vec<CalendarSessionRow> = runs[..runs.len() - 2]
        .iter()
        .map(|r| CalendarSessionRow {
            id: random_uuid(),
            course: r.id.clone(),
            from: "2091-03-25T14:00:00Z",
            to: "2091-03-25T15:00:00Z",
        })
        .collect();

    sessions.push(CalendarSessionRow {
        id: random_uuid(),
        course: own_run.clone(),
        from: "2091-03-24T23:30:00Z",
        to: "2091-03-25T00:30:00Z",
    });
    sessions.push(CalendarSessionRow {
        id: random_uuid(),
        course: before_run.clone(),
        from: "2091-03-24T23:00:00Z",
        to: WINDOW_FROM,
    });
    sessions.push(CalendarSessionRow {
        id: random_uuid(),
        course: after_run.clone(),
        from: WINDOW_TO,
        to: "2091-03-27T01:00:00Z",
    });

    let run_values = runs
        .iter()
        .map(|r| {
            let org_sql = r
                .organisation
                .as_deref()
                .map_or_else(|| "null".to_owned(), q);
            let archived_sql = if r.archived { "now()" } else { "null" };
            format!(
                "({},{},{},{},{})",
                q(&r.id),
                q(&r.template),
                org_sql,
                r.published,
                archived_sql
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    let session_values = sessions
        .iter()
        .map(|s| format!("({},{},{},{})", q(&s.id), q(&s.course), q(s.from), q(s.to)))
        .collect::<Vec<_>>()
        .join(",");

    let run_ids = runs.iter().map(|r| q(&r.id)).collect::<Vec<_>>().join(",");

    let mut admin_ids: Vec<String> = runs
        .iter()
        .filter(|r| r.published && !r.archived && r.id != before_run && r.id != after_run)
        .map(|r| r.id.clone())
        .collect();
    admin_ids.sort();

    let mut company_ids = vec![own_run, own_shared_run];
    company_ids.sort();

    let topic_label_de = format!("Kalender {topic}");

    let revoke = format!(
        "delete from public.client_organisation_memberships\n            where user_id={} and organisation_id={}",
        q(client_id),
        q(&company)
    );

    let seed = format!(
        "begin;\n\
          insert into public.organisations(id,name) values\n\
            ({},'Fictional calendar company'),({},'Fictional other company');\n\
          insert into public.client_organisation_memberships(user_id,organisation_id)\n\
            values ({},{});\n\
          insert into public.course_templates(id,title,owner_organisation_id) values\n\
            ({},'Fictional shared template',null),({},'Fictional owned template',{});\n\
          insert into public.topics(id,label_de,label_en,kind)\n\
            values ({},{},'Fictional calendar topic','topic');\n\
          insert into public.course_template_topics(template_id,topic_id) values ({},{});\n\
          insert into public.course_runs(id,template_id,organisation_id,published,archived_at)\n\
            values {run_values};\n\
          insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n\
            values {session_values};\n\
          commit;",
        q(&company),
        q(&other),
        q(client_id),
        q(&company),
        q(&shared),
        q(&own),
        q(&company),
        q(&topic),
        q(&topic_label_de),
        q(&own),
        q(&topic),
    );

    let cleanup = format!(
        "begin;\n\
          delete from public.course_sessions where course_run_id in ({run_ids});\n\
          delete from public.course_runs where id in ({run_ids});\n\
          delete from public.client_organisation_memberships where user_id={} and organisation_id={};\n\
          delete from public.course_templates where id in ({},{});\n\
          delete from public.topics where id={};\n\
          delete from public.organisations where id in ({},{});\n\
          commit;",
        q(client_id),
        q(&company),
        q(&own),
        q(&shared),
        q(&topic),
        q(&company),
        q(&other),
    );

    let filler_ids = runs[1..248]
        .iter()
        .map(|r| q(&r.id))
        .collect::<Vec<_>>()
        .join(",");
    let trim_filler = format!(
        "begin;\n\
          delete from public.course_sessions where course_run_id in ({filler_ids});\n\
          delete from public.course_runs where id in ({filler_ids});\n\
          commit;\n\
          analyze public.course_runs, public.course_sessions;"
    );

    CourseCalendarFixtureData {
        admin_ids,
        company_ids,
        revoke,
        trim_filler,
        seed,
        cleanup,
    }
}

/// Old PostgREST embeds do not order the nested arrays. Compare by stable identities.
fn ordered(rows: &Value) -> Value {
    let arr = rows.as_array().expect("rows must be a JSON array");
    let sorted: Vec<Value> = arr
        .iter()
        .map(|row| {
            let mut obj = row.as_object().expect("row must be an object").clone();
            if let Some(lecturers) = obj.remove("lecturers") {
                assert!(lecturers.is_array(), "enriched lecturers must be an array");
            }
            obj.remove("time_zone");
            if let Some(sessions) = obj.get_mut("course_sessions").and_then(Value::as_array_mut) {
                sessions.sort_by(|a, b| {
                    let ka = a.get("id").and_then(Value::as_str).unwrap_or("");
                    let kb = b.get("id").and_then(Value::as_str).unwrap_or("");
                    ka.cmp(kb)
                });
            }
            if let Some(templates) = obj
                .get_mut("course_templates")
                .and_then(Value::as_object_mut)
                && let Some(topics) = templates
                    .get_mut("course_template_topics")
                    .and_then(Value::as_array_mut)
            {
                topics.sort_by(|a, b| {
                    let ka = a
                        .get("topics")
                        .and_then(|t| t.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let kb = b
                        .get("topics")
                        .and_then(|t| t.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    ka.cmp(kb)
                });
            }
            Value::Object(obj)
        })
        .collect();
    Value::Array(sorted)
}

async fn previous_direct_rest(who: &TestActor, start: usize) -> Result<Value, QaError> {
    let select_cols = concat!(
        "id,template_id,organisation_id,course_sessions!inner(id,starts_at,ends_at),",
        "course_templates(title,course_template_topics(topics(id,label_de,label_en))),organisations(name)"
    );
    let mut rows = Vec::new();
    let mut fetched = 0usize;
    while fetched < 250 {
        let page_limit = (250 - fetched).min(50);
        let qs = form_urlencoded::Serializer::new(String::new())
            .append_pair("select", select_cols)
            .append_pair("published", "eq.true")
            .append_pair("archived_at", "is.null")
            .append_pair("course_sessions.starts_at", &format!("lt.{WINDOW_TO}"))
            .append_pair("course_sessions.ends_at", &format!("gt.{WINDOW_FROM}"))
            .append_pair("order", "id.asc")
            .append_pair("offset", &(start + fetched).to_string())
            .append_pair("limit", &page_limit.to_string())
            .finish();
        let path = format!("/rest/v1/course_runs?{qs}");
        let page = checked(
            who.client
                .request_json(Method::GET, &path, None, None, None)
                .await?,
            "Previous direct calendar REST shape",
        )?;
        let Some(page_rows) = page.as_array() else {
            return Err(QaError::new("expected JSON array from course_runs REST"));
        };
        let count = page_rows.len();
        rows.extend(page_rows.iter().cloned());
        fetched += count;
        if count < page_limit {
            break;
        }
    }
    Ok(Value::Array(rows))
}

async fn calendar_page(who: &TestActor, after: Option<&str>) -> Result<Value, QaError> {
    let mut params = vec![("p_from", WINDOW_FROM), ("p_to", WINDOW_TO)];
    if let Some(after_id) = after {
        params.push(("p_after_id", after_id));
    }
    checked(
        who.client.rpc_get("calendar_course_runs", &params).await?,
        "Authenticated calendar GET cursor",
    )
}

#[tokio::test]
async fn api_calendar_course_window() {
    if !require_portal_test_mode("api_calendar_course_window") {
        return;
    }

    with_api_fixture(|fixture| async move {
        let admin = fixture.actor("calendar-course-admin", "admin").await?;
        let client = fixture.actor("calendar-course-company", "client").await?;
        let lecturer = fixture
            .actor("calendar-course-lecturer", "lecturer")
            .await?;

        let cal = build_course_calendar_fixture(&client.id);
        {
            let cleanup_fixture = Arc::clone(&fixture);
            let cleanup_sql = cal.cleanup.clone();
            fixture.defer(async move {
                cleanup_fixture.sql(&cleanup_sql).await?;
                Ok(())
            });
        }
        fixture.sql(&cal.seed).await?;
        fixture
            .sql("analyze public.course_runs, public.course_sessions, public.course_templates, public.organisations, public.profiles, public.user_roles;")
            .await?;

        let first = calendar_page(&admin, None).await?;
        let first_next_after = first["next_after"].as_str().map(str::to_owned);
        let second = calendar_page(&admin, first_next_after.as_deref()).await?;

        let first_items = first["items"].as_array().expect("first.items array");
        let second_items = second["items"].as_array().expect("second.items array");
        assert_eq!(first_items.len(), 250);
        assert_eq!(
            first["next_after"],
            first_items.last().expect("first page non-empty")["id"]
        );
        assert_eq!(second_items.len(), 1);
        assert_eq!(second["next_after"], Value::Null);

        assert_eq!(
            ordered(&first["items"]),
            ordered(&previous_direct_rest(&admin, 0).await?)
        );
        assert_eq!(
            ordered(&second["items"]),
            ordered(&previous_direct_rest(&admin, 250).await?)
        );

        let all_ids: Vec<String> = first_items
            .iter()
            .chain(second_items.iter())
            .map(|row| row["id"].as_str().expect("row id").to_owned())
            .collect();
        assert_eq!(all_ids, cal.admin_ids);

        let company = calendar_page(&client, None).await?;
        assert_eq!(company["next_after"], Value::Null);
        let company_item_ids: Vec<String> = company["items"]
            .as_array()
            .expect("company.items array")
            .iter()
            .map(|row| row["id"].as_str().expect("row id").to_owned())
            .collect();
        assert_eq!(company_item_ids, cal.company_ids);
        let lecturer_page = calendar_page(&lecturer, None).await?;
        assert_eq!(lecturer_page["items"], json!([]));

        // PostgREST direct REST embeds trigger nested RLS subplans per row for
        // non-staff roles; trim identical anonymous filler runs after verifying
        // all 255 rows via calendar_course_runs so all 8 distinct run shapes
        // stay well inside authenticated's 8s statement_timeout.
        fixture.sql(&cal.trim_filler).await?;

        assert_eq!(
            ordered(&company["items"]),
            ordered(&previous_direct_rest(&client, 0).await?)
        );
        assert_eq!(
            lecturer_page["items"],
            previous_direct_rest(&lecturer, 0).await?
        );

        fixture.sql(&cal.revoke).await?;
        assert_eq!(
            calendar_page(&client, None).await?,
            json!({ "items": [], "next_after": Value::Null })
        );

        println!("PASS Course calendar GET pages preserve scoped and nullable PostgREST embeds");
        Ok(())
    })
    .await
    .expect("api_calendar_course_window failed");
}

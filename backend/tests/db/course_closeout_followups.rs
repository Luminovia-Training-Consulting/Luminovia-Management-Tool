//! Ported from `scripts/course-closeout-followups-db-tests.mjs`.
//! Exercise the real closeout queue with owned fictional PostgreSQL records.

use serde_json::{Value, json};
use std::collections::BTreeSet;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn rpc(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select public.{expression}"))
        .await
}

async fn list_followups(
    db: &TestDatabase,
    who: &str,
    before_at: &str,
    before_id: &str,
    limit: i64,
) -> Result<Value, QaError> {
    rpc(
        db,
        who,
        &format!("course_closeout_followups({before_at},{before_id},{limit})"),
    )
    .await
}

async fn set_premium(
    db: &TestDatabase,
    admin: &str,
    company: &str,
    enabled: bool,
    version: i64,
) -> Result<Value, QaError> {
    rpc(
        db,
        admin,
        &format!(
            "set_company_premium({},{enabled},{version},{})",
            q(company),
            q(&random_uuid()),
        ),
    )
    .await
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[tokio::test]
async fn db_course_closeout_followups() {
    if !qa::require_portal_test_mode("db_course_closeout_followups") {
        return;
    }

    with_default_test_database("course_closeout_followups", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let peer = random_uuid();
        let learner = random_uuid();
        let company = random_uuid();
        let run = random_uuid();
        let template = random_uuid();
        let session = random_uuid();

        let roles = [
            (&admin, "admin"),
            (&manager, "management"),
            (&peer, "management"),
            (&learner, "participant"),
        ];
        let users_values = roles
            .iter()
            .map(|&(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@closeout-fixture.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = roles
            .iter()
            .map(|&(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values\n      {users_values};\n    insert into public.user_roles(user_id,role) values\n      {roles_values};\n    insert into public.organisations(id,name) values ({},'Fictional provider');\n    insert into public.course_templates(id,title) values ({},'Fictional course');\n    insert into public.course_runs(id,template_id,organisation_id,published) values ({},{},{},true);\n  ",
            q(&company),
            q(&template),
            q(&run),
            q(&template),
            q(&company),
        ))
        .await?;

        set_premium(&db, &admin, &company, true, 0).await?;

        db.sql(&format!(
            "\n    insert into public.course_sessions(id,course_run_id,starts_at,ends_at)\n    values ({},{},now()-interval '5 days',now()-interval '4 days');\n    insert into public.course_enrolments(course_run_id,user_id,enrolled_by) values ({},{},{});\n    insert into private.course_submission_settings values ({},true);\n    insert into private.course_timed_exams(run_id,title,visible_from,starts_at,ends_at,pass_percent)\n    values ({},'Fictional exam',now()-interval '6 days',now()-interval '4 days',now()-interval '3 days',60);\n  ",
            q(&session),
            q(&run),
            q(&run),
            q(&learner),
            q(&admin),
            q(&run),
            q(&run),
        ))
        .await?;

        let unrelated_task = json!({
            "title": "Unrelated operation",
            "description": "Private test metadata",
            "scope": "operations",
            "state": "open",
            "due_at": null,
            "time_zone": "Europe/Berlin",
            "assignee_id": manager,
            "source_message_id": null,
        });
        let task = rpc(
            &db,
            &admin,
            &format!(
                "save_work_task(null,{}::jsonb,0,{})",
                q(&unrelated_task.to_string()),
                q(&random_uuid()),
            ),
        )
        .await?;
        let task_id = task["id"].as_str().expect("task id");

        assert_eq!(
            list_followups(&db, &admin, "null", "null", 30).await?,
            json!({ "items": [], "next_cursor": null })
        );

        let reviewed = rpc(&db, &admin, &format!("course_closeout({})", q(&run))).await?;
        let review_token = reviewed["review_token"].as_str().expect("review_token");
        let assignees = json!({
            "attendance": manager,
            "grade": peer,
            "submission": manager,
        });
        let closed = rpc(
            &db,
            &admin,
            &format!(
                "confirm_course_closeout({},{},{}::jsonb)",
                q(&run),
                q(review_token),
                q(&assignees.to_string()),
            ),
        )
        .await?;

        let attendance = closed["followups"]["attendance"]["task_id"]
            .as_str()
            .expect("attendance task_id")
            .to_owned();
        let grade = closed["followups"]["grade"]["task_id"]
            .as_str()
            .expect("grade task_id")
            .to_owned();
        let submission = closed["followups"]["submission"]["task_id"]
            .as_str()
            .expect("submission task_id")
            .to_owned();
        let mut expected = vec![attendance.clone(), grade.clone(), submission.clone()];
        expected.sort();
        expected.reverse();

        let visible = list_followups(&db, &admin, "null", "null", 30).await?;
        let visible_items = visible["items"].as_array().expect("visible items array");
        let visible_ids: Vec<String> = visible_items
            .iter()
            .map(|item| item["id"].as_str().expect("item id").to_owned())
            .collect();
        assert_eq!(visible_ids, expected);
        assert!(
            visible_items
                .iter()
                .all(|item| item["course_title"] == "Fictional course" && item["state"] == "open")
        );
        assert!(!visible_items.iter().any(|item| item["id"].as_str() == Some(task_id)));

        let mut item_keys: Vec<&str> = visible_items[0]
            .as_object()
            .expect("item[0] object")
            .keys()
            .map(String::as_str)
            .collect();
        item_keys.sort();
        assert_eq!(
            item_keys,
            vec![
                "course_title",
                "due_at",
                "id",
                "state",
                "time_zone",
                "title",
            ]
        );
        assert_eq!(visible["next_cursor"], Value::Null);

        let expected_in_clause = expected
            .iter()
            .map(|id| q(id))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(
            db.sql(&format!(
                "select count(distinct created_at) from private.work_tasks where id in ({expected_in_clause})"
            ))
            .await?,
            "1"
        );

        let mut ids = Vec::new();
        let mut page = list_followups(&db, &admin, "null", "null", 1).await?;
        loop {
            let items = page["items"].as_array().expect("page items");
            assert_eq!(items.len(), 1);
            let item_id = items[0]["id"].as_str().expect("page item id").to_owned();
            ids.push(item_id.clone());
            if page["next_cursor"].is_null() {
                break;
            }
            assert_eq!(page["next_cursor"]["id"].as_str(), Some(item_id.as_str()));
            assert!(
                ids.len() < 3,
                "Cursor must advance even though timestamps tie"
            );
            let cursor_at = page["next_cursor"]["at"]
                .as_str()
                .expect("next_cursor.at");
            let cursor_id = page["next_cursor"]["id"]
                .as_str()
                .expect("next_cursor.id");
            page = list_followups(&db, &admin, &q(cursor_at), &q(cursor_id), 1).await?;
        }
        assert_eq!(ids, expected);

        assert_err_matches(
            list_followups(&db, &learner, "null", "null", 30).await,
            "42501",
        );
        assert_err_matches(
            list_followups(&db, &admin, "null", &q(&attendance), 30).await,
            "22023",
        );
        assert_err_matches(
            list_followups(&db, &admin, &q("infinity"), &q(&attendance), 30).await,
            "22023",
        );
        assert_err_matches(
            list_followups(&db, &admin, "null", "null", 101).await,
            "22023",
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.course_closeout_followups(timestamptz,uuid,integer)','execute')",
            )
            .await?,
            "f"
        );
        println!(
            "PASS Confirmed course follow-ups exclude unrelated operations and page timestamp ties without leaking extra fields"
        );

        // Distinguish course management permission from the blanket operational task view.
        db.sql(
            "delete from public.role_permissions where role='management' and permission='jobs.manage'",
        )
        .await?;
        let manager_items = list_followups(&db, &manager, "null", "null", 30).await?;
        let manager_ids: BTreeSet<String> = manager_items["items"]
            .as_array()
            .expect("manager items")
            .iter()
            .map(|item| item["id"].as_str().expect("item id").to_owned())
            .collect();
        assert_eq!(
            manager_ids,
            BTreeSet::from([attendance.clone(), submission.clone()])
        );

        let peer_items = list_followups(&db, &peer, "null", "null", 30).await?;
        let peer_ids: Vec<String> = peer_items["items"]
            .as_array()
            .expect("peer items")
            .iter()
            .map(|item| item["id"].as_str().expect("item id").to_owned())
            .collect();
        assert_eq!(peer_ids, vec![grade.clone()]);

        assert_err_matches(
            rpc(
                &db,
                &manager,
                &format!("course_closeout_followup({})", q(&grade)),
            )
            .await,
            "42501",
        );
        let details = rpc(
            &db,
            &manager,
            &format!("course_closeout_followup({})", q(&attendance)),
        )
        .await?;
        let details_version = details["version"].as_i64().expect("details version");
        let progress = rpc(
            &db,
            &manager,
            &format!(
                "set_course_closeout_followup_state({},'doing',{details_version})",
                q(&attendance),
            ),
        )
        .await?;
        let doing_list = list_followups(&db, &manager, "null", "null", 30).await?;
        let doing_item = doing_list["items"]
            .as_array()
            .expect("doing list items")
            .iter()
            .find(|item| item["id"].as_str() == Some(attendance.as_str()))
            .expect("attendance followup item");
        assert_eq!(doing_item["state"], "doing");

        let progress_version = progress["version"].as_i64().expect("progress version");
        rpc(
            &db,
            &manager,
            &format!(
                "set_course_closeout_followup_state({},'done',{progress_version})",
                q(&attendance),
            ),
        )
        .await?;
        let remaining_items = list_followups(&db, &manager, "null", "null", 30).await?;
        let remaining_ids: Vec<String> = remaining_items["items"]
            .as_array()
            .expect("remaining items")
            .iter()
            .map(|item| item["id"].as_str().expect("item id").to_owned())
            .collect();
        assert_eq!(remaining_ids, vec![submission.clone()]);

        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&peer)
        ))
        .await?;
        assert_err_matches(
            list_followups(&db, &peer, "null", "null", 30).await,
            "42501",
        );
        db.sql(
            "delete from public.role_permissions where role='management' and permission='courses.manage'",
        )
        .await?;
        assert_err_matches(
            list_followups(&db, &manager, "null", "null", 30).await,
            "42501",
        );
        println!(
            "PASS Current task authority and active course management are required, and completed tasks leave the queue"
        );

        set_premium(&db, &admin, &company, false, 1).await?;
        assert_eq!(
            list_followups(&db, &admin, "null", "null", 30).await?,
            json!({ "items": [], "next_cursor": null })
        );
        assert_err_matches(
            rpc(
                &db,
                &admin,
                &format!("course_closeout_followup({})", q(&submission)),
            )
            .await,
            "42501",
        );
        set_premium(&db, &admin, &company, true, 2).await?;
        assert_eq!(
            list_followups(&db, &admin, "null", "null", 30).await?["items"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );
        db.sql(&format!(
            "update public.course_runs set archived_at=clock_timestamp() where id={}",
            q(&run)
        ))
        .await?;
        assert_eq!(
            list_followups(&db, &admin, "null", "null", 30).await?,
            json!({ "items": [], "next_cursor": null })
        );
        assert_err_matches(
            rpc(
                &db,
                &admin,
                &format!("course_closeout_followup({})", q(&submission)),
            )
            .await,
            "42501",
        );
        println!(
            "PASS Company LMS downgrade and course archiving remove access from the queue and detail"
        );

        Ok(())
    })
    .await
    .expect("db_course_closeout_followups failed");
}

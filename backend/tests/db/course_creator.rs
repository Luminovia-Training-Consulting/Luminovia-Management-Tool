//! Ported from `scripts/course-creator-db-tests.mjs`.
//! Exercise the actual RPC permissions, revisions and all-or-nothing course creation.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_company_fixture;
use crate::qa::util::random_uuid;

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn read_drafts(db: &TestDatabase, who: &str, id: Option<&str>) -> Result<Value, QaError> {
    let id_sql = id.map(q).unwrap_or_else(|| "null".to_owned());
    db.actor_json(
        who,
        &format!("select public.course_creator_drafts({id_sql})"),
    )
    .await
}

async fn draft_action(
    db: &TestDatabase,
    who: &str,
    requested: &str,
    id: &str,
    revision: i64,
    body: &Value,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "select public.course_creator_draft_action({},{},{revision},{}::jsonb)",
            q(requested),
            q(id),
            q(&body.to_string()),
        ),
    )
    .await
}

#[tokio::test]
async fn db_course_creator() {
    if !qa::require_portal_test_mode("db_course_creator") {
        return;
    }

    with_default_test_database("course_creator", |db| async move {
        let owner = random_uuid();
        let other = random_uuid();
        let learner = random_uuid();
        let org = random_uuid();
        let draft = random_uuid();
        let copy = random_uuid();

        let users_sql = [&owner, &other, &learner]
            .iter()
            .map(|id| format!("({},{} ,now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at)
    values {users_sql};
    insert into public.user_roles(user_id,role) values
      ({},'admin'),({},'admin'),({},'participant');
    insert into public.organisations(id,name) values ({},'Fictional training organisation');
  ",
            q(&owner),
            q(&other),
            q(&learner),
            q(&org),
        ))
        .await?;

        let snapshot = json!({
            "run": {
                "template_id": "",
                "organisation_id": org,
                "time_zone": "Australia/Brisbane",
                "delivery_type": "online",
                "venue": "",
                "archived": false,
                "sessions": [{ "starts_at": "", "ends_at": "" }],
            },
            "content": {
                "title": "Fictional creator course",
                "description": "",
                "syllabus": "",
                "prerequisites": "",
                "topic_ids": [],
                "archived": false,
            },
        });

        assert_err_matches(read_drafts(&db, &learner, None).await, "42501");
        assert_eq!(
            draft_action(&db, &owner, "save", &draft, 0, &snapshot).await?["revision"],
            1
        );
        assert_eq!(
            draft_action(&db, &owner, "save", &draft, 0, &snapshot).await?["revision"],
            1,
            "transport retry retains revision"
        );
        assert_eq!(read_drafts(&db, &other, Some(&draft)).await?, json!([]));
        assert_eq!(
            read_drafts(&db, &owner, None).await?[0]["payload"],
            Value::Null,
            "listing does not expose full payload"
        );
        assert_eq!(
            read_drafts(&db, &owner, Some(&draft)).await?[0]["payload"],
            snapshot
        );
        assert_err_matches(
            draft_action(&db, &other, "save", &draft, 0, &snapshot).await,
            "42501",
        );
        assert_err_matches(
            db.actor(&owner, "select * from private.course_creator_drafts")
                .await,
            "42501",
        );

        let mut changed = snapshot.clone();
        changed["content"]["title"] = json!("Fictional revised title");
        assert_eq!(
            draft_action(&db, &owner, "save", &draft, 1, &changed).await?["revision"],
            2
        );
        assert_err_matches(
            draft_action(&db, &owner, "save", &draft, 1, &snapshot).await,
            "40001",
        );
        assert_eq!(
            draft_action(&db, &owner, "duplicate", &draft, 2, &json!({ "new_id": copy }))
                .await?["id"],
            copy
        );
        assert_eq!(
            draft_action(&db, &owner, "duplicate", &draft, 2, &json!({ "new_id": copy }))
                .await?["id"],
            copy
        );
        assert_eq!(
            read_drafts(&db, &owner, Some(&copy)).await?[0]["payload"],
            changed
        );
        draft_action(&db, &owner, "discard", &copy, 1, &json!({})).await?;
        assert_eq!(read_drafts(&db, &owner, Some(&copy)).await?, json!([]));

        let mut run = changed["run"].clone();
        if let Some(obj) = run.as_object_mut() {
            obj.remove("archived");
        }
        let mut content = changed["content"].clone();
        if let Some(obj) = content.as_object_mut() {
            obj.remove("archived");
        }
        let confirmation = json!({
            "run": run,
            "content": content,
            "next_action": "offer",
        });
        let err = draft_action(&db, &owner, "create_course", &draft, 2, &confirmation)
            .await
            .expect_err("expected invalid session timestamps to fail");
        assert!(
            err.matches("22007") || err.matches("22023"),
            "expected 22007 or 22023, got {err}"
        );
        let content_title = content["title"]
            .as_str()
            .ok_or_else(|| QaError::new("missing content.title"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_templates where title = {}",
                q(content_title)
            ))
            .await?,
            "0",
            "failed course confirmation rolls back its template"
        );
        assert_eq!(
            read_drafts(&db, &owner, Some(&draft)).await?[0]["state"],
            "editing"
        );

        run["sessions"] = json!([{
            "starts_at": "2037-11-19T09:00:00+10:00",
            "ends_at": "2037-11-19T16:00:00+10:00",
        }]);
        let confirmation = json!({
            "run": run,
            "content": content,
            "next_action": "offer",
        });
        let completed =
            draft_action(&db, &owner, "create_course", &draft, 2, &confirmation).await?;
        assert_eq!(completed["state"], "created");
        assert_eq!(completed["next_action"], "offer");
        assert_eq!(completed["payload"], Value::Null);
        assert_eq!(
            draft_action(&db, &owner, "create_course", &draft, 2, &confirmation).await?
                ["course_run_id"],
            completed["course_run_id"]
        );
        assert_eq!(
            read_drafts(&db, &owner, Some(&draft)).await?[0]["course_run_id"],
            completed["course_run_id"]
        );
        let completed_run_id = completed["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing completed.course_run_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_sessions where course_run_id = {}",
                q(completed_run_id)
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where course_run_id = {}",
                q(completed_run_id)
            ))
            .await?,
            "0",
            "the existing separate offer review still governs marketplace publication"
        );
        assert_eq!(
            db.sql(&format!(
                "select published from public.course_runs where id = {}",
                q(completed_run_id)
            ))
            .await?,
            "f"
        );

        let company_actor = random_uuid();
        let foreign_actor = random_uuid();
        let foreign_org = random_uuid();
        let company_template = random_uuid();
        let foreign_template = random_uuid();
        let company_draft = random_uuid();

        let company_users_sql = [&company_actor, &foreign_actor]
            .iter()
            .map(|id| format!("({},{} ,now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at)
    values {company_users_sql};
    insert into public.user_roles(user_id,role) values ({},'client'),({},'client');
    insert into public.organisations(id,name) values ({},'Another fictional organisation');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values ({},{}),({},{});
    insert into public.course_templates(id,title,owner_organisation_id)
      values ({},'Company template',{}),({},'Foreign template',{});
  ",
            q(&company_actor),
            q(&foreign_actor),
            q(&foreign_org),
            q(&company_actor),
            q(&org),
            q(&foreign_actor),
            q(&foreign_org),
            q(&company_template),
            q(&org),
            q(&foreign_template),
            q(&foreign_org),
        ))
        .await?;

        takeover_company_fixture(&db, &owner, &org).await?;
        takeover_company_fixture(&db, &owner, &foreign_org).await?;

        let mut company_snapshot = snapshot.clone();
        company_snapshot["run"]["template_id"] = json!(company_template);

        let mut foreign_snapshot = snapshot.clone();
        foreign_snapshot["run"]["template_id"] = json!(foreign_template);
        foreign_snapshot["run"]["organisation_id"] = json!(foreign_org);

        assert_err_matches(
            draft_action(
                &db,
                &company_actor,
                "save",
                &company_draft,
                0,
                &foreign_snapshot,
            )
            .await,
            "42501",
        );

        let company_progress = draft_action(
            &db,
            &company_actor,
            "save",
            &company_draft,
            0,
            &company_snapshot,
        )
        .await?;
        assert_eq!(company_progress["course_run_id"], Value::Null);
        assert_eq!(
            read_drafts(&db, &company_actor, Some(&company_draft)).await?[0]["payload"],
            company_snapshot
        );
        assert_eq!(
            read_drafts(&db, &foreign_actor, Some(&company_draft)).await?,
            json!([])
        );
        assert_err_matches(
            draft_action(&db, &foreign_actor, "discard", &company_draft, 1, &json!({})).await,
            "42501",
        );

        let mut company_run = run.clone();
        company_run["template_id"] = json!(company_template);
        let company_confirmation = json!({
            "run": company_run,
            "content": Value::Null,
            "next_action": "course",
        });

        let mut offer_confirmation = company_confirmation.clone();
        offer_confirmation["next_action"] = json!("offer");
        assert_err_matches(
            draft_action(
                &db,
                &company_actor,
                "create_course",
                &company_draft,
                1,
                &offer_confirmation,
            )
            .await,
            "42501",
        );

        let mut with_content = company_confirmation.clone();
        with_content["content"] = content.clone();
        assert_err_matches(
            draft_action(
                &db,
                &company_actor,
                "create_course",
                &company_draft,
                1,
                &with_content,
            )
            .await,
            "42501",
        );

        let company_course = draft_action(
            &db,
            &company_actor,
            "create_course",
            &company_draft,
            1,
            &company_confirmation,
        )
        .await?;
        assert_eq!(
            draft_action(
                &db,
                &company_actor,
                "create_course",
                &company_draft,
                1,
                &company_confirmation,
            )
            .await?,
            company_course
        );

        let company_run_id = company_course["course_run_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing company_course.course_run_id"))?;
        assert_eq!(
            db.sql(&format!(
                "select published from public.course_runs where id = {}",
                q(company_run_id)
            ))
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where course_run_id = {}",
                q(company_run_id)
            ))
            .await?,
            "0"
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at = now() where user_id = {}",
            q(&company_actor)
        ))
        .await?;
        assert_eq!(
            read_drafts(&db, &company_actor, Some(&company_draft)).await?,
            json!([])
        );
        assert_err_matches(
            draft_action(
                &db,
                &company_actor,
                "create_course",
                &company_draft,
                1,
                &company_confirmation,
            )
            .await,
            "42501",
        );

        println!("Course creator SQL checks passed.");
        Ok(())
    })
    .await
    .expect("db_course_creator failed");
}

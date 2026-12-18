//! Ported from `scripts/course-welcome-db-tests.mjs`.
//! Verifies versioned course welcome content, editor scope, conflict detection,
//! learner isolation, and Premium retention.

use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::require_portal_test_mode;
use crate::qa::util::random_uuid;
use serde_json::Value;

fn assert_err_contains_ci<T: std::fmt::Debug>(res: Result<T, QaError>, needle: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.message
            .to_ascii_lowercase()
            .contains(&needle.to_ascii_lowercase()),
        "expected error containing '{needle}' (case-insensitive), got: {err}"
    );
}

fn assert_err_pt409_welcome_changed<T: std::fmt::Debug>(res: Result<T, QaError>) {
    let err = res.expect_err("expected PT409 welcome changed conflict");
    let matched = err.message.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower
            .find("pt409")
            .is_some_and(|idx| lower[idx..].contains("welcome changed"))
    });
    assert!(
        matched,
        "expected error matching /PT409.*welcome changed/i, got: {err}"
    );
}

async fn fetch_welcome(db: &TestDatabase, who: &str, run: &str) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!("select public.course_welcome_content({})", q(run)),
    )
    .await
}

async fn publish_welcome(
    db: &TestDatabase,
    who: &str,
    run: &str,
    version: i64,
    description: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        who,
        &format!(
            "select public.publish_course_welcome_content({},{},'Objective','Join here',{version})",
            q(run),
            q(description),
        ),
    )
    .await
}

async fn toggle_premium(
    db: &TestDatabase,
    admin: &str,
    organisation: &str,
    enabled: bool,
    version: i64,
) -> Result<Value, QaError> {
    db.actor_json(
        admin,
        &format!(
            "select public.set_company_premium({},{enabled},{version},{})",
            q(organisation),
            q(&random_uuid()),
        ),
    )
    .await
}

#[tokio::test]
async fn db_course_welcome() {
    if !require_portal_test_mode("db_course_welcome") {
        return;
    }

    with_default_test_database("course_welcome_test", |db| async move {
        let admin = random_uuid();
        let client = random_uuid();
        let stranger = random_uuid();
        let learner = random_uuid();
        let organisation = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let association = random_uuid();

        let users_values = [&admin, &client, &stranger, &learner]
            .into_iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
      insert into auth.users(id,email,email_confirmed_at)
      values {users_values};
      insert into public.user_roles values
        ({admin_q},'admin'),({client_q},'client'),({stranger_q},'client'),({learner_q},'participant');
      insert into public.organisations(id,name) values ({org_q},'Fictional academy');
      insert into public.client_organisation_memberships(user_id,organisation_id) values ({client_q},{org_q});
      insert into public.course_templates(id,title) values ({tpl_q},'Fictional course');
      insert into public.course_runs(id,template_id,organisation_id) values ({run_q},{tpl_q},{org_q});
      insert into private.company_participant_link_requests(
        id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
      ) values (
        {assoc_q},{org_q},{admin_q},{req_q},
        (select luminovia_user_id from public.profiles where id={learner_q}),{learner_q},'accepted',now()+interval '1 day'
      );
      insert into private.company_participant_memberships(
        organisation_id,user_id,status,link_request_id,invited_by,joined_at,version
      ) values ({org_q},{learner_q},'active',{assoc_q},{admin_q},now(),1);
      insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
        values ({run_q},{learner_q},'enrolled',{admin_q});
    ",
            admin_q = q(&admin),
            client_q = q(&client),
            stranger_q = q(&stranger),
            learner_q = q(&learner),
            org_q = q(&organisation),
            tpl_q = q(&template),
            run_q = q(&run),
            assoc_q = q(&association),
            req_q = q(&random_uuid()),
        ))
        .await?;

        assert_err_contains_ci(fetch_welcome(&db, &client, &run).await, "welcome unavailable");
        assert_eq!(
            toggle_premium(&db, &admin, &organisation, true, 0).await?["status"],
            "updated"
        );
        assert_eq!(fetch_welcome(&db, &client, &run).await?["version"], 0);
        assert_eq!(
            publish_welcome(&db, &client, &run, 0, "First version").await?["version"],
            1
        );
        assert_eq!(
            fetch_welcome(&db, &learner, &run).await?["description"],
            "First version"
        );
        assert_err_contains_ci(
            fetch_welcome(&db, &stranger, &run).await,
            "Course unavailable",
        );
        assert_err_contains_ci(
            publish_welcome(&db, &learner, &run, 1, "Learner edit").await,
            "editor required",
        );
        assert_err_pt409_welcome_changed(
            publish_welcome(&db, &client, &run, 0, "Stale edit").await,
        );
        assert_eq!(
            publish_welcome(&db, &admin, &run, 1, "Current version").await?["version"],
            2
        );
        assert_eq!(
            toggle_premium(&db, &admin, &organisation, false, 1).await?["status"],
            "updated"
        );
        assert_err_contains_ci(
            fetch_welcome(&db, &learner, &run).await,
            "Course unavailable",
        );
        assert_err_contains_ci(fetch_welcome(&db, &admin, &run).await, "welcome unavailable");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_welcome_revisions where course_run_id={}",
                q(&run),
            ))
            .await?,
            "2"
        );
        assert_eq!(
            toggle_premium(&db, &admin, &organisation, true, 2).await?["status"],
            "updated"
        );
        assert_eq!(
            fetch_welcome(&db, &learner, &run).await?["description"],
            "Current version"
        );

        println!(
            "PASS versioned course welcome, editor scope, conflict, learner isolation and Premium retention"
        );
        Ok(())
    })
    .await
    .expect("db_course_welcome failed");
}

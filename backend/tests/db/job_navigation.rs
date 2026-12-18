//! Ported from `scripts/job-navigation-db-tests.mjs`.
//! Real PostgreSQL job-to-course/chat projection and revocation boundaries.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

async fn get_navigation(
    db: &TestDatabase,
    portal: &ContractValidator,
    who: &str,
    job: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            aal,
            &format!("select public.job_related_navigation({})", q(job)),
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    portal.validate_rpc_response("job_related_navigation", 200, &val)?;
    Ok(val)
}

#[tokio::test]
async fn db_job_navigation() {
    if !qa::require_portal_test_mode("db_job_navigation") {
        return;
    }

    with_default_test_database("job_navigation", |db| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let participant = random_uuid();
        let company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let room = random_uuid();
        let participant_room = random_uuid();

        let users_sql = [&teacher, &peer, &admin, &participant]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values {users_sql};\n\
             insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin'),({},'participant');\n\
             insert into public.course_templates(id,title) values({},'Fictional course');\n\
             insert into public.course_runs(id,template_id,time_zone) values({},{},'Europe/Berlin');\n\
             insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},{},'Fictional job','Fictional organisation','online','published',100,100,'EUR','fixed_total','Fictional terms');\n\
             insert into public.job_claims(job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version) values({},{},{},'confirmed',100,100,'EUR','fixed_total','Fictional terms',1);\n\
             insert into public.chat_rooms(id,job_id,kind,title) values({},{},'lecturer_course','Fictional lecturer room');\n\
             insert into public.chat_rooms(id,course_run_id,kind,title) values({},{},'participant_course','Fictional participant room');\n\
             insert into public.chat_members(room_id,user_id) values({},{});",
            q(&teacher),
            q(&peer),
            q(&admin),
            q(&participant),
            q(&template),
            q(&run),
            q(&template),
            q(&job),
            q(&run),
            q(&job),
            q(&teacher),
            q(&random_uuid()),
            q(&room),
            q(&job),
            q(&participant_room),
            q(&run),
            q(&room),
            q(&teacher),
        ))
        .await?;

        let portal = ContractValidator::portal();

        assert_eq!(
            get_navigation(&db, portal, &teacher, &job, "aal1").await?,
            json!({
                "course_id": run,
                "rooms": [{"id": room, "kind": "lecturer_course"}],
            })
        );

        let standard = db
            .actor_json(&teacher, &format!("select public.course_workspace({})", q(&run)))
            .await?;
        assert_eq!(standard["id"], run);
        assert_eq!(standard["lms_enabled"], false);
        assert_eq!(standard["resources"], json!([]));

        assert_eq!(
            get_navigation(&db, portal, &peer, &job, "aal1").await?,
            json!({"course_id": null, "rooms": []})
        );
        let err = db
            .actor(&peer, &format!("select public.course_workspace({})", q(&run)))
            .await
            .expect_err("expected 42501 for peer course_workspace");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        assert_eq!(
            get_navigation(&db, portal, &admin, &job, "aal2").await?,
            json!({"course_id": run, "rooms": []})
        );
        let err = get_navigation(&db, portal, &participant, &job, "aal1")
            .await
            .expect_err("expected 42501 for participant job_related_navigation");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        db.sql(&format!(
            "insert into public.organisations(id,name) values({},'Fictional Premium company');\n\
             insert into private.company_premium_settings(organisation_id,enabled) values({},true);\n\
             update public.course_runs set organisation_id = {} where id = {};\n\
             insert into public.chat_members(room_id,user_id) values({},{});",
            q(&company),
            q(&company),
            q(&company),
            q(&run),
            q(&participant_room),
            q(&teacher),
        ))
        .await?;

        let premium_navigation = json!({
            "course_id": run,
            "rooms": [
                {"id": room, "kind": "lecturer_course"},
                {"id": participant_room, "kind": "participant_course"},
            ],
        });
        assert_eq!(
            get_navigation(&db, portal, &teacher, &job, "aal1").await?,
            premium_navigation
        );

        db.actor_with_aal(&admin, "aal2", "select public.set_platform_lms_enabled(false,0)")
            .await?;
        assert_eq!(
            get_navigation(&db, portal, &teacher, &job, "aal1").await?,
            json!({
                "course_id": null,
                "rooms": [{"id": room, "kind": "lecturer_course"}],
            })
        );
        assert_eq!(
            get_navigation(&db, portal, &admin, &job, "aal2").await?,
            json!({"course_id": null, "rooms": []})
        );

        db.actor_with_aal(&admin, "aal2", "select public.set_platform_lms_enabled(true,1)")
            .await?;
        assert_eq!(
            get_navigation(&db, portal, &teacher, &job, "aal1").await?,
            premium_navigation
        );

        db.sql(&format!(
            "update public.chat_members\n\
             set removed_at=now()\n\
             where room_id = {}\n\
               and user_id = {};\n\
             update public.job_claims\n\
             set status='cancelled'\n\
             where job_id = {}\n\
               and lecturer_id = {};",
            q(&room),
            q(&teacher),
            q(&job),
            q(&teacher),
        ))
        .await?;
        assert_eq!(
            get_navigation(&db, portal, &teacher, &job, "aal1").await?,
            json!({"course_id": null, "rooms": []})
        );

        db.sql(&format!(
            "update public.profiles\n\
             set active= false\n\
             where id = {}",
            q(&teacher),
        ))
        .await?;
        let err = get_navigation(&db, portal, &teacher, &job, "aal1")
            .await
            .expect_err("expected 42501 for suspended teacher");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let err = db
            .sql(&format!(
                "set role anon; select public.job_related_navigation({})",
                q(&job),
            ))
            .await
            .expect_err("expected 42501 for anon");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        println!(
            "PASS exact job navigation, authorized workspace and member-only chat, revocation, suspension and anonymous denial"
        );
        Ok(())
    })
    .await
    .expect("db_job_navigation failed");
}

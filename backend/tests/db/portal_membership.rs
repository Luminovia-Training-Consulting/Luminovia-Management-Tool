//! Ported from `scripts/portal-membership-db-tests.mjs`.
//! Participant role fences and current scoped company and learner review authority.

use crate::qa::{
    self, QaError,
    contracts::ContractValidator,
    db::{TestDatabase, with_default_test_database},
    util::random_uuid,
};
use luminovia_backend::identifiers::is_uuid_lower;
use serde_json::{Value, json};
use std::sync::Arc;

async fn visible_accounts(db: &TestDatabase, who: &str) -> Result<Value, QaError> {
    db.actor_json(
        who,
        "select jsonb_build_object(
          'profiles',(select coalesce(jsonb_agg(id order by id),'[]') from public.profiles),
          'roles',(select coalesce(jsonb_agg(role order by role),'[]') from public.user_roles)
        )",
    )
    .await
}

fn sorted_keys(val: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = val
        .as_object()
        .expect("json object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

#[tokio::test]
async fn db_portal_membership() {
    if !qa::require_portal_test_mode("db_portal_membership") {
        return;
    }

    with_default_test_database("portal_membership", |db: Arc<TestDatabase>| async move {
        let participant = random_uuid();
        let lecturer = random_uuid();
        let company = random_uuid();
        let guest = random_uuid();
        let admin = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email) values('{participant}','participant@example.invalid'),('{lecturer}','lecturer@example.invalid'),('{company}','company@example.invalid'),('{guest}','guest@example.invalid'),('{admin}','admin@example.invalid');
         insert into public.user_roles(user_id,role) values('{participant}','participant'),('{lecturer}','lecturer'),('{company}','client'),('{guest}','guest'),('{admin}','admin');"
        ))
        .await?;

        assert_eq!(
            db.actor(&participant, "select private.actor_active()").await?,
            "f"
        );

        assert_eq!(
            visible_accounts(&db, &participant).await?,
            json!({"profiles": [], "roles": []})
        );
        assert_eq!(
            visible_accounts(&db, &guest).await?,
            json!({"profiles": [guest], "roles": ["guest"]})
        );
        assert_eq!(
            visible_accounts(&db, &lecturer).await?,
            json!({"profiles": [lecturer], "roles": ["lecturer"]})
        );
        let mut all_profiles = vec![
            admin.clone(),
            company.clone(),
            guest.clone(),
            lecturer.clone(),
            participant.clone(),
        ];
        all_profiles.sort();
        assert_eq!(
            visible_accounts(&db, &admin).await?,
            json!({
                "profiles": all_profiles,
                "roles": ["admin"],
            })
        );

        let err = db
            .actor(&participant, "select public.require_portal_access()")
            .await
            .expect_err("unconfirmed participant require_portal_access must fail");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            db.actor(&lecturer, "select public.portal_access()").await?,
            "t"
        );
        db.actor(&lecturer, "select public.require_portal_access()")
            .await?;
        db.actor(&company, "select public.require_portal_access()")
            .await?;
        db.sql("begin;set local role anon;select public.require_portal_access();rollback;")
            .await?;
        db.sql(
            "begin;set local role service_role;select public.require_portal_access();rollback;",
        )
        .await?;

        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values('{org}','Fictional Academy');
    insert into private.company_premium_settings(organisation_id,enabled,version) values('{org}',true,1)
      on conflict(organisation_id) do update set enabled=true,version=1;
    insert into public.client_organisation_memberships(user_id,organisation_id) values('{company}','{org}');
    insert into public.course_templates(id,title) values('{template}','Completed course');
    insert into public.course_runs(id,template_id,organisation_id,published) values('{run}','{template}','{org}',false);
    insert into public.course_sessions(course_run_id,starts_at,ends_at) values('{run}',now()-interval '2 day',now()-interval '1 day');
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,time_zone,status,amount,currency,rate_unit,total_amount,terms) values('{job}','{run}','Fictional assignment','Fictional Academy','online','Europe/Berlin','filled',100,'EUR','fixed_total',100,'Fictional terms');
    insert into public.job_sessions(job_id,starts_at,ends_at) values('{job}',now()-interval '2 day',now()-interval '1 day');
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values('{claim}','{job}','{lecturer}','{claim_key}',100,'EUR','fixed_total',100,'Fictional terms',1);",
            claim_key = random_uuid(),
        ))
        .await?;

        assert_eq!(
            db.actor_json(&company, "select public.reviewable_courses()")
                .await?
                .as_array()
                .expect("reviewable_courses array")
                .len(),
            1
        );

        let room = random_uuid();
        db.sql(&format!(
            "insert into public.chat_rooms(id, job_id, kind, title)
               values ('{room}', '{job}', 'lecturer_course', 'Course team') on conflict(job_id) do
               update
               set title=excluded.title;
    insert into public.chat_members(room_id,user_id) select id,'{lecturer}' from public.chat_rooms where job_id='{job}' on conflict(room_id,user_id) do update set removed_at=null;"
        ))
        .await?;

        let destinations = db
            .actor_json(
                &lecturer,
                &format!("select public.course_operation_destinations('{run}')"),
            )
            .await?;
        assert_eq!(
            sorted_keys(&destinations),
            vec!["jobs", "lecturers", "organisation", "rooms"]
        );
        assert_eq!(destinations["organisation"]["name"], "Fictional Academy");
        assert_eq!(
            destinations["lecturers"]
                .as_array()
                .expect("lecturers array")
                .len(),
            1
        );
        assert_eq!(
            sorted_keys(&destinations["lecturers"][0]),
            vec!["id", "name"]
        );
        assert_eq!(
            destinations["jobs"],
            json!([{"id": job, "title": "Fictional assignment"}])
        );
        assert_eq!(
            destinations["rooms"].as_array().expect("rooms array").len(),
            1
        );
        assert_eq!(sorted_keys(&destinations["rooms"][0]), vec!["id", "name"]);

        db.sql(&format!(
            "update public.chat_members set removed_at=now() where user_id='{lecturer}' and room_id in (select id from public.chat_rooms where job_id='{job}')"
        ))
        .await?;
        assert_eq!(
            db.actor_json(
                &lecturer,
                &format!("select public.course_operation_destinations('{run}')"),
            )
            .await?["rooms"]
                .as_array()
                .expect("rooms array")
                .len(),
            0
        );

        let err = db
            .actor(
                &participant,
                &format!("select public.course_operation_destinations('{run}')"),
            )
            .await
            .expect_err("participant destinations must fail");
        assert!(
            err.matches("Active course account required"),
            "unexpected error: {err}"
        );
        println!("PASS course destinations use current course, job and exact chat membership");

        let review = db
            .actor(
                &company,
                &format!(
                    "select public.submit_course_review('{run}','{lecturer}',5,'Helpful instruction',0)"
                ),
            )
            .await?;
        assert!(
            is_uuid_lower(&review),
            "expected UUID review id, got {review:?}"
        );

        let err = db
            .actor(
                &lecturer,
                &format!(
                    "select public.submit_course_review('{run}','{lecturer}',5,'Self review',0)"
                ),
            )
            .await
            .expect_err("self review must fail");
        assert!(err.matches("Invalid review"), "unexpected error: {err}");

        let err = db
            .actor(
                &participant,
                &format!(
                    "select public.submit_course_review('{run}','{lecturer}',5,'Participant',0)"
                ),
            )
            .await
            .expect_err("unconfirmed participant review must fail");
        assert!(
            err.matches("Active login required"),
            "unexpected error: {err}"
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id='{company}'"
        ))
        .await?;
        assert_eq!(
            db.actor_json(&company, "select public.reviewable_courses()")
                .await?
                .as_array()
                .expect("reviewable_courses array")
                .len(),
            0
        );

        let err = db
            .actor(
                &company,
                &format!(
                    "select public.submit_course_review('{run}','{lecturer}',4,'Stale company membership',1)"
                ),
            )
            .await
            .expect_err("revoked company membership review must fail");
        assert!(
            err.matches("Company membership"),
            "unexpected error: {err}"
        );
        println!("PASS completed-course company lecturer reviews and revoked-membership denial");

        // Verify a participant-only author through the same scoped request paths.
        // Seed an already accepted fictional association separately from onboarding.
        db.sql(&format!(
            "update auth.users set email_confirmed_at=now() where id='{participant}'"
        ))
        .await?;
        let own_participant_account =
            json!({"profiles": [participant], "roles": ["participant"]});
        assert_eq!(
            visible_accounts(&db, &participant).await?,
            own_participant_account
        );
        for relation in ["profiles", "user_roles"] {
            db.actor(
                &participant,
                &format!(
                    "select set_config('request.path','/{relation}',true);select public.require_portal_access()"
                ),
            )
            .await?;
        }
        let changed = db
            .actor(
                &participant,
                &format!(
                    "update public.profiles set display_name='Fictional denied participant edit' where id='{participant}' returning id"
                ),
            )
            .await?;
        assert_eq!(changed, "");
        println!(
            "PASS profile and role visibility for verified and unverified participants, guests, lecturers and administrators"
        );

        let link = random_uuid();
        db.sql(&format!(
            "
        insert into private.company_participant_link_requests(
          id,organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at
        ) select '{link}','{org}','{company}','{req_id}',p.luminovia_user_id,p.id,'accepted',now()+interval '1 day'
          from public.profiles p where p.id='{participant}';
        insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at)
          values('{org}','{participant}','active','{link}','{company}',now());
        insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
          values('{run}','{participant}','completed','{company}');
    ",
            req_id = random_uuid(),
        ))
        .await?;

        for endpoint in [
            "reviewable_courses",
            "submit_course_review",
            "delete_course_review",
        ] {
            db.actor(
                &participant,
                &format!(
                    "select set_config('request.path','/rpc/{endpoint}',true);select public.require_portal_access()"
                ),
            )
            .await?;
        }
        let err = db
            .actor(
                &participant,
                "select set_config('request.path','/rpc/people_directory',true);select public.require_portal_access()",
            )
            .await
            .expect_err("people_directory must fail for participant");
        assert!(err.matches("42501"), "{err}");

        let portal = ContractValidator::portal();
        let reviewed = || async {
            let val = db
                .actor_json(&participant, "select public.reviewable_courses()")
                .await?;
            portal.validate_rpc_response("reviewable_courses", 200, &val)?;
            Ok::<Value, QaError>(val)
        };

        assert_eq!(reviewed().await?[0]["review"], Value::Null);
        let learner_review = db
            .actor(
                &participant,
                &format!(
                    "select public.submit_course_review('{run}','{lecturer}',4,'Helpful practice',0)"
                ),
            )
            .await?;
        assert_eq!(reviewed().await?[0]["review"]["id"], learner_review);

        let err = db
            .actor(
                &participant,
                &format!(
                    "select public.submit_course_review('{run}','{lecturer}',1,'Obsolete edit',0)"
                ),
            )
            .await
            .expect_err("obsolete edit must fail with PT409");
        assert!(err.matches("PT409"), "{err}");

        let err = db
            .actor(
                &participant,
                &format!("select public.delete_course_review('{review}',1)"),
            )
            .await
            .expect_err("deleting other user's review must fail");
        assert!(err.matches("42501"), "{err}");

        let err = db
            .actor(
                &participant,
                &format!("select public.delete_course_review('{learner_review}',null)"),
            )
            .await
            .expect_err("null version delete must fail with PT409");
        assert!(err.matches("PT409"), "{err}");

        assert_eq!(
            reviewed().await?[0]["review"]["comment"],
            "Helpful practice"
        );

        db.sql(&format!(
            "update private.company_premium_settings set enabled=false,version=2 where organisation_id='{org}'"
        ))
        .await?;
        assert_eq!(
            visible_accounts(&db, &participant).await?,
            own_participant_account
        );
        assert_eq!(reviewed().await?, json!([]));

        let err = db
            .actor(
                &participant,
                &format!("select public.delete_course_review('{learner_review}',1)"),
            )
            .await
            .expect_err("delete while premium disabled must fail");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "update private.company_premium_settings set enabled=true,version=3 where organisation_id='{org}'"
        ))
        .await?;
        db.actor(
            &participant,
            &format!("select public.delete_course_review('{learner_review}',1)"),
        )
        .await?;
        assert_eq!(reviewed().await?[0]["review"]["deleted"], true);
        println!("PASS participant-only authorship, current Premium and own-only withdrawal");

        db.sql(&format!(
            "delete from public.user_roles where user_id='{lecturer}'"
        ))
        .await?;
        let err = db
            .actor(&lecturer, "select public.require_portal_access()")
            .await
            .expect_err("lecturer without role must fail");
        assert!(
            err.matches("Operational portal access required"),
            "unexpected error: {err}"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from auth.users where id in ('{participant}','{lecturer}','{company}')"
            ))
            .await?,
            "3"
        );
        println!(
            "PASS participant/current-role REST guard, direct RLS, operational roles and account preservation"
        );

        Ok(())
    })
    .await
    .expect("db_portal_membership failed");
}

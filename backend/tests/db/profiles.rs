//! Ported from `scripts/profiles-db-tests.mjs`.
//! Real disposable PostgreSQL/RLS checks for profiles, enrolment and reviews.
//! The separate profiles-api-check exercises actual Auth and management permission.

use std::future::Future;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone, Copy)]
enum SqlArg<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Str(&'a str),
}

impl<'a> SqlArg<'a> {
    fn to_sql(self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Str(s) => q(s),
        }
    }
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[SqlArg<'_>],
) -> Result<Value, QaError> {
    let rendered = args
        .iter()
        .map(|arg| arg.to_sql())
        .collect::<Vec<_>>()
        .join(",");
    let raw = db
        .actor_with_aal(who, "aal1", &format!("select public.{name}({rendered})"))
        .await?;
    let parsed: Value = match serde_json::from_str(&raw) {
        Ok(val) => val,
        Err(_) => Value::String(raw),
    };
    if matches!(name, "profile_courses" | "lecturer_reviews") {
        rpc_response(name, 200, &parsed)?;
    }
    Ok(parsed)
}

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

async fn seed_assignment(
    db: &TestDatabase,
    target: &str,
    course: &str,
    starts: &str,
    ends: &str,
) -> Result<(String, String), QaError> {
    let job = random_uuid();
    let claim = random_uuid();
    let claim_idem = random_uuid();
    db.sql(&format!(
        "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,time_zone,status,amount,currency,rate_unit,total_amount,terms) values('{job}','{course}','Fictional assignment','Fictional Academy','online','Europe/Berlin','filled',100,'EUR','fixed_total',100,'Fictional terms');insert into public.job_sessions(job_id,starts_at,ends_at) values('{job}',{starts},{ends});insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values('{claim}','{job}','{target}','{claim_idem}',100,'EUR','fixed_total',100,'Fictional terms',1);insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at) values('{claim}','{target}',{starts},{ends});"
    ))
    .await?;
    Ok((job, claim))
}

fn course_run_ids(val: &Value) -> Vec<String> {
    val.as_array()
        .expect("course array")
        .iter()
        .map(|x| {
            x.get("course_run_id")
                .and_then(Value::as_str)
                .expect("course_run_id string")
                .to_owned()
        })
        .collect()
}

#[tokio::test]
async fn db_profiles() {
    if !qa::require_portal_test_mode("db_profiles") {
        return;
    }

    with_test_database(
        "profiles_test",
        TestDatabaseOptions::default().verbose(false),
        |db| async move {
            let lecturer = random_uuid();
            let peer = random_uuid();
            let admin = random_uuid();
            let student = random_uuid();
            let stranger = random_uuid();
            let client = random_uuid();
            let run = random_uuid();
            let org = random_uuid();
            let template = random_uuid();

            let mut checks: usize = 0;

            let user_values = [&lecturer, &peer, &admin, &student, &stranger, &client]
                .iter()
                .map(|id| format!("('{id}',now())"))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id,email_confirmed_at) values {user_values};
 insert into public.user_roles(user_id,role) values('{lecturer}','lecturer'),('{peer}','lecturer'),('{admin}','admin'),('{student}','participant'),('{stranger}','participant'),('{client}','client');
 update public.profiles set active=true where id='{client}';
 update public.profiles set display_name=case id when '{lecturer}' then 'Fictional Teacher' when '{student}' then 'Private Student Identity' else 'Fictional Other' end,bio_de='Öffentliche Biografie',phone='Private phone';
 insert into public.organisations(id,name) values('{org}','Fictional Academy');
 insert into public.course_templates(id,title) values('{template}','Fictional completed course');
 insert into public.course_runs(id,template_id,organisation_id,published) values('{run}','{template}','{org}',false);
 insert into public.course_sessions(course_run_id,starts_at,ends_at) values('{run}',now()-interval '2 day',now()-interval '1 day');"
            ))
            .await?;

            let premium_req = random_uuid();
            rpc(
                &db,
                &admin,
                "set_company_premium",
                &[
                    SqlArg::Str(&org),
                    SqlArg::Bool(true),
                    SqlArg::Int(0),
                    SqlArg::Str(&premium_req),
                ],
            )
            .await?;

            seed_assignment(
                &db,
                &lecturer,
                &run,
                "now()-interval '2 day'",
                "now()-interval '1 day'",
            )
            .await?;

            check(
                "Own labels/details persist with bounded normalized self-authored data; direct writes denied",
                &mut checks,
                || async {
                    let payload = json!({
                        "country": "Germany",
                        "languages": ["Deutsch", "English"],
                        "labels": ["Python", "python", "Mentoring"],
                        "teaching_experience": "Fictional experience",
                    })
                    .to_string();
                    rpc(&db, &lecturer, "save_profile_details", &[SqlArg::Str(&payload)]).await?;

                    let own = rpc(&db, &lecturer, "own_profile_details", &[]).await?;
                    assert_eq!(own["labels"].as_array().map(Vec::len), Some(2));
                    assert_eq!(own["country"], "Germany");

                    let too_long_labels = json!({ "labels": ["x".repeat(41)] }).to_string();
                    assert_rejected(
                        rpc(
                            &db,
                            &lecturer,
                            "save_profile_details",
                            &[SqlArg::Str(&too_long_labels)],
                        )
                        .await,
                        "Invalid labels",
                    );
                    assert_rejected(
                        rpc(&db, &lecturer, "save_profile_details", &[SqlArg::Null]).await,
                        "Invalid profile details",
                    );
                    let forged_country = json!({ "country": { "forged": "object" } }).to_string();
                    assert_rejected(
                        rpc(
                            &db,
                            &lecturer,
                            "save_profile_details",
                            &[SqlArg::Str(&forged_country)],
                        )
                        .await,
                        "Invalid profile details",
                    );
                    let forged_role = json!({ "role": "admin" }).to_string();
                    assert_rejected(
                        rpc(
                            &db,
                            &lecturer,
                            "save_profile_details",
                            &[SqlArg::Str(&forged_role)],
                        )
                        .await,
                        "Invalid profile details",
                    );
                    assert_rejected(
                        db.actor(
                            &lecturer,
                            &format!(
                                "update public.profile_details set labels=array['Admin'] where user_id='{peer}'"
                            ),
                        )
                        .await,
                        "permission denied",
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Staff directory/profile intentionally share authored fields but exclude contact and money",
                &mut checks,
                || async {
                    let people = rpc(
                        &db,
                        &peer,
                        "people_directory",
                        &[SqlArg::Str(""), SqlArg::Str("Python")],
                    )
                    .await?;
                    let people_arr = people.as_array().expect("people array");
                    assert_eq!(people_arr.len(), 1);
                    assert_eq!(people_arr[0]["id"], lecturer);
                    let first_obj = people_arr[0].as_object().expect("person object");
                    assert!(!first_obj.contains_key("phone"));
                    assert!(!first_obj.contains_key("email"));
                    assert!(!first_obj.contains_key("amount"));

                    let profile =
                        rpc(&db, &peer, "person_profile", &[SqlArg::Str(&lecturer)]).await?;
                    assert_eq!(profile["teaching_experience"], "Fictional experience");
                    assert!(
                        !profile
                            .as_object()
                            .expect("profile object")
                            .contains_key("phone")
                    );

                    assert_rejected(
                        rpc(&db, &stranger, "people_directory", &[]).await,
                        "Active account required",
                    );
                    assert_rejected(
                        rpc(&db, &stranger, "person_profile", &[SqlArg::Str(&lecturer)]).await,
                        "access denied",
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Course history uses real accepted instants and is scoped to self or current authority",
                &mut checks,
                || async {
                    for (state, start, end) in [
                        (
                            "current",
                            "now()-interval '1 hour'",
                            "now()+interval '1 hour'",
                        ),
                        (
                            "upcoming",
                            "now()+interval '2 day'",
                            "now()+interval '3 day'",
                        ),
                    ] {
                        let id = random_uuid();
                        db.sql(&format!(
                            "insert into public.course_runs(id,template_id,organisation_id) values('{id}','{template}','{org}');"
                        ))
                        .await?;
                        seed_assignment(&db, &lecturer, &id, start, end).await?;
                        let list =
                            rpc(&db, &lecturer, "profile_courses", &[SqlArg::Str(&lecturer)])
                                .await?;
                        assert!(
                            list.as_array()
                                .expect("courses")
                                .iter()
                                .any(|x| x["course_run_id"] == id && x["state"] == state)
                        );
                    }

                    let courses =
                        rpc(&db, &lecturer, "profile_courses", &[SqlArg::Str(&lecturer)]).await?;
                    let courses_arr = courses.as_array().expect("courses array");
                    assert!(
                        courses_arr
                            .iter()
                            .any(|x| x["course_run_id"] == run && x["state"] == "past")
                    );
                    assert!(courses_arr.iter().all(|x| {
                        let obj = x.as_object().expect("course obj");
                        !obj.contains_key("amount")
                            && !obj.contains_key("customer_name")
                            && !obj.contains_key("terms")
                    }));
                    assert_eq!(
                        rpc(&db, &peer, "profile_courses", &[SqlArg::Str(&lecturer)]).await?,
                        json!([])
                    );
                    let admin_courses =
                        rpc(&db, &admin, "profile_courses", &[SqlArg::Str(&lecturer)]).await?;
                    assert_eq!(course_run_ids(&admin_courses), course_run_ids(&courses));
                    Ok(())
                },
            )
            .await?;

            check(
                "Client visibility is limited to their organisation assigned lecturers and course history",
                &mut checks,
                || async {
                    let directory = |stage: &str| {
                        let db = db.clone();
                        let client = client.clone();
                        let stage = stage.to_owned();
                        async move {
                            rpc(
                                &db,
                                &client,
                                "people_directory",
                                &[SqlArg::Str(""), SqlArg::Str(""), SqlArg::Null],
                            )
                            .await
                            .map_err(|err| QaError::new(format!("{stage}: {err}")))
                        }
                    };

                    assert_eq!(db.actor(&client, "select private.actor_active()").await?, "t");
                    assert_eq!(directory("without organisation membership").await?, json!([]));

                    db.sql(&format!(
                        "insert into public.client_organisation_memberships(user_id,organisation_id) values('{client}','{org}');"
                    ))
                    .await?;
                    assert_eq!(db.actor(&client, "select private.actor_active()").await?, "t");

                    let people = directory("with organisation membership").await?;
                    let ids: Vec<&str> = people
                        .as_array()
                        .expect("people array")
                        .iter()
                        .filter_map(|x| x["id"].as_str())
                        .collect();
                    assert_eq!(ids, vec![lecturer.as_str()]);

                    let courses =
                        rpc(&db, &client, "profile_courses", &[SqlArg::Str(&lecturer)]).await?;
                    let courses_arr = courses.as_array().expect("courses array");
                    assert_eq!(courses_arr.len(), 3);
                    assert!(
                        courses_arr
                            .iter()
                            .all(|x| x["title"] == "Fictional completed course")
                    );

                    // The same lecturer has a separate Premium engagement. A company
                    // account with a teaching role can still only see its own history.
                    let other_org = random_uuid();
                    let other_run = random_uuid();
                    db.sql(&format!(
                        "insert into public.organisations(id,name) values('{other_org}','Other fictional academy');
                 insert into public.course_runs(id,template_id,organisation_id) values('{other_run}','{template}','{other_org}');
                 insert into public.user_roles(user_id,role) values('{client}','lecturer');"
                    ))
                    .await?;
                    let other_premium_req = random_uuid();
                    rpc(
                        &db,
                        &admin,
                        "set_company_premium",
                        &[
                            SqlArg::Str(&other_org),
                            SqlArg::Bool(true),
                            SqlArg::Int(0),
                            SqlArg::Str(&other_premium_req),
                        ],
                    )
                    .await?;
                    seed_assignment(
                        &db,
                        &lecturer,
                        &other_run,
                        "now()+interval '4 day'",
                        "now()+interval '5 day'",
                    )
                    .await?;

                    let lecturer_courses =
                        rpc(&db, &lecturer, "profile_courses", &[SqlArg::Str(&lecturer)]).await?;
                    assert!(
                        lecturer_courses
                            .as_array()
                            .expect("lecturer courses")
                            .iter()
                            .any(|x| x["course_run_id"] == other_run)
                    );
                    let client_courses_after =
                        rpc(&db, &client, "profile_courses", &[SqlArg::Str(&lecturer)]).await?;
                    assert_eq!(
                        course_run_ids(&client_courses_after),
                        course_run_ids(&courses)
                    );

                    db.sql(&format!(
                        "update public.client_organisation_memberships set removed_at=now() where user_id='{client}'"
                    ))
                    .await?;
                    assert_eq!(db.actor(&client, "select private.actor_active()").await?, "t");
                    let after_removal = directory("after organisation membership removal").await?;
                    let after_ids: Vec<&str> = after_removal
                        .as_array()
                        .expect("after removal array")
                        .iter()
                        .filter_map(|x| x["id"].as_str())
                        .collect();
                    assert_eq!(after_ids, vec![client.as_str()]);

                    assert_rejected(
                        rpc(&db, &client, "profile_courses", &[SqlArg::Str(&lecturer)]).await,
                        "Profile access denied",
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Administrator functions still cannot review the administrator’s own teaching",
                &mut checks,
                || async {
                    let self_run = random_uuid();
                    db.sql(&format!(
                        "insert into public.course_runs(id,template_id,organisation_id) values('{self_run}','{template}','{org}');insert into public.course_sessions(course_run_id,starts_at,ends_at) values('{self_run}',now()-interval '2 day',now()-interval '1 day');"
                    ))
                    .await?;
                    seed_assignment(
                        &db,
                        &admin,
                        &self_run,
                        "now()-interval '2 day'",
                        "now()-interval '1 day'",
                    )
                    .await?;

                    assert_rejected(
                        rpc(
                            &db,
                            &admin,
                            "manage_course_enrolment",
                            &[
                                SqlArg::Str(&self_run),
                                SqlArg::Str(&admin),
                                SqlArg::Str("completed"),
                            ],
                        )
                        .await,
                        "Active company participant required",
                    );
                    assert_rejected(
                        rpc(
                            &db,
                            &admin,
                            "submit_course_review",
                            &[
                                SqlArg::Str(&self_run),
                                SqlArg::Str(&admin),
                                SqlArg::Int(5),
                                SqlArg::Str("Self endorsement"),
                            ],
                        )
                        .await,
                        "Invalid review",
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Unassociated participant identities have no directory, learner or review access for this company",
                &mut checks,
                || async {
                    for account in [&student, &stranger] {
                        assert_rejected(
                            rpc(&db, account, "people_directory", &[]).await,
                            "Active account required",
                        );
                        rpc(&db, account, "profile_courses", &[SqlArg::Str(&lecturer)])
                            .await
                            .expect_err("expected profile_courses rejection");
                        rpc(&db, account, "course_enrolments", &[SqlArg::Str(&run)])
                            .await
                            .expect_err("expected course_enrolments rejection");
                        assert_eq!(
                            rpc(&db, account, "reviewable_courses", &[]).await?,
                            json!([])
                        );
                        assert_rejected(
                            rpc(
                                &db,
                                account,
                                "submit_course_review",
                                &[
                                    SqlArg::Str(&run),
                                    SqlArg::Str(&lecturer),
                                    SqlArg::Int(5),
                                    SqlArg::Str("Unassociated reviewer"),
                                ],
                            )
                            .await,
                            "Company membership or completed enrolment required",
                        );
                    }
                    assert_eq!(
                        db.actor(
                            &student,
                            &format!("select count(*) from public.course_runs where id='{run}'"),
                        )
                        .await?,
                        "0"
                    );
                    assert_eq!(
                        db.actor(
                            &stranger,
                            &format!("select count(*) from public.course_runs where id='{run}'"),
                        )
                        .await?,
                        "0"
                    );
                    assert_eq!(
                        db.sql("select count(*) from public.course_reviews").await?,
                        "0"
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Suspended and anonymous actors cannot read or mutate profile/community data",
                &mut checks,
                || async {
                    db.sql(&format!(
                        "update public.profiles set active=false where id='{student}'"
                    ))
                    .await?;
                    assert_rejected(
                        rpc(&db, &student, "people_directory", &[]).await,
                        "Active account required",
                    );
                    assert_rejected(
                        rpc(&db, &student, "save_profile_details", &[SqlArg::Str("{}")]).await,
                        "Active login",
                    );
                    assert_rejected(
                        db.sql("set role anon;select public.people_directory()").await,
                        "permission denied",
                    );
                    assert_eq!(
                        db.sql(
                            "select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace where n.nspname='public' and c.relkind='r' and not c.relrowsecurity",
                        )
                        .await?,
                        "0"
                    );
                    Ok(())
                },
            )
            .await?;

            println!("\n{checks} profile/enrolment/review PostgreSQL checks passed.");
            Ok(())
        },
    )
    .await
    .expect("db_profiles failed");
}

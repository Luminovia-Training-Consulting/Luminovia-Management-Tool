//! Ported from `scripts/company-class-feedback-db-tests.mjs`.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

#[derive(Clone, Copy)]
enum SqlArg<'a> {
    Null,
    Str(&'a str),
    Bool(bool),
    Int(i64),
}

impl SqlArg<'_> {
    fn to_sql(self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Str(s) => q(s),
            Self::Bool(b) => {
                if b {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                }
            }
            Self::Int(n) => n.to_string(),
        }
    }
}

fn opt_str(v: Option<&str>) -> SqlArg<'_> {
    match v {
        Some(s) => SqlArg::Str(s),
        None => SqlArg::Null,
    }
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[SqlArg<'_>],
) -> Result<Value, QaError> {
    let formatted_args = args
        .iter()
        .copied()
        .map(SqlArg::to_sql)
        .collect::<Vec<_>>()
        .join(",");
    db.actor_json(
        who,
        &format!(
            "
    set local request.path={};
    set local request.method='POST'; select public.require_portal_access();
    select to_jsonb(public.{name}({formatted_args}));
  ",
            q(&format!("/rpc/{name}")),
        ),
    )
    .await
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got {err}");
}

#[tokio::test]
async fn db_company_class_feedback() {
    if !qa::require_portal_test_mode("db_company_class_feedback") {
        return;
    }

    with_default_test_database("company_class_feedback", |db| async move {
        let admin = random_uuid();
        let company = random_uuid();
        let foreign = random_uuid();
        let instructor = random_uuid();
        let peer = random_uuid();
        let employee = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let course = random_uuid();
        let template = random_uuid();
        let classroom = random_uuid();
        let other_class = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let slot = random_uuid();

        let people = [
            (admin.as_str(), "admin"),
            (company.as_str(), "client"),
            (foreign.as_str(), "client"),
            (instructor.as_str(), "lecturer"),
            (peer.as_str(), "lecturer"),
            (employee.as_str(), "participant"),
        ];
        let user_rows = people
            .iter()
            .map(|(id, _)| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_rows = people
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      {user_rows};
    insert into public.user_roles(user_id,role) values
      {role_rows};
    insert into public.organisations(id,name) values
      ({},'Fictional company'),({},'Other fictional company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values
      ({},{}),({},{});
    insert into public.course_templates(id,title) values ({},'Fictional training');
    insert into public.course_runs(id,template_id,organisation_id) values ({},{},{});
    insert into public.course_sessions(course_run_id,starts_at,ends_at)
      values ({},now()-interval '3 hours',now()-interval '2 hours');
    insert into private.course_classes(id,organisation_id,name) values
      ({},{},'Fictional class'),({},{},'Foreign class');
    insert into private.course_class_assignments(course_id,organisation_id,class_id,version)
      values ({},{},{},1);
    insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values({},{},'Fictional teaching','Fictional training','online','filled',100,'EUR','fixed_total',100,'Fictional course');
    insert into private.job_dispatch(job_id,organisation_id,class_id,class_name)
      values ({},{},{},'Fictional class');
    insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
      values({},{},{},{},100,'EUR','fixed_total',100,'Fictional course',1);
    insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)
      values({},{},{},now()-interval '1 hour',now()+interval '1 hour');
  ",
            q(&org),
            q(&other_org),
            q(&company),
            q(&org),
            q(&foreign),
            q(&other_org),
            q(&template),
            q(&course),
            q(&template),
            q(&org),
            q(&course),
            q(&classroom),
            q(&org),
            q(&other_class),
            q(&other_org),
            q(&course),
            q(&org),
            q(&classroom),
            q(&job),
            q(&course),
            q(&job),
            q(&org),
            q(&classroom),
            q(&claim),
            q(&job),
            q(&instructor),
            q(&random_uuid()),
            q(&slot),
            q(&claim),
            q(&instructor),
        ))
        .await?;

        let feedback = |who: &str, class_id: &str, job_id: Option<&str>, after: Option<&str>| {
            let db = db.clone();
            let who = who.to_owned();
            let class_id = class_id.to_owned();
            let job_id = job_id.map(str::to_owned);
            let after = after.map(str::to_owned);
            async move {
                rpc(
                    &db,
                    &who,
                    "class_feedback",
                    &[
                        SqlArg::Str(&class_id),
                        opt_str(job_id.as_deref()),
                        opt_str(after.as_deref()),
                    ],
                )
                .await
            }
        };

        let rate = |who: &str, class_id: &str, score: i64, version: i64, comment: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let job = job.clone();
            let class_id = class_id.to_owned();
            let comment = comment.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "save_job_class_rating",
                    &[
                        SqlArg::Str(&job),
                        SqlArg::Str(&class_id),
                        SqlArg::Int(score),
                        SqlArg::Int(version),
                        SqlArg::Str(&comment),
                    ],
                )
                .await
            }
        };

        let note = |who: &str, comment: &str, request_id: &str, class_id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let comment = comment.to_owned();
            let request_id = request_id.to_owned();
            let class_id = class_id.to_owned();
            async move {
                rpc(
                    &db,
                    &who,
                    "add_company_class_note",
                    &[
                        SqlArg::Str(&class_id),
                        SqlArg::Str(&comment),
                        SqlArg::Str(&request_id),
                    ],
                )
                .await
            }
        };

        let company_view = feedback(&company, &classroom, None, None).await?;
        assert_eq!(
            company_view,
            json!({
                "count": 0,
                "average": null,
                "comments": { "items": [], "next": null },
                "rating": null,
                "can_rate": false,
                "can_comment": true,
            })
        );

        assert_err_matches(feedback(&foreign, &classroom, None, None).await, "42501");
        assert_err_matches(feedback(&company, &other_class, None, None).await, "42501");
        assert_err_matches(feedback(&instructor, &classroom, None, None).await, "42501");
        assert_err_matches(
            feedback(&peer, &classroom, Some(&job), None).await,
            "42501",
        );
        assert_err_matches(
            feedback(&instructor, &other_class, Some(&job), None).await,
            "42501",
        );
        assert_err_matches(
            feedback(&employee, &classroom, Some(&job), None).await,
            "42501",
        );
        assert_err_matches(
            db.actor(&company, "select * from private.company_class_notes")
                .await,
            "42501",
        );
        assert_err_matches(
            rate(&company, &classroom, 4, 0, "Clear exchanges").await,
            "42501",
        );
        assert_eq!(
            feedback(&instructor, &classroom, Some(&job), None).await?["can_rate"],
            false
        );
        assert_err_matches(
            rate(&instructor, &classroom, 4, 0, "Clear exchanges").await,
            "42501",
        );

        let request_id = random_uuid();
        assert_err_matches(
            note(&foreign, "Foreign comment", &request_id, &classroom).await,
            "42501",
        );
        assert_err_matches(
            note(&instructor, "I am not company staff", &request_id, &classroom).await,
            "42501",
        );
        assert_err_matches(note(&company, "  ", &request_id, &classroom).await, "22023");

        let written_note = note(&company, " Company class note ", &request_id, &classroom).await?;
        assert_eq!(
            note(&company, "Company class note", &request_id, &classroom).await?,
            written_note
        );
        assert_err_matches(
            note(&company, "A different note", &request_id, &classroom).await,
            "PT409",
        );

        note(&admin, "Staff class note", &random_uuid(), &classroom).await?;
        let instructor_feedback = feedback(&instructor, &classroom, Some(&job), None).await?;
        let notes = instructor_feedback["comments"]["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected comments.items array"))?;
        let comment_set: BTreeSet<&str> = notes
            .iter()
            .map(|item| {
                item["comment"]
                    .as_str()
                    .expect("expected string comment in item")
            })
            .collect();
        assert_eq!(
            comment_set,
            BTreeSet::from(["Company class note", "Staff class note"])
        );
        for item in notes {
            let mut keys: Vec<&str> = item
                .as_object()
                .ok_or_else(|| QaError::new("expected item object"))?
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort_unstable();
            assert_eq!(keys, vec!["comment", "id", "score", "source"]);
        }
        println!(
            "PASS company and staff comment with idempotent receipts; foreign companies and unrelated lecturers are denied"
        );

        db.sql(&format!(
            "update public.assignment_sessions set starts_at=now()-interval '3 hours',ends_at=now()-interval '2 hours' where id={}",
            q(&slot)
        ))
        .await?;
        assert_eq!(
            feedback(&instructor, &classroom, Some(&job), None).await?["can_rate"],
            true
        );
        assert_err_matches(
            rate(&instructor, &classroom, 0, 0, "Clear exchanges").await,
            "22023",
        );
        assert_err_matches(
            rate(&instructor, &classroom, 5, 0, &"a".repeat(2001)).await,
            "22023",
        );

        let saved = json!({
            "score": 4,
            "version": 1,
            "comment": "Clear exchanges",
        });
        assert_eq!(
            rate(&instructor, &classroom, 4, 0, "Clear exchanges").await?,
            saved
        );
        assert_eq!(
            rate(&instructor, &classroom, 4, 0, "Clear exchanges").await?,
            saved
        );
        assert_err_matches(
            rate(&instructor, &classroom, 3, 0, "Clear exchanges").await,
            "PT409",
        );

        let first_rating = feedback(&company, &classroom, None, None).await?;
        assert_eq!(first_rating["average"].as_f64(), Some(4.0));
        let first_items = first_rating["comments"]["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected first_rating.comments.items array"))?;
        assert!(
            first_items
                .iter()
                .any(|item| item["score"].as_f64() == Some(4.0) && item["comment"] == saved["comment"])
        );
        assert!(
            first_items
                .iter()
                .all(|item| item["source"] == "lecturer" || item["score"].is_null())
        );
        assert_eq!(
            feedback(&instructor, &classroom, Some(&job), None).await?["rating"],
            saved
        );
        assert_eq!(feedback(&admin, &classroom, None, None).await?["count"], 1);
        assert!(
            !feedback(&company, &classroom, None, None)
                .await?
                .to_string()
                .contains(&instructor)
        );
        assert_eq!(
            db.sql("select count(*) from private.course_evaluations")
                .await?,
            "1"
        );

        let req_premium = random_uuid();
        rpc(
            &db,
            &admin,
            "set_company_premium",
            &[
                SqlArg::Str(&org),
                SqlArg::Bool(true),
                SqlArg::Int(0),
                SqlArg::Str(&req_premium),
            ],
        )
        .await?;
        let edited_in_course = rpc(
            &db,
            &instructor,
            "save_course_evaluation",
            &[
                SqlArg::Str(&course),
                SqlArg::Str("lecturer"),
                SqlArg::Str("class"),
                SqlArg::Str(&classroom),
                SqlArg::Int(5),
                SqlArg::Int(1),
                SqlArg::Str(""),
            ],
        )
        .await?;
        assert_eq!(edited_in_course["version"], 2);
        assert!(
            feedback(&company, &classroom, None, None).await?["comments"]["items"]
                .as_array()
                .ok_or_else(|| QaError::new("expected comments.items"))?
                .iter()
                .any(|item| {
                    item["source"] == "lecturer"
                        && item["score"].as_f64() == Some(5.0)
                        && item["comment"] == ""
                })
        );
        assert_eq!(
            feedback(&instructor, &classroom, Some(&job), None).await?["rating"],
            json!({
                "score": 5,
                "comment": "",
                "version": 2,
            })
        );
        assert_eq!(
            db.sql("select count(*) from private.course_evaluation_revisions")
                .await?,
            "2"
        );
        println!(
            "PASS after the confirmed teaching schedule, the same versioned rating works from assignment and course"
        );

        rpc(
            &db,
            &company,
            "set_company_lecturer_block",
            &[
                SqlArg::Str(&org),
                SqlArg::Str(&instructor),
                SqlArg::Bool(true),
                SqlArg::Int(0),
            ],
        )
        .await?;
        assert_err_matches(
            feedback(&instructor, &classroom, Some(&job), None).await,
            "42501",
        );
        assert_err_matches(
            rate(&instructor, &classroom, 4, 2, "Clear exchanges").await,
            "42501",
        );
        rpc(
            &db,
            &company,
            "set_company_lecturer_block",
            &[
                SqlArg::Str(&org),
                SqlArg::Str(&instructor),
                SqlArg::Bool(false),
                SqlArg::Int(1),
            ],
        )
        .await?;
        assert_eq!(
            feedback(&instructor, &classroom, Some(&job), None).await?["can_rate"],
            true
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={} and organisation_id={}",
            q(&company),
            q(&org),
        ))
        .await?;
        assert_err_matches(feedback(&company, &classroom, None, None).await, "42501");
        assert_err_matches(
            note(&company, "I used to have access", &request_id, &classroom).await,
            "42501",
        );

        db.sql(&format!(
            "insert into private.company_class_notes(class_id,organisation_id,author_id,request_id,comment)
    select {},{},{},gen_random_uuid(),'Fictional comment ' || n
    from generate_series(1,25) n",
            q(&classroom),
            q(&org),
            q(&admin),
        ))
        .await?;
        let first = feedback(&admin, &classroom, None, None).await?;
        let next_cursor = first["comments"]["next"]
            .as_str()
            .ok_or_else(|| QaError::new("expected comments.next cursor"))?;
        let next = feedback(&admin, &classroom, None, Some(next_cursor)).await?;
        let first_items = first["comments"]["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected first.comments.items"))?;
        let next_items = next["comments"]["items"]
            .as_array()
            .ok_or_else(|| QaError::new("expected next.comments.items"))?;
        assert_eq!(first_items.len(), 25);
        assert_eq!(next["comments"]["next"], Value::Null);
        let all_ids: BTreeSet<&str> = first_items
            .iter()
            .chain(next_items.iter())
            .map(|item| item["id"].as_str().expect("expected comment id"))
            .collect();
        assert_eq!(all_ids.len(), 28);

        let selector = db
            .sql(&format!(
                "select private.deletion_selector(private.deletion_scope('account',{}),'private.company_class_notes')",
                q(&company),
            ))
            .await?;
        assert!(
            selector.contains("author_id"),
            "expected author_id in {selector}"
        );
        println!(
            "PASS blocked or removed memberships lose access, and comments page without duplicates"
        );
        Ok(())
    })
    .await
    .expect("db_company_class_feedback failed");
}

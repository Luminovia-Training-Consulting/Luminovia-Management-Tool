//! Ported from `scripts/course-lesson-log-db-tests.mjs`.
//! Native PostgreSQL checks for signed lesson versions, current roles and tenant scope.

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};
use serde_json::{Value, json};
use std::sync::Arc;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

fn parse_timestamp(raw: &str) -> OffsetDateTime {
    OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .unwrap_or_else(|err| panic!("invalid timestamp {raw:?}: {err}"))
}

async fn rpc(db: &TestDatabase, user: &str, name: &str, args: &[String]) -> Result<Value, QaError> {
    db.actor_json(user, &format!("select public.{name}({})", args.join(",")))
        .await
}

async fn list(
    db: &TestDatabase,
    user: &str,
    scope: &str,
    rest: &[String],
) -> Result<Value, QaError> {
    let mut args = vec![q(scope)];
    args.extend(rest.iter().cloned());
    rpc(db, user, "course_lesson_log_list", &args).await
}

async fn detail(db: &TestDatabase, user: &str, session: &str) -> Result<Value, QaError> {
    rpc(db, user, "course_lesson_log_detail", &[q(session)]).await
}

struct SignParams<'a> {
    user: &'a str,
    session: &'a str,
    revision: i64,
    key: String,
    reviewed_start: &'a str,
    reviewed_end: &'a str,
    topic: &'a str,
    description: &'a str,
}

fn default_sign<'a>(user: &'a str, session: &'a str) -> SignParams<'a> {
    SignParams {
        user,
        session,
        revision: 0,
        key: random_uuid(),
        reviewed_start: "2003-02-01T10:00:00Z",
        reviewed_end: "2003-02-01T12:00:00Z",
        topic: "File permissions",
        description: "Demonstration and a paired exercise",
    }
}

async fn sign(db: &TestDatabase, params: SignParams<'_>) -> Result<Value, QaError> {
    rpc(
        db,
        params.user,
        "sign_course_lesson_log",
        &[
            q(params.session),
            params.revision.to_string(),
            q(params.reviewed_start),
            q(params.reviewed_end),
            q(params.topic),
            q(params.description),
            q(&params.key),
        ],
    )
    .await
}

#[tokio::test]
async fn db_course_lesson_log() {
    if !qa::require_portal_test_mode("db_course_lesson_log") {
        return;
    }

    with_default_test_database("course_lesson_log", |db: Arc<TestDatabase>| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();

        let org = random_uuid();
        let other_org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let first = random_uuid();
        let second = random_uuid();
        let future = random_uuid();

        let start = "2003-02-01T10:00:00Z";
        let end = "2003-02-01T12:00:00Z";
        let second_start = "2003-02-01T13:00:00Z";
        let second_end = "2003-02-01T14:00:00Z";

        let user_values = [&teacher, &peer, &admin, &company, &other_company]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
        insert into auth.users(id,email) values
          {user_values};
        update public.profiles set display_name = 'Fictional instructor' where id = {teacher_q};
        insert into public.user_roles(user_id,role) values
          ({teacher_q},'lecturer'),({peer_q},'lecturer'),({admin_q},'admin'),
          ({company_q},'client'),({other_company_q},'client');
        insert into public.organisations(id,name) values
          ({org_q},'Fictional company'),({other_org_q},'Other fictional company');
        insert into public.client_organisation_memberships(user_id,organisation_id) values
          ({company_q},{org_q}),({other_company_q},{other_org_q});
        insert into public.course_templates(id,title) values ({template_q},'Fictional course');
        insert into public.course_runs(id,template_id,organisation_id) values
          ({run_q},{template_q},{org_q});
        insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,
          amount,currency,rate_unit,total_amount,terms)
        values ({job_q},{run_q},'Fictional course','Fictional company','online','filled',
          'https://example.invalid/class',100,'EUR','fixed_total',100,'Fictional terms');
        insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,
          rate_unit,total_amount,terms,terms_version)
        values ({claim_q},{job_q},{teacher_q},{claim_key_q},100,'EUR','fixed_total',
          100,'Fictional terms',1);
        insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values
          ({first_q},{claim_q},{teacher_q},{start_q},{end_q}),
          ({second_q},{claim_q},{teacher_q},{second_start_q},{second_end_q}),
          ({future_q},{claim_q},{teacher_q},'2090-02-01T10:00:00Z','2090-02-01T12:00:00Z');
    ",
            teacher_q = q(&teacher),
            peer_q = q(&peer),
            admin_q = q(&admin),
            company_q = q(&company),
            other_company_q = q(&other_company),
            org_q = q(&org),
            other_org_q = q(&other_org),
            template_q = q(&template),
            run_q = q(&run),
            job_q = q(&job),
            claim_q = q(&claim),
            claim_key_q = q(&random_uuid()),
            first_q = q(&first),
            second_q = q(&second),
            future_q = q(&future),
            start_q = q(start),
            end_q = q(end),
            second_start_q = q(second_start),
            second_end_q = q(second_end),
        ))
        .await?;

        // Use helper fn `default_sign(&user, &first)` directly.

        let err = db
            .actor(&teacher, "select * from private.course_lesson_log_versions")
            .await
            .expect_err("direct table select must fail");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.course_lesson_log_detail(uuid)','execute')"
            )
            .await?,
            "f"
        );

        let page = list(
            &db,
            &teacher,
            "own",
            &["null".to_owned(), "null".to_owned(), "1".to_owned()],
        )
        .await?;
        assert_eq!(page["items"][0]["session_id"], second);
        assert_eq!(page["has_more"], true);

        let next_page = list(
            &db,
            &teacher,
            "own",
            &[q(second_start), q(&second), "1".to_owned()],
        )
        .await?;
        let next_ids: Vec<&str> = next_page["items"]
            .as_array()
            .expect("items array")
            .iter()
            .filter_map(|item| item.get("session_id").and_then(Value::as_str))
            .collect();
        assert_eq!(next_ids, vec![first.as_str()]);

        assert_eq!(list(&db, &company, "customer", &[]).await?["items"], json!([]));
        assert_eq!(list(&db, &admin, "management", &[]).await?["items"], json!([]));

        for denied in [
            detail(&db, &company, &first).await,
            detail(&db, &peer, &first).await,
            sign(&db, default_sign(&peer, &first)).await,
            sign(&db, default_sign(&company, &first)).await,
        ] {
            let err = denied.expect_err("expected 42501 denial");
            assert!(err.matches("42501"), "{err}");
        }

        let err = sign(
            &db,
            SignParams {
                session: &future,
                reviewed_start: "2090-02-01T10:00:00Z",
                reviewed_end: "2090-02-01T12:00:00Z",
                ..default_sign(&teacher, &first)
            },
        )
        .await
        .expect_err("future session must fail");
        assert!(err.matches("22023"), "{err}");

        let err = sign(
            &db,
            SignParams {
                topic: "   ",
                ..default_sign(&teacher, &first)
            },
        )
        .await
        .expect_err("blank topic must fail");
        assert!(err.matches("22023"), "{err}");

        let err = sign(
            &db,
            SignParams {
                reviewed_end: second_end,
                ..default_sign(&teacher, &first)
            },
        )
        .await
        .expect_err("mismatched schedule end must fail");
        assert!(err.matches("PT409"), "{err}");

        println!(
            "PASS class-log ownership, ended sessions, same-day pagination and schedule version checks"
        );

        let key = random_uuid();
        let first_signature = sign(
            &db,
            SignParams {
                key: key.clone(),
                ..default_sign(&teacher, &first)
            },
        )
        .await?;
        assert_eq!(first_signature["revision"], 1);
        assert_eq!(first_signature["lecturer_name"], "Fictional instructor");
        assert_eq!(
            parse_timestamp(
                first_signature["scheduled_start"]
                    .as_str()
                    .expect("scheduled_start")
            ),
            parse_timestamp(start)
        );
        assert_eq!(
            sign(
                &db,
                SignParams {
                    key: key.clone(),
                    ..default_sign(&teacher, &first)
                },
            )
            .await?,
            first_signature
        );

        let err = sign(
            &db,
            SignParams {
                key: key.clone(),
                description: "Different input",
                ..default_sign(&teacher, &first)
            },
        )
        .await
        .expect_err("reused key with different input must fail");
        assert!(err.matches("22023"), "{err}");

        let err = sign(&db, default_sign(&teacher, &first))
            .await
            .expect_err("stale revision 0 must fail");
        assert!(err.matches("PT409"), "{err}");

        let err = db
            .sql("update private.course_lesson_log_versions set topic = 'changed'")
            .await
            .expect_err("direct update must fail");
        assert!(err.matches("55000"), "{err}");

        let err = db
            .sql("delete from private.course_lesson_log_versions")
            .await
            .expect_err("direct delete must fail");
        assert!(err.matches("55000"), "{err}");

        let company_detail = detail(&db, &company, &first).await?;
        assert_eq!(
            company_detail["signed"]["description"],
            first_signature["description"]
        );
        assert_eq!(company_detail["can_sign"], false);

        let err = detail(&db, &other_company, &first)
            .await
            .expect_err("other company must fail");
        assert!(err.matches("42501"), "{err}");

        let correction = sign(
            &db,
            SignParams {
                revision: 1,
                description: "Demonstration, exercise and feedback",
                ..default_sign(&teacher, &first)
            },
        )
        .await?;
        assert_eq!(correction["revision"], 2);
        assert_eq!(
            detail(&db, &teacher, &first).await?["history"],
            json!([first_signature])
        );
        assert_eq!(
            detail(&db, &admin, &first).await?["history"],
            json!([first_signature])
        );
        assert_eq!(
            detail(&db, &company, &first).await?["history"],
            json!([first_signature])
        );

        rpc(
            &db,
            &company,
            "set_company_lecturer_block",
            &[q(&org), q(&teacher), "true".to_owned(), "0".to_owned()],
        )
        .await?;
        let blocked_detail = detail(&db, &teacher, &first).await?;
        assert_eq!(blocked_detail["can_sign"], false);
        assert_eq!(blocked_detail["history"], json!([first_signature]));
        assert_eq!(
            sign(
                &db,
                SignParams {
                    key: key.clone(),
                    ..default_sign(&teacher, &first)
                },
            )
            .await?,
            first_signature
        );
        let own_items: Vec<String> = list(&db, &teacher, "own", &[])
            .await?
            .get("items")
            .and_then(Value::as_array)
            .expect("items array")
            .iter()
            .filter_map(|item| item.get("session_id").and_then(Value::as_str).map(str::to_owned))
            .collect();
        assert_eq!(own_items, vec![first.clone()]);
        assert_eq!(
            detail(&db, &company, &first).await?["history"],
            json!([first_signature])
        );

        let err = sign(
            &db,
            SignParams {
                revision: 2,
                ..default_sign(&teacher, &first)
            },
        )
        .await
        .expect_err("blocked lecturer sign must fail");
        assert!(err.matches("42501"), "{err}");

        rpc(
            &db,
            &company,
            "set_company_lecturer_block",
            &[q(&org), q(&teacher), "false".to_owned(), "1".to_owned()],
        )
        .await?;
        assert_eq!(detail(&db, &teacher, &first).await?["can_sign"], true);
        assert_eq!(
            db.sql("select count(*) from public.audit_events where action='course_lesson_log.signed'")
                .await?,
            "2"
        );
        assert_eq!(
            db.sql("select count(*) from private.delivery_submissions")
                .await?,
            "0"
        );

        for stmt in [
            format!("select public.delivery_session({})", q(&first)),
            format!(
                "select public.save_delivery_draft({},0,'{{}}'::jsonb,{})",
                q(&first),
                q(&random_uuid())
            ),
            format!(
                "select public.submit_delivery({},0,{})",
                q(&first),
                q(&random_uuid())
            ),
        ] {
            let err = db
                .actor(&teacher, &stmt)
                .await
                .expect_err("delivery endpoint must reject");
            assert!(err.matches("42501"), "{err}");
        }

        assert_eq!(
            db.actor_json(&teacher, "select public.delivery_sessions('own')")
                .await?["items"],
            json!([])
        );
        assert_eq!(
            db.sql("select count(*) from private.delivery_records").await?,
            "0"
        );
        println!(
            "PASS immutable revisions, input-bound retries, own-company sharing and retained-only evidence"
        );

        // Signed revisions remain immutable regardless of which parent is selected.
        // The preview detects them before creating a destructive execution receipt.
        for (kind, target) in [
            ("course_run", &run),
            ("assignment", &claim),
            ("job", &job),
            ("organisation", &org),
            ("account", &teacher),
        ] {
            let plan = rpc(&db, &admin, "deletion_preview", &[q(kind), q(target)]).await?;
            assert_eq!(plan["can_confirm"], false, "{kind}");
            assert_eq!(
                plan["counts"]
                    .get("private.course_lesson_log_versions")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                0,
                "{kind}"
            );
            assert!(
                plan["blockers"]
                    .as_array()
                    .expect("blockers array")
                    .iter()
                    .any(|b| {
                        b.get("kind").and_then(Value::as_str)
                            == Some("private.course_lesson_log_versions")
                            && b.get("count").and_then(Value::as_i64) == Some(2)
                    }),
                "expected blocker for {kind}"
            );
            let plan_id = plan["plan_id"].as_str().expect("plan_id");
            let err = rpc(
                &db,
                &admin,
                "deletion_confirm",
                &[q(plan_id), q(&random_uuid()), q("DELETE")],
            )
            .await
            .expect_err("deletion_confirm must fail");
            assert!(err.matches("23503"), "{err}");
        }
        assert_eq!(
            db.sql("select count(*) from private.deletion_operations")
                .await?,
            "0"
        );
        assert_eq!(
            db.sql("select count(*) from private.course_lesson_log_versions")
                .await?,
            "2"
        );
        println!("PASS signed lesson history blocks every affected deletion before confirmation");

        let extra_run = random_uuid();
        let extra_job = random_uuid();
        let extra_claim = random_uuid();
        let extra_session = random_uuid();
        db.sql(&format!(
            "
        insert into public.course_runs(id,template_id,organisation_id)
          values ({extra_run_q},{template_q},{other_org_q});
        insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,location,
          amount,currency,rate_unit,total_amount,terms)
        values ({extra_job_q},{extra_run_q},'Other fictional course','Other fictional company','online','filled',
          'https://example.invalid/class',100,'EUR','fixed_total',100,'Fictional terms');
        insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,
          rate_unit,total_amount,terms,terms_version)
        values ({extra_claim_q},{extra_job_q},{teacher_q},{extra_key_q},100,'EUR','fixed_total',
          100,'Fictional terms',1);
        insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values
          ({extra_session_q},{extra_claim_q},{teacher_q},'2003-02-02T10:00:00Z','2003-02-02T12:00:00Z');
    ",
            extra_run_q = q(&extra_run),
            template_q = q(&template),
            other_org_q = q(&other_org),
            extra_job_q = q(&extra_job),
            extra_claim_q = q(&extra_claim),
            teacher_q = q(&teacher),
            extra_key_q = q(&random_uuid()),
            extra_session_q = q(&extra_session),
        ))
        .await?;

        let exact = |user: &str,
                     scope: &str,
                     course_id: &str,
                     before_at: Option<&str>,
                     before_id: Option<&str>| {
            let db = db.clone();
            let args = vec![
                before_at.map_or_else(|| "null".to_owned(), q),
                before_id.map_or_else(|| "null".to_owned(), q),
                "1".to_owned(),
                q(course_id),
            ];
            let user = user.to_owned();
            let scope = scope.to_owned();
            async move { list(&db, &user, &scope, &args).await }
        };

        assert_eq!(
            list(
                &db,
                &teacher,
                "own",
                &["null".to_owned(), "null".to_owned(), "1".to_owned()]
            )
            .await?["items"][0]["session_id"],
            extra_session
        );

        let session_ids = |val: Value| -> Vec<String> {
            val["items"]
                .as_array()
                .expect("items array")
                .iter()
                .filter_map(|item| {
                    item.get("session_id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .collect()
        };

        assert_eq!(
            session_ids(exact(&teacher, "own", &run, None, None).await?),
            vec![second.clone()]
        );
        assert_eq!(
            session_ids(exact(&teacher, "own", &run, Some(second_start), Some(&second)).await?),
            vec![first.clone()]
        );
        assert_eq!(
            exact(&peer, "own", &run, None, None).await?["items"],
            json!([])
        );
        assert_eq!(
            session_ids(exact(&admin, "management", &run, None, None).await?),
            vec![first.clone()]
        );
        assert_eq!(
            session_ids(exact(&company, "customer", &run, None, None).await?),
            vec![first.clone()]
        );
        assert_eq!(
            exact(&other_company, "customer", &run, None, None).await?["items"],
            json!([])
        );
        let err = exact(&company, "management", &run, None, None)
            .await
            .expect_err("company management scope must fail");
        assert!(err.matches("42501"), "{err}");

        println!(
            "PASS exact course filter runs before pagination and keeps lecturer, management and company scope"
        );

        db.sql(&format!(
            "update public.course_runs set organisation_id = {} where id = {}",
            q(&other_org),
            q(&run)
        ))
        .await?;
        let err = detail(&db, &company, &first)
            .await
            .expect_err("reassigned company detail must fail");
        assert!(err.matches("42501"), "{err}");
        let err = detail(&db, &other_company, &first)
            .await
            .expect_err("other company detail must fail");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            list(&db, &other_company, "customer", &[]).await?["items"],
            json!([])
        );

        db.sql(&format!(
            "update public.course_runs set organisation_id = {org_q} where id = {run_q};
      update public.client_organisation_memberships set removed_at = clock_timestamp()
      where organisation_id = {org_q} and user_id = {company_q};
      update public.assignment_sessions set released_at = clock_timestamp() where id = {first_q};",
            org_q = q(&org),
            run_q = q(&run),
            company_q = q(&company),
            first_q = q(&first),
        ))
        .await?;

        let err = detail(&db, &company, &first)
            .await
            .expect_err("removed membership detail must fail");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(detail(&db, &teacher, &first).await?["can_sign"], false);
        let err = sign(
            &db,
            SignParams {
                revision: 2,
                ..default_sign(&teacher, &first)
            },
        )
        .await
        .expect_err("released session sign must fail");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            detail(&db, &teacher, &first).await?["signed"]["revision"],
            2
        );
        println!("PASS immediate reassignment/membership revocation and released-session history");

        Ok(())
    })
    .await
    .expect("db_course_lesson_log failed");
}

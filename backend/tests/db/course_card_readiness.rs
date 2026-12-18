//! Ported from `scripts/course-card-readiness-db-tests.mjs`.
//! Checks the bounded course card projection against installed PostgreSQL roles and scores.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};

fn uuid_array_expr(values: &[Option<&str>]) -> String {
    let items = values
        .iter()
        .map(|val| match val {
            Some(id) => q(id),
            None => "null".to_owned(),
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("array[{items}]::uuid[]")
}

async fn read_expr(
    db: &Arc<TestDatabase>,
    who: &str,
    expression: &str,
) -> Result<Value, qa::QaError> {
    db.actor_json(who, &format!("select {expression}")).await
}

async fn read_cards(
    db: &Arc<TestDatabase>,
    who: &str,
    values: &[Option<&str>],
) -> Result<Value, qa::QaError> {
    read_expr(
        db,
        who,
        &format!("public.course_card_readiness({})", uuid_array_expr(values)),
    )
    .await
}

async fn read_detail(
    db: &Arc<TestDatabase>,
    who: &str,
    run_id: &str,
) -> Result<Value, qa::QaError> {
    let rows = read_expr(db, who, &format!("public.course_readiness({})", q(run_id))).await?;
    let row = rows
        .as_array()
        .and_then(|arr| arr.first())
        .ok_or_else(|| qa::QaError::new("expected course_readiness row"))?;
    Ok(json!({
        "id": row["id"],
        "title": row["title"],
        "percentage": row["percentage"],
        "completed_count": row["completed_count"],
        "applicable_count": row["applicable_count"],
    }))
}

#[tokio::test]
async fn db_course_card_readiness() {
    if !qa::require_portal_test_mode("db_course_card_readiness") {
        return;
    }

    with_default_test_database("course_card_readiness", |db| async move {
        let admin = qa::util::random_uuid();
        let manager = qa::util::random_uuid();
        let lecturer = qa::util::random_uuid();
        let peer = qa::util::random_uuid();
        let company_user = qa::util::random_uuid();
        let learner = qa::util::random_uuid();
        let company = qa::util::random_uuid();
        let template = qa::util::random_uuid();
        let assigned = qa::util::random_uuid();
        let historic = qa::util::random_uuid();
        let archived = qa::util::random_uuid();
        let missing = qa::util::random_uuid();
        let job = qa::util::random_uuid();

        let roles = [
            (admin.as_str(), "admin"),
            (manager.as_str(), "management"),
            (lecturer.as_str(), "lecturer"),
            (peer.as_str(), "lecturer"),
            (company_user.as_str(), "client"),
            (learner.as_str(), "participant"),
        ];
        let users_sql = roles
            .iter()
            .map(|(id, _)| {
                let email = format!("{id}@example.invalid");
                format!("({},{},now())", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n    values {users_sql};\n    \
             insert into public.user_roles(user_id,role)\n    values {roles_sql};\n    \
             insert into public.organisations(id,name) values ({},'Fictional course company');\n    \
             insert into public.client_organisation_memberships(user_id,organisation_id)\n      values ({},{});\n    \
             insert into public.course_templates(id,title,description)\n      values ({},'Fictional training','Description is not part of a card');\n    \
             insert into public.course_runs(id,template_id,organisation_id)\n      values ({},{},{}),\n        ({},{},{}),({},{},{});\n    \
             update public.course_runs set archived_at=now() where id={};\n    \
             insert into public.course_sessions(course_run_id,starts_at,ends_at)\n      values ({},now()+interval '10 days',now()+interval '10 days 1 hour'),\n        ({},now()-interval '61 days',now()-interval '60 days');\n    \
             insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)\n      values ({},{},'Fictional booked role','Fictional course company','online',\n        'filled',100,'EUR','fixed_total',100,'Fictional terms');\n    \
             insert into public.job_claims(job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)\n      values ({},{},{},100,'EUR','fixed_total',100,'Fictional terms',1);\n    \
             insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)\n      values ({},{},'enrolled',{})",
            q(&company),
            q(&company_user),
            q(&company),
            q(&template),
            q(&assigned),
            q(&template),
            q(&company),
            q(&historic),
            q(&template),
            q(&company),
            q(&archived),
            q(&template),
            q(&company),
            q(&archived),
            q(&assigned),
            q(&historic),
            q(&job),
            q(&assigned),
            q(&job),
            q(&lecturer),
            q(&qa::util::random_uuid()),
            q(&assigned),
            q(&learner),
            q(&admin),
        ))
        .await?;

        let request = [
            Some(historic.as_str()),
            Some(missing.as_str()),
            Some(assigned.as_str()),
            Some(historic.as_str()),
            Some(archived.as_str()),
        ];
        let historic_detail = read_detail(&db, &admin, &historic).await?;
        let assigned_detail = read_detail(&db, &admin, &assigned).await?;
        let expected = json!([historic_detail, assigned_detail]);

        assert_eq!(read_cards(&db, &admin, &request).await?, expected);
        assert_eq!(read_cards(&db, &manager, &request).await?, expected);
        assert_eq!(read_cards(&db, &admin, &[]).await?, json!([]));
        let batch_24 = vec![Some(assigned.as_str()); 24];
        assert_eq!(
            read_cards(&db, &admin, &batch_24).await?,
            json!([expected[1].clone()])
        );

        let batch_25 = vec![Some(assigned.as_str()); 25];
        for expression in [
            "null".to_owned(),
            uuid_array_expr(&[Some(assigned.as_str()), None]),
            uuid_array_expr(&batch_25),
            format!("array[array[{},{}]]::uuid[]", q(&assigned), q(&historic)),
        ] {
            let err = read_expr(
                &db,
                &admin,
                &format!("public.course_card_readiness({expression})"),
            )
            .await
            .expect_err("expected 22023 invalid batch expression");
            assert!(err.matches("22023"), "expected 22023, got {err}");
        }
        println!(
            "PASS Ordered cards include only the five current score fields and enforce the batch bound"
        );

        assert_eq!(
            read_cards(&db, &lecturer, &request).await?,
            json!([read_detail(&db, &lecturer, &assigned).await?])
        );
        for who in [&peer, &company_user] {
            assert_eq!(read_cards(&db, who, &request).await?, json!([]));
        }
        let err = read_cards(&db, &learner, &request)
            .await
            .expect_err("expected 42501 for learner");
        assert!(err.matches("42501"), "expected 42501, got {err}");

        let assigned_only = uuid_array_expr(&[Some(assigned.as_str())]);
        for role in ["anon", "service_role"] {
            let err = db
                .sql(&format!(
                    "begin;set local role {role};\n      select public.course_card_readiness({assigned_only}); rollback;"
                ))
                .await
                .expect_err("expected 42501 for role");
            assert!(err.matches("42501"), "expected 42501 for {role}, got {err}");
        }
        assert_eq!(
            db.sql(
                "select prosecdef from pg_proc where oid='public.course_card_readiness(uuid[])'::regprocedure",
            )
            .await?,
            "f"
        );
        db.sql(&format!(
            "update public.profiles set active=false where id={}",
            q(&lecturer)
        ))
        .await?;
        let err = read_cards(&db, &lecturer, &request)
            .await
            .expect_err("expected 42501 for inactive lecturer");
        assert!(err.matches("42501"), "expected 42501, got {err}");
        println!(
            "PASS Current teaching and staff authority isolate cards from unrelated, inactive and anonymous callers"
        );

        read_expr(&db, &admin, "public.set_platform_lms_enabled(false,0)").await?;
        let payload = db
            .actor_json(
                &admin,
                &format!(
                    "set local request.path='/rpc/course_card_readiness';\n    set local request.method='POST'; do $$begin perform public.require_portal_access();end;$$;\n    select public.course_card_readiness({assigned_only})"
                ),
            )
            .await?;
        assert_eq!(
            payload,
            json!([read_detail(&db, &admin, &assigned).await?])
        );
        println!(
            "PASS The native pre-request path and score remain available when the platform LMS is off"
        );
        Ok(())
    })
    .await
    .expect("db_course_card_readiness failed");
}

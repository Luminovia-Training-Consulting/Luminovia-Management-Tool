//! Ported from `scripts/course-bulk-archive-db-tests.mjs`.
//! Verify all-or-none archive and restore against the production RPC.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;
use crate::qa::{QaError, require_portal_test_mode};

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching {pattern}, got {err}"
    );
}

fn flip_published(row: &Value) -> Result<Value, QaError> {
    let mut obj = row
        .as_object()
        .cloned()
        .ok_or_else(|| QaError::new("expected course run object"))?;
    let published = obj
        .get("published")
        .and_then(Value::as_bool)
        .ok_or_else(|| QaError::new("expected boolean published field"))?;
    obj.insert("published".to_owned(), Value::Bool(!published));
    Ok(Value::Object(obj))
}

#[tokio::test]
async fn db_course_bulk_archive() {
    if !require_portal_test_mode("db_course_bulk_archive") {
        return;
    }

    with_default_test_database("course_bulk_archive", |db: Arc<TestDatabase>| async move {
        let manager = random_uuid();
        let customer = random_uuid();
        let company = random_uuid();
        let template = random_uuid();
        let first = random_uuid();
        let second = random_uuid();
        let session = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
    ({},'bulk-manager@example.invalid',now()),
    ({},'bulk-company@example.invalid',now());
    insert into public.user_roles(user_id,role) values
    ({},'management'),({},'client');
    insert into public.organisations(id,name) values ({},'Fictional bulk company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
    values ({},{});
    insert into public.course_templates(id,title) values ({},'Fictional archive template');
    insert into public.course_runs(id,template_id,organisation_id,time_zone,published) values
    ({},{},{},'Europe/Berlin',true),
    ({},{},{},'Australia/Brisbane',false);
    insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
    ({},{},'2030-10-28 08:00:00+00','2030-10-28 16:00:00+00');",
            q(&manager),
            q(&customer),
            q(&manager),
            q(&customer),
            q(&company),
            q(&customer),
            q(&company),
            q(&template),
            q(&first),
            q(&template),
            q(&company),
            q(&second),
            q(&template),
            q(&company),
            q(&session),
            q(&first),
        ))
        .await?;

        let snapshot_sql = format!(
            "select jsonb_agg(jsonb_build_object('id', id, 'published', published,
      'archived_at', archived_at, 'organisation_id', organisation_id) order by id)
    from public.course_runs where id in ({},{})",
            q(&first),
            q(&second),
        );
        let apply = |who: &str, items: &Value, archive: bool| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            let items_res = serde_json::to_string(items);
            async move {
                let items_json = items_res?;
                db.actor(
                    &who,
                    &format!(
                        "select public.archive_course_runs({},{archive})",
                        q(&items_json),
                    ),
                )
                .await
            }
        };

        let initial = db.sql_json(&snapshot_sql).await?;
        let initial_rows = initial
            .as_array()
            .ok_or_else(|| QaError::new("expected initial snapshot array"))?;
        assert_err_matches(apply(&customer, &initial, true).await, "42501");
        assert_err_matches(
            apply(&manager, &json!([initial_rows[0], initial_rows[0]]), true).await,
            "22023",
        );
        let mutated_second = flip_published(&initial_rows[1])?;
        assert_err_matches(
            apply(&manager, &json!([initial_rows[0], mutated_second]), true).await,
            "PT409",
        );
        assert_eq!(db.sql_json(&snapshot_sql).await?, initial);
        assert_eq!(apply(&manager, &initial, true).await?, "2");

        let archived = db.sql_json(&snapshot_sql).await?;
        let archived_rows = archived
            .as_array()
            .ok_or_else(|| QaError::new("expected archived snapshot array"))?;
        assert!(
            archived_rows
                .iter()
                .all(|row| row["archived_at"].as_str().is_some_and(|s| !s.is_empty()))
        );
        assert_err_matches(apply(&manager, &initial, true).await, "PT409");
        assert_eq!(apply(&manager, &archived, false).await?, "2");
        assert_eq!(db.sql_json(&snapshot_sql).await?, initial);

        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_sessions where id={}
    and starts_at='2030-10-28 08:00:00+00' and ends_at='2030-10-28 16:00:00+00'",
                q(&session),
            ))
            .await?,
            "1",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events
    where action='course.visibility.changed' and resource_id in ({},{})",
                q(&first),
                q(&second),
            ))
            .await?,
            "4",
        );

        println!(
            "PASS exact reviewed state, permissions, rollback and preserved publication and sessions"
        );
        Ok(())
    })
    .await
    .expect("db_course_bulk_archive failed");
}

fn date_offset(now: i64, days: f64) -> Result<String, QaError> {
    let delta_ms = (days * 86_400_000.0).round() as i64;
    format_utc_millis(now + delta_ms)
}

fn page_states(page: &Value) -> Result<Vec<Value>, QaError> {
    let items = page["items"]
        .as_array()
        .ok_or_else(|| QaError::new("expected items array in archive page"))?;
    Ok(items
        .iter()
        .map(|item| {
            json!({
                "id": item["id"],
                "published": item["published"],
                "archived_at": item["archived_at"],
                "organisation_id": item["organisation_id"],
            })
        })
        .collect())
}

async fn invoke_academy_rpc(
    db: &TestDatabase,
    who: &str,
    rpc: &str,
    args: &str,
    check_gate: bool,
) -> Result<String, QaError> {
    let gate = if check_gate {
        "select public.require_portal_access();"
    } else {
        ""
    };
    db.actor(
        who,
        &format!(
            "
      set local request.method = 'POST'; set local request.path = {};
      {gate}
      select public.{rpc}({args});",
            q(&format!("/rpc/{rpc}")),
        ),
    )
    .await
}

async fn run_academy_course_archive_edition(edition: &str) -> Result<(), QaError> {
    let edition_owned = edition.to_owned();
    with_default_test_database("academy_course_archive", move |db: Arc<TestDatabase>| async move {
        let edition = edition_owned.as_str();
        let installation = random_uuid();
        let manager = random_uuid();
        let client = random_uuid();
        let learner = random_uuid();
        let organisation = random_uuid();
        let inactive = random_uuid();
        let template = random_uuid();
        let first = random_uuid();
        let second = random_uuid();
        let foreign = random_uuid();
        let session = random_uuid();

        let now = now_ms();
        let terms = AcademyTerms {
            installation_id: installation.clone(),
            edition: edition.to_owned(),
            release_commit: "bd".repeat(20),
            issued_at: date_offset(now, -2.0)?,
            starts_at: date_offset(now, -1.0)?,
            expires_at: date_offset(now, 2.0)?,
            grace_until: date_offset(now, 4.0)?,
            modules: [if edition == "customer-self-hosted" {
                "lms-standard"
            } else {
                "lms"
            }
            .to_owned()],
            limits: AcademyLimits {
                seat_count: 10,
                storage_bytes: 10_000_000,
                api_requests_per_minute: 60,
            },
        };
        let key = AcademyKeyPair::generate()?;
        let envelope = sign_academy_licence(&terms, &key.signing_key)?;
        let expected = AcademyExpected::from(&terms);

        prepare_academy_installation(
            &db,
            &PrepareAcademyOptions {
                envelope: envelope.clone(),
                public_key: key.verifying_key,
                expected: expected.clone(),
                now_ms: Some(now),
                first_administrator: None,
                release_pdf_brand: None,
            },
        )
        .await?;
        configure_academy_course_access(
            &db,
            &AcademyCourseAccessOptions {
                envelope,
                public_key: key.verifying_key,
                expected,
                now_ms: Some(now),
                enabled: true,
                release_pdf_brand: None,
            },
        )
        .await?;

        let user_rows = [&manager, &client, &learner]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values
      {user_rows};
      insert into public.user_roles(user_id,role) values
        ({},'admin'),({},'client'),({},'participant');
      insert into public.organisations(id,name,archived_at) values
        ({},'Local organisation',null),({},'Archived organisation',now());
      insert into public.client_organisation_memberships(user_id,organisation_id)
        values ({},{});
      insert into public.course_templates(id,title) values ({},'Local course template');
      insert into public.course_runs(id,template_id,organisation_id,time_zone,published) values
        ({},{},{},'Europe/Berlin',true),
        ({},{},{},'Australia/Brisbane',false),
        ({},{},{},'Europe/Berlin',false);
      insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
        values ({},{},'2030-10-28 08:00:00+00','2030-10-28 16:00:00+00');
      insert into public.course_enrolments(course_run_id,user_id,enrolled_by)
        values ({},{},{});",
            q(&manager),
            q(&client),
            q(&learner),
            q(&organisation),
            q(&inactive),
            q(&client),
            q(&organisation),
            q(&template),
            q(&first),
            q(&template),
            q(&organisation),
            q(&second),
            q(&template),
            q(&organisation),
            q(&foreign),
            q(&template),
            q(&inactive),
            q(&session),
            q(&first),
            q(&first),
            q(&learner),
            q(&manager),
        ))
        .await?;

        let academy = ContractValidator::academy();

        let page = |who: &str, archived: bool, offset: i64, check_gate: bool| {
            let db = Arc::clone(&db);
            let who = who.to_owned();
            async move {
                let raw = invoke_academy_rpc(
                    &db,
                    &who,
                    "academy_course_archive_runs",
                    &format!("{archived},{offset}"),
                    check_gate,
                )
                .await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                academy.validate_rpc_response("academy_course_archive_runs", 200, &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };

        let apply = |who: &str, items: &[Value], archived: bool, check_gate: bool| {
            let db = Arc::clone(&db);
            let items_res = serde_json::to_string(items);
            let who = who.to_owned();
            async move {
                let items_json = items_res?;
                let result = invoke_academy_rpc(
                    &db,
                    &who,
                    "archive_course_runs",
                    &format!("{},{archived}", q(&items_json)),
                    check_gate,
                )
                .await?;
                let count: i64 = result
                    .trim()
                    .parse()
                    .map_err(|e| QaError::new(format!("Invalid archive_course_runs count: {e}")))?;
                academy.validate_rpc_response("archive_course_runs", 200, &json!(count))?;
                Ok::<String, QaError>(result)
            }
        };

        let initial_page = page(&manager, false, 0, true).await?;
        let initial = page_states(&initial_page)?;
        let initial_ids: BTreeSet<&str> = initial
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(initial_ids, BTreeSet::from([first.as_str(), second.as_str()]));
        assert_eq!(
            page(&manager, true, 0, true).await?,
            json!({ "items": [], "has_more": false })
        );
        assert_eq!(
            page(&manager, false, 50, true).await?,
            json!({ "items": [], "has_more": false })
        );
        assert_err_matches(page(&client, false, 0, true).await, "42501");
        assert_err_matches(page(&learner, false, 0, true).await, "42501");
        assert_err_matches(apply(&client, &initial, true, true).await, "42501");

        let mut foreign_item = initial[1]
            .as_object()
            .cloned()
            .ok_or_else(|| QaError::new("expected initial item object"))?;
        foreign_item.insert("id".to_owned(), Value::String(foreign.clone()));
        foreign_item.insert("published".to_owned(), Value::Bool(false));
        foreign_item.insert("organisation_id".to_owned(), Value::String(inactive.clone()));
        assert_err_matches(
            apply(
                &manager,
                &[initial[0].clone(), Value::Object(foreign_item)],
                true,
                true,
            )
            .await,
            "42501",
        );

        let flipped_second = flip_published(&initial[1])?;
        assert_err_matches(
            apply(&manager, &[initial[0].clone(), flipped_second], true, true).await,
            "PT409",
        );

        assert_eq!(page(&manager, false, 0, true).await?, initial_page);
        assert_eq!(apply(&manager, &initial, true, true).await?, "2");
        assert_eq!(
            page(&manager, false, 0, true).await?,
            json!({ "items": [], "has_more": false })
        );

        let archived_page = page(&manager, true, 0, true).await?;
        let archived = page_states(&archived_page)?;
        assert!(
            archived
                .iter()
                .all(|run| run["archived_at"].as_str().is_some_and(|s| !s.is_empty()))
        );
        let archived_cleared: Vec<Value> = archived
            .iter()
            .map(|run| {
                let mut obj = run.as_object().cloned().unwrap_or_default();
                obj.insert("archived_at".to_owned(), Value::Null);
                Value::Object(obj)
            })
            .collect();
        assert_eq!(archived_cleared, initial);

        db.sql(&format!(
            "update private.installation_verified_licence set expires_at={}
      where installation_id={}",
            q(&date_offset(now, -0.2)?),
            q(&installation),
        ))
        .await?;
        assert_eq!(page(&manager, true, 0, true).await?, archived_page);
        assert_err_matches(apply(&manager, &archived, false, true).await, "42501");
        assert_err_matches(apply(&manager, &archived, false, false).await, "42501");

        db.sql(&format!(
            "update private.installation_verified_licence set grace_until={}
      where installation_id={}",
            q(&date_offset(now, -0.1)?),
            q(&installation),
        ))
        .await?;
        assert_err_matches(page(&manager, true, 0, true).await, "42501");
        assert_err_matches(page(&manager, true, 0, false).await, "42501");
        assert_err_matches(apply(&manager, &archived, false, true).await, "42501");

        db.sql(&format!(
            "update private.installation_verified_licence
      set expires_at={}, grace_until={}
      where installation_id={}",
            q(&terms.expires_at),
            q(&terms.grace_until),
            q(&installation),
        ))
        .await?;
        assert_eq!(apply(&manager, &archived, false, true).await?, "2");
        assert_eq!(page(&manager, false, 0, true).await?, initial_page);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_sessions where id={}
        and starts_at='2030-10-28 08:00:00+00' and ends_at='2030-10-28 16:00:00+00'",
                q(&session),
            ))
            .await?,
            "1",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_enrolments where course_run_id={}
        and user_id={} and status='enrolled'",
                q(&first),
                q(&learner),
            ))
            .await?,
            "1",
        );

        println!(
            "PASS {edition}: local course archive, restore, learner exclusion, and licence boundaries"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn db_academy_course_archive_self_hosted() {
    if !require_portal_test_mode("db_academy_course_archive_self_hosted") {
        return;
    }
    run_academy_course_archive_edition("customer-self-hosted")
        .await
        .expect("db_academy_course_archive_self_hosted failed");
}

#[tokio::test]
async fn db_academy_course_archive_managed() {
    if !require_portal_test_mode("db_academy_course_archive_managed") {
        return;
    }
    run_academy_course_archive_edition("customer-managed")
        .await
        .expect("db_academy_course_archive_managed failed");
}

//! Exercise actual company link request/consent RPCs against migrated PostgreSQL.
//!
//! Ported from `scripts/company-participant-link-db-tests.mjs`.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::assert_lms_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::{random_uuid, sha256_hex};

async fn call(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select {expression}")).await
}

async fn luminovia_id(db: &TestDatabase, id: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select luminovia_user_id from public.profiles where id={}",
        q(id)
    ))
    .await
}

#[tokio::test]
async fn db_company_participant_link() {
    if !qa::require_portal_test_mode("db_company_participant_link") {
        return;
    }

    with_default_test_database("company_participant_link", |db| async move {
        let admin = random_uuid();
        let company = random_uuid();
        let outsider = random_uuid();
        let learner = random_uuid();
        let stranger = random_uuid();
        let staff = random_uuid();
        let org = random_uuid();
        let foreign = random_uuid();

        let identities = [&admin, &company, &outsider, &learner, &stranger, &staff];
        let roles = [
            "admin",
            "client",
            "client",
            "participant",
            "participant",
            "lecturer",
        ];

        let user_values = identities
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let role_values = identities
            .iter()
            .zip(roles.iter())
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n\
             values {user_values};\n\
             insert into public.user_roles(user_id,role)\n\
             values {role_values};\n\
             insert into public.organisations(id,name) values\n\
               ({},'Fictional participant link company'),({},'Fictional unrelated company');\n\
             insert into public.client_organisation_memberships(user_id,organisation_id)\n\
             values({},{}),({},{});",
            q(&org),
            q(&foreign),
            q(&company),
            q(&org),
            q(&outsider),
            q(&foreign),
        ))
        .await?;

        let learner_id = luminovia_id(&db, &learner).await?;
        let wrong_id = luminovia_id(&db, &staff).await?;

        let request = |who: &str, target: &str, key: &str, organisation: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!(
                "public.request_company_participant_link({},{},{})",
                q(organisation),
                q(target),
                q(key)
            );
            async move { call(&db, &who, &expr).await }
        };
        let accept = |who: &str, version: i64, key: &str, organisation: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!(
                "public.accept_company_participant_invitation({},{version},{})",
                q(organisation),
                q(key)
            );
            async move { call(&db, &who, &expr).await }
        };
        let history = |who: &str, organisation: &str, limit: i64, cursor: Option<(&str, &str)>| {
            let db = db.clone();
            let who = who.to_owned();
            let cursor_ts = match cursor {
                Some((ts, _)) => q(ts),
                None => "null".to_owned(),
            };
            let cursor_id = match cursor {
                Some((_, id)) => q(id),
                None => "null".to_owned(),
            };
            let expr = format!(
                "public.company_participant_history({},{cursor_ts},{cursor_id},{limit})",
                q(organisation),
            );
            async move {
                let result = call(&db, &who, &expr).await?;
                assert_lms_response("company_participant_history", &result)?;
                Ok::<Value, QaError>(result)
            }
        };

        let key = random_uuid();
        let consent_key = random_uuid();

        let err = request(&outsider, &learner_id, &key, &org)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = history(&outsider, &org, 25, None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = history(&learner, &org, 25, None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = history(&company, &org, 101, None)
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let cursor_bad_id = random_uuid();
        let err = history(&company, &org, 2, Some(("infinity", &cursor_bad_id)))
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");
        let err = call(
            &db,
            &company,
            &format!("public.company_participant_history({},now())", q(&org)),
        )
        .await
        .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        assert_eq!(
            history(&company, &org, 25, None).await?,
            json!({ "items": [], "has_more": false })
        );

        let expected = json!({ "status": "request_submitted" });
        assert_eq!(request(&company, &learner_id, &key, &org).await?, expected);
        assert_eq!(request(&company, &learner_id, &key, &org).await?, expected);
        let err = request(&company, &wrong_id, &key, &org)
            .await
            .expect_err("expected 40001");
        assert!(err.matches("40001"), "{err}");
        assert_eq!(
            request(&company, &wrong_id, &random_uuid(), &org).await?,
            expected
        );
        assert_eq!(
            request(&company, "INVALID-NOT-A-USER", &random_uuid(), &org).await?,
            expected
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_participant_memberships where organisation_id={}",
                q(&org)
            ))
            .await?,
            "1"
        );

        let first_page = history(&company, &org, 2, None).await?;
        assert_eq!(first_page["has_more"], json!(true));
        let first_items = first_page["items"]
            .as_array()
            .ok_or_else(|| QaError::new("items must be array"))?;
        let last_first = first_items
            .last()
            .ok_or_else(|| QaError::new("first page must have last item"))?;
        let last_ts = last_first["occurred_at"]
            .as_str()
            .ok_or_else(|| QaError::new("missing occurred_at"))?;
        let last_id = last_first["id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing id"))?;
        let oldest_page = history(&company, &org, 2, Some((last_ts, last_id))).await?;
        assert_eq!(oldest_page["has_more"], json!(false));
        let oldest_items = oldest_page["items"]
            .as_array()
            .ok_or_else(|| QaError::new("items must be array"))?;
        let all_requests: Vec<&Value> = first_items.iter().chain(oldest_items.iter()).collect();
        let request_ids: BTreeSet<&str> = all_requests
            .iter()
            .map(|item| {
                item["id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("request item missing id"))
            })
            .collect::<Result<_, _>>()?;
        assert_eq!(request_ids.len(), 3);
        let kinds: Vec<&str> = all_requests
            .iter()
            .map(|item| {
                item["kind"]
                    .as_str()
                    .ok_or_else(|| QaError::new("request item missing kind"))
            })
            .collect::<Result<_, _>>()?;
        assert_eq!(kinds, vec!["user_id_link_requested"; 3]);

        // A rejected or duplicate dispatch remains an opaque company request.
        for email in [
            format!("{learner}@example.invalid"),
            "new-learner@example.invalid".to_owned(),
        ] {
            call(
                &db,
                &company,
                &format!(
                    "public.reserve_company_participant_invitation({},{},'Fictional recipient',{})",
                    q(&org),
                    q(&email),
                    q(&random_uuid())
                ),
            )
            .await?;
        }
        let history_after_email = history(&company, &org, 25, None).await?;
        let emails: Vec<&Value> = history_after_email["items"]
            .as_array()
            .ok_or_else(|| QaError::new("items must be array"))?
            .iter()
            .filter(|item| item["kind"] == "email_invite_requested")
            .collect();
        assert_eq!(emails.len(), 2);
        let emails_json = serde_json::to_string(&emails)?;
        assert!(!emails_json.contains("@example.invalid"));

        let stranger_lum_id = luminovia_id(&db, &stranger).await?;
        assert_eq!(
            request(&company, &stranger_lum_id, &random_uuid(), &org).await?,
            expected
        );
        call(
            &db,
            &company,
            &format!(
                "public.remove_company_participant({},{},1,{})",
                q(&org),
                q(&stranger),
                q(&random_uuid())
            ),
        )
        .await?;
        assert!(
            !history(&company, &org, 25, None).await?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("items must be array"))?
                .iter()
                .any(|item| item["kind"] == "association_removed")
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_participant_link_requests where requested_by={} and request_id={}",
                q(&company),
                q(&key)
            ))
            .await?,
            "1"
        );

        let invitations = call(&db, &learner, "public.my_company_participant_invitations()").await?;
        assert_lms_response("my_company_participant_invitations", &invitations)?;
        let inv_arr = invitations
            .as_array()
            .ok_or_else(|| QaError::new("invitations must be array"))?;
        assert_eq!(inv_arr.len(), 1);
        assert_eq!(inv_arr[0]["organisation_id"], json!(org));
        assert_eq!(inv_arr[0]["source"], json!("luminovia_user_id"));
        let inv_version = inv_arr[0]["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("invitation missing version"))?;

        assert_eq!(
            call(&db, &stranger, "public.my_company_participant_invitations()").await?,
            json!([])
        );
        let err = accept(&stranger, inv_version, &consent_key, &org)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = accept(&learner, inv_version + 1, &consent_key, &org)
            .await
            .expect_err("expected 40001");
        assert!(err.matches("40001"), "{err}");

        let accepted = json!({
            "status": "accepted",
            "organisation_id": org,
            "version": 2,
        });
        let verified_acceptance = accept(&learner, inv_version, &consent_key, &org).await?;
        assert_lms_response("accept_company_participant_invitation", &verified_acceptance)?;
        assert_eq!(verified_acceptance, accepted);
        assert_eq!(
            history(&company, &org, 25, None).await?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("items must be array"))?
                .iter()
                .filter(|item| item["kind"] == "association_confirmed")
                .count(),
            1
        );
        assert_eq!(
            accept(&learner, inv_version, &consent_key, &org).await?,
            accepted
        );
        assert_eq!(request(&company, &learner_id, &key, &org).await?, expected);
        assert_eq!(
            call(&db, &learner, "public.my_company_participant_invitations()").await?,
            json!([])
        );
        assert_eq!(
            db.sql(&format!(
                "select string_agg(role,',') from public.user_roles where user_id={}",
                q(&learner)
            ))
            .await?,
            "participant"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_participant_memberships where organisation_id={}",
                q(&foreign)
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('authenticated','private.reserve_company_participant_link(uuid,text,uuid)','execute')"
            )
            .await?,
            "f"
        );

        let template = random_uuid();
        let run = random_uuid();
        let foreign_run = random_uuid();
        db.sql(&format!(
            "insert into public.course_templates(id,title)\n\
             values({},'Fictional scoped enrolment');\n\
             insert into public.course_runs(id,organisation_id,template_id)\n\
             values({},{},{}),({},{},{});\n\
             insert into public.course_sessions(course_run_id,starts_at,ends_at)\n\
             values({},now()+interval '12 days',now()+interval '13 days');",
            q(&template),
            q(&run),
            q(&org),
            q(&template),
            q(&foreign_run),
            q(&foreign),
            q(&template),
            q(&run),
        ))
        .await?;

        let candidates = |who: &str, course_id: &str, search: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!(
                "public.course_enrolment_candidates({},{})",
                q(course_id),
                q(search)
            );
            async move { call(&db, &who, &expr).await }
        };

        let found = candidates(&company, &run, &learner_id.to_ascii_lowercase()).await?;
        assert_lms_response("course_enrolment_candidates", &found)?;
        let found_ids: Vec<&str> = found
            .as_array()
            .ok_or_else(|| QaError::new("candidates must be array"))?
            .iter()
            .map(|row| {
                row["user_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("candidate missing user_id"))
            })
            .collect::<Result<_, _>>()?;
        assert_eq!(found_ids, vec![learner.as_str()]);
        assert_eq!(candidates(&company, &run, "%").await?, json!([]));

        let err = candidates(&outsider, &run, "")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = candidates(&learner, &run, "")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = candidates(&company, &foreign_run, "")
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        db.actor(
            &company,
            &format!(
                "select public.manage_course_enrolment({},{},'enrolled')",
                q(&run),
                q(&learner)
            ),
        )
        .await?;
        assert_eq!(candidates(&company, &run, "").await?, json!([]));

        let eligible = call(
            &db,
            &learner,
            &format!("public.course_withdrawal_window({})", q(&run)),
        )
        .await?;
        assert_lms_response("course_withdrawal_window", &eligible)?;
        assert_eq!(eligible["can_withdraw"], json!(true));
        assert_eq!(
            db.actor(
                &learner,
                "set local request.path='/rpc/course_withdrawal_window';select public.require_portal_access() is null",
            )
            .await?,
            "f"
        );
        let err = call(
            &db,
            &company,
            &format!("public.course_withdrawal_window({})", q(&run)),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let err = call(
            &db,
            &stranger,
            &format!("public.course_withdrawal_window({})", q(&run)),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        db.sql(&format!(
            "update public.course_sessions set starts_at=now()+interval '6 days',ends_at=now()+interval '7 days'\n\
             where course_run_id={}",
            q(&run)
        ))
        .await?;
        assert_eq!(
            call(
                &db,
                &learner,
                &format!("public.course_withdrawal_window({})", q(&run))
            )
            .await?["can_withdraw"],
            json!(false)
        );
        let err = db
            .actor(
                &learner,
                &format!("select public.cancel_own_course_enrolment({})", q(&run)),
            )
            .await
            .expect_err("expected 22023");
        assert!(err.matches("22023"), "{err}");

        db.sql(&format!(
            "update public.course_sessions set starts_at=now()+interval '12 days',ends_at=now()+interval '13 days'\n\
             where course_run_id={}",
            q(&run)
        ))
        .await?;
        db.actor(
            &learner,
            &format!("select public.cancel_own_course_enrolment({})", q(&run)),
        )
        .await?;
        let candidate_ids_after: Vec<String> = candidates(&company, &run, "")
            .await?
            .as_array()
            .ok_or_else(|| QaError::new("candidates must be array"))?
            .iter()
            .map(|row| {
                row["user_id"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| QaError::new("candidate missing user_id"))
            })
            .collect::<Result<_, _>>()?;
        assert_eq!(candidate_ids_after, vec![learner.clone()]);
        assert_eq!(
            call(
                &db,
                &company,
                &format!("public.course_enrolments({})", q(&run))
            )
            .await?[0]["status"],
            json!("removed")
        );
        let err = call(
            &db,
            &learner,
            &format!("public.course_withdrawal_window({})", q(&run)),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!("PASS scoped course candidates, own withdrawal window and committed future cancellation");

        // The integration requires Premium in the internal edition.
        call(
            &db,
            &admin,
            &format!(
                "public.set_company_premium({},true,0,{})",
                q(&org),
                q(&random_uuid())
            ),
        )
        .await?;
        let manual_run = random_uuid();
        let integration_run = random_uuid();
        db.sql(&format!(
            "insert into public.course_runs(id,organisation_id,template_id,published) values\n\
               ({},{},{},true),({},{},{},true);",
            q(&manual_run),
            q(&org),
            q(&template),
            q(&integration_run),
            q(&org),
            q(&template),
        ))
        .await?;
        let integration_key = call(
            &db,
            &admin,
            &format!(
                "public.issue_scoped_company_integration_key({},'Fictional enrolment',now()+interval '1 day',null,null,'enrolments.write')",
                q(&org)
            ),
        )
        .await?;
        let secret = integration_key["credential"]
            .as_str()
            .and_then(|c| c.split('_').nth(2))
            .ok_or_else(|| QaError::new("integration credential missing secret segment"))?;
        let digest = sha256_hex(secret.as_bytes());
        let integration_key_id = integration_key["id"]
            .as_str()
            .ok_or_else(|| QaError::new("integration_key missing id"))?;

        let removal_tag = random_uuid();
        let manual_tag = random_uuid();
        let integration_tag = random_uuid();

        let removal_handle = {
            let db = db.clone();
            let company = company.clone();
            let org = org.clone();
            let learner = learner.clone();
            let removal_tag = removal_tag.clone();
            let manual_tag = manual_tag.clone();
            let integration_tag = integration_tag.clone();
            tokio::spawn(async move {
                let raw = db
                    .actor(
                        &company,
                        &format!(
                            "set local application_name={};\n\
                             select public.remove_company_participant({},{},2,{});\n\
                             reset role;\n\
                             do $barrier$ declare deadline timestamptz := clock_timestamp()+interval '10 seconds'; begin loop\n\
                               perform pg_stat_clear_snapshot();\n\
                               exit when (select count(*) from pg_stat_activity where datname=current_database()\n\
                                 and application_name in ({},{}) and wait_event_type='Lock')=2;\n\
                               if clock_timestamp()>deadline then raise exception 'Both enrolment callers must wait for company removal'; end if;\n\
                               perform pg_sleep(0.03);\n\
                             end loop; end;$barrier$",
                            q(&removal_tag),
                            q(&org),
                            q(&learner),
                            q(&random_uuid()),
                            q(&manual_tag),
                            q(&integration_tag),
                        ),
                    )
                    .await?;
                Ok::<Value, QaError>(serde_json::from_str(&raw)?)
            })
        };

        let readiness_deadline = Instant::now() + Duration::from_millis(5_000);
        while db
            .sql(&format!(
                "select exists(select 1 from pg_stat_activity where datname=current_database()\n\
                 and application_name={} and wait_event='PgSleep')",
                q(&removal_tag)
            ))
            .await?
            != "t"
        {
            assert!(
                Instant::now() < readiness_deadline,
                "Company removal did not reach its transaction barrier"
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }

        let manual_sql = format!(
            "set local application_name={};set local statement_timeout='15s';\n\
             select public.manage_course_enrolment({},{},'enrolled')",
            q(&manual_tag),
            q(&manual_run),
            q(&learner),
        );
        let integration_sql = format!(
            "begin;set local application_name={};set local statement_timeout='15s';set local role service_role;\n\
             select public.integration_course_operation({},{},'enrol',{},{});commit;",
            q(&integration_tag),
            q(integration_key_id),
            q(&digest),
            q(&integration_run),
            q(&learner_id),
        );
        let (manual_enrolment, integration_enrolment) =
            tokio::join!(db.actor(&company, &manual_sql), db.sql(&integration_sql),);

        let removed = removal_handle
            .await
            .map_err(|e| QaError::new(format!("removal task panicked: {e}")))??;
        let manual_err = manual_enrolment.expect_err("expected manual enrolment 42501");
        assert!(manual_err.matches("42501"), "{manual_err}");
        let integration_raw = integration_enrolment?;
        let integration_json: Value = serde_json::from_str(&integration_raw)?;
        assert_eq!(integration_json, json!({ "status": "not_found" }));

        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_enrolments\n\
                 where course_run_id in ({},{}) and user_id={}",
                q(&manual_run),
                q(&integration_run),
                q(&learner)
            ))
            .await?,
            "0"
        );
        assert_lms_response("remove_company_participant", &removed)?;
        assert_eq!(
            removed,
            json!({
                "status": "removed",
                "organisation_id": org,
                "user_id": learner,
                "version": 3,
            })
        );
        call(
            &db,
            &admin,
            &format!(
                "public.set_company_premium({},false,1,{})",
                q(&org),
                q(&random_uuid())
            ),
        )
        .await?;

        let history_after_removal = history(&company, &org, 25, None).await?;
        let recorded_actions: Vec<&str> = history_after_removal["items"]
            .as_array()
            .ok_or_else(|| QaError::new("items must be array"))?
            .iter()
            .map(|item| {
                item["kind"]
                    .as_str()
                    .ok_or_else(|| QaError::new("item missing kind"))
            })
            .collect::<Result<_, _>>()?;
        assert_eq!(
            recorded_actions
                .iter()
                .filter(|&&kind| kind == "course_enrolment_changed")
                .count(),
            2
        );
        assert_eq!(
            recorded_actions
                .iter()
                .filter(|&&kind| kind == "association_removed")
                .count(),
            1
        );
        println!("PASS company link request, consent, retained history and concurrent enrolment after membership removal");

        call(
            &db,
            &admin,
            &format!(
                "public.set_company_premium({},true,0,{})",
                q(&foreign),
                q(&random_uuid())
            ),
        )
        .await?;
        db.actor(
            &admin,
            &format!(
                "select public.set_account_roles_with_organisation({},array['participant','lecturer','client'],{})",
                q(&learner),
                q(&foreign)
            ),
        )
        .await?;
        let mixed = call(&db, &learner, "public.account_me()").await?;
        assert_eq!(mixed["roles"], json!(["client", "lecturer", "participant"]));
        assert_eq!(
            call(
                &db,
                &learner,
                &format!("public.course_workspace({})", q(&foreign_run))
            )
            .await?["access"]["client"],
            json!(true)
        );
        let err = call(
            &db,
            &learner,
            &format!("public.course_workspace({})", q(&run)),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        assert_eq!(
            request(&company, &learner_id, &random_uuid(), &org).await?,
            expected
        );
        let mixed_invites =
            call(&db, &learner, "public.my_company_participant_invitations()").await?;
        let mixed_arr = mixed_invites
            .as_array()
            .ok_or_else(|| QaError::new("mixed_invites must be array"))?;
        assert_eq!(mixed_arr.len(), 1);
        assert_eq!(mixed_arr[0]["organisation_id"], json!(org));
        let mixed_version = mixed_arr[0]["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("mixed invite missing version"))?;
        accept(&learner, mixed_version, &random_uuid(), &org).await?;

        let err = call(
            &db,
            &learner,
            &format!("public.course_workspace({})", q(&run)),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");

        db.actor(
            &company,
            &format!(
                "select public.manage_course_enrolment({},{},'enrolled')",
                q(&run),
                q(&learner)
            ),
        )
        .await?;
        let mixed_course = call(
            &db,
            &learner,
            &format!("public.course_workspace({})", q(&run)),
        )
        .await?;
        assert_eq!(mixed_course["access"]["learner"], json!(true));
        assert_eq!(mixed_course["access"]["client"], json!(false));
        assert_eq!(mixed_course["access"]["teacher"], json!(false));
        assert_eq!(
            call(
                &db,
                &learner,
                &format!("public.course_withdrawal_window({})", q(&run))
            )
            .await?["can_withdraw"],
            json!(true)
        );
        db.actor(
            &learner,
            &format!("select public.cancel_own_course_enrolment({})", q(&run)),
        )
        .await?;
        let err = call(
            &db,
            &learner,
            &format!("public.course_workspace({})", q(&run)),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        assert_eq!(
            call(
                &db,
                &learner,
                &format!("public.course_workspace({})", q(&foreign_run))
            )
            .await?["access"]["client"],
            json!(true)
        );

        db.actor(
            &admin,
            &format!(
                "select public.set_account_roles({},array['lecturer','participant'])",
                q(&learner)
            ),
        )
        .await?;
        let err = call(
            &db,
            &learner,
            &format!("public.course_workspace({})", q(&foreign_run)),
        )
        .await
        .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        let me_roles = call(&db, &learner, "public.account_me()").await?;
        assert!(
            me_roles["roles"]
                .as_array()
                .ok_or_else(|| QaError::new("roles must be array"))?
                .iter()
                .any(|r| r == "lecturer")
        );

        let participants = call(
            &db,
            &company,
            &format!("public.company_participants({})", q(&org)),
        )
        .await?;
        let membership = participants
            .as_array()
            .ok_or_else(|| QaError::new("participants must be array"))?
            .iter()
            .find(|row| row["user_id"] == learner)
            .ok_or_else(|| QaError::new("missing learner membership"))?;
        let membership_version = membership["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("membership missing version"))?;
        call(
            &db,
            &company,
            &format!(
                "public.set_company_participant_reference({},{},'Private fictional reference',{membership_version})",
                q(&org),
                q(&learner)
            ),
        )
        .await?;
        let before_move = history(&company, &org, 25, None).await?;
        assert!(
            before_move["items"]
                .as_array()
                .ok_or_else(|| QaError::new("items must be array"))?
                .iter()
                .any(|item| item["kind"] == "reference_changed")
        );
        assert!(!before_move.to_string().contains("Private fictional reference"));

        db.sql(&format!(
            "update public.course_runs set organisation_id={} where id={}",
            q(&foreign),
            q(&run)
        ))
        .await?;
        assert_eq!(history(&company, &org, 25, None).await?, before_move);
        assert_eq!(
            history(&outsider, &foreign, 25, None).await?,
            json!({ "items": [], "has_more": false })
        );

        // The same request ID is independently scoped to each company actor.
        let concurrent_learner_id = luminovia_id(&db, &stranger).await?;
        let concurrent_key = random_uuid();
        let own_link = || request(&company, &concurrent_learner_id, &concurrent_key, &org);
        let foreign_link = || request(&outsider, &concurrent_learner_id, &concurrent_key, &foreign);
        let (l1, l2, l3, l4) =
            tokio::try_join!(own_link(), foreign_link(), own_link(), foreign_link())?;
        assert_eq!(vec![l1, l2, l3, l4], vec![expected; 4]);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_participant_link_requests\n\
                 where request_id={} and target_user_id={}",
                q(&concurrent_key),
                q(&stranger)
            ))
            .await?,
            "2"
        );

        let concurrent_invitations =
            call(&db, &stranger, "public.my_company_participant_invitations()").await?;
        assert_lms_response(
            "my_company_participant_invitations",
            &concurrent_invitations,
        )?;
        let concurrent_arr = concurrent_invitations
            .as_array()
            .ok_or_else(|| QaError::new("concurrent_invitations must be array"))?;
        let mut got_orgs: Vec<&str> = concurrent_arr
            .iter()
            .map(|row| {
                row["organisation_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("invitation missing organisation_id"))
            })
            .collect::<Result<_, _>>()?;
        got_orgs.sort_unstable();
        let mut expected_orgs = vec![org.as_str(), foreign.as_str()];
        expected_orgs.sort_unstable();
        assert_eq!(got_orgs, expected_orgs);

        for (manager, scope) in [(&company, &org), (&outsider, &foreign)] {
            let rows = call(
                &db,
                manager,
                &format!("public.company_participants({})", q(scope)),
            )
            .await?;
            assert!(
                rows.as_array()
                    .ok_or_else(|| QaError::new("company_participants must be array"))?
                    .iter()
                    .all(|row| row["user_id"] != stranger)
            );
        }

        let own_invitation = concurrent_arr
            .iter()
            .find(|row| row["organisation_id"] == org)
            .ok_or_else(|| QaError::new("missing own invitation"))?;
        let own_inv_version = own_invitation["version"]
            .as_i64()
            .ok_or_else(|| QaError::new("own invitation missing version"))?;
        let concurrent_consent = || accept(&stranger, own_inv_version, &random_uuid(), &org);
        let (c1, c2) = tokio::join!(concurrent_consent(), concurrent_consent());
        let outcomes = [c1, c2];
        assert_eq!(outcomes.iter().filter(|r| r.is_ok()).count(), 1);
        let denied = outcomes
            .iter()
            .find_map(|r| r.as_ref().err())
            .ok_or_else(|| QaError::new("expected one rejected consent"))?;
        assert!(denied.matches("42501"), "{denied}");

        let accepted_participants = call(
            &db,
            &company,
            &format!("public.company_participants({})", q(&org)),
        )
        .await?;
        assert_eq!(
            accepted_participants
                .as_array()
                .ok_or_else(|| QaError::new("company_participants must be array"))?
                .iter()
                .filter(|row| row["user_id"] == stranger)
                .count(),
            1
        );
        let remaining_invitations =
            call(&db, &stranger, "public.my_company_participant_invitations()").await?;
        let remaining_orgs: Vec<&str> = remaining_invitations
            .as_array()
            .ok_or_else(|| QaError::new("remaining_invitations must be array"))?
            .iter()
            .map(|row| {
                row["organisation_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("invitation missing organisation_id"))
            })
            .collect::<Result<_, _>>()?;
        assert_eq!(remaining_orgs, vec![foreign.as_str()]);
        assert_eq!(
            call(
                &db,
                &outsider,
                &format!("public.company_participants({})", q(&foreign))
            )
            .await?,
            json!([])
        );
        println!(
            "PASS concurrent two-company links stay unique and require independent participant consent"
        );

        assert!(
            !history(&company, &org, 25, None).await?["items"]
                .as_array()
                .ok_or_else(|| QaError::new("items must be array"))?
                .is_empty()
        );
        let err = history(&outsider, &org, 25, None)
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "{err}");
        println!(
            "PASS composable roles and bounded company history preserve opaque requests, prior consent and event-time organisation scope"
        );
        Ok(())
    })
    .await
    .expect("db_company_participant_link failed");
}

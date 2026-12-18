use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{TestDatabase, q};
use crate::qa::takeover::takeover_company_fixture;
use crate::qa::util::{QaError, random_uuid};

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

fn with_fields(base: &Value, extra: Value) -> Value {
    let mut map = base.as_object().cloned().unwrap_or_default();
    if let Some(ext) = extra.as_object() {
        for (k, v) in ext {
            map.insert(k.clone(), v.clone());
        }
    }
    Value::Object(map)
}

async fn save_course(
    db: &TestDatabase,
    user: &str,
    kind: &str,
    target: Option<&str>,
    payload: &Value,
) -> Result<String, QaError> {
    let target_sql = match target {
        Some(t) => q(t),
        None => "null".to_owned(),
    };
    db.actor(
        user,
        &format!(
            "select public.save_course_{kind}({target_sql},{}::jsonb)",
            q(&payload.to_string())
        ),
    )
    .await
}

async fn ready(db: &TestDatabase, who: &str, company: &str) -> Result<String, QaError> {
    db.actor(
        who,
        &format!(
            "select has_framework_contract from public.client_organisations() where id={}",
            q(company)
        ),
    )
    .await
}

async fn copy_template(db: &TestDatabase, user: &str, id: &str) -> Result<String, QaError> {
    db.actor(
        user,
        &format!(
            "select public.duplicate_course_template({},'Fictional copy')",
            q(id)
        ),
    )
    .await
}

/// Ported from `scripts/company-course-template-db-tests.mjs`.
/// Verifies live company and template boundaries in a disposable PostgreSQL database.
#[tokio::test]
async fn db_company_course_template() {
    if !qa::require_portal_test_mode("db_company_course_template") {
        return;
    }

    qa::db::with_default_test_database("company_course_authoring", |db| async move {
        let manager = random_uuid();
        let customer = random_uuid();
        let peer = random_uuid();
        let other_customer = random_uuid();
        let lecturer = random_uuid();
        let org = random_uuid();
        let other_org = random_uuid();
        let internal = random_uuid();
        let multi = random_uuid();

        let accounts = [
            (&manager, "management"),
            (&customer, "client"),
            (&peer, "client"),
            (&other_customer, "client"),
            (&lecturer, "lecturer"),
            (&multi, "client"),
            (&multi, "lecturer"),
        ];
        let unique_users = [
            &manager,
            &customer,
            &peer,
            &other_customer,
            &lecturer,
            &multi,
        ];
        let users_sql = unique_users
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = accounts
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at)
      values {users_sql};
    insert into public.user_roles(user_id,role)
      values {roles_sql};
    insert into public.organisations(id,name)
      values ({org_q},'Fictional company'),({other_org_q},'Other fictional company');
    insert into public.client_organisation_memberships(user_id,organisation_id)
      values ({cust_q},{org_q}),({peer_q},{org_q}),({other_cust_q},{other_org_q}),
        ({multi_q},{org_q}),({multi_q},{other_org_q});
    insert into public.course_templates(id,title) values ({internal_q},'Internal template');
  ",
            org_q = q(&org),
            other_org_q = q(&other_org),
            cust_q = q(&customer),
            peer_q = q(&peer),
            other_cust_q = q(&other_customer),
            multi_q = q(&multi),
            internal_q = q(&internal),
        ))
        .await?;

        let template = json!({
            "title": "Fictional Linux practice day",
            "syllabus": "Practise file permissions",
        });
        let forbidden = "42501";
        let invalid = "22023";

        assert_eq!(ready(&db, &customer, &org).await?, "f");
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "template",
                None,
                &with_fields(&template, json!({ "owner_organisation_id": org })),
            )
            .await,
            "PT403",
        );
        takeover_company_fixture(&db, &manager, &org).await?;
        assert_eq!(ready(&db, &customer, &org).await?, "t");
        assert_eq!(ready(&db, &multi, &other_org).await?, "f");
        assert_eq!(ready(&db, &other_customer, &org).await?, "");
        assert_err_matches(
            save_course(
                &db,
                &multi,
                "template",
                None,
                &with_fields(&template, json!({ "owner_organisation_id": other_org })),
            )
            .await,
            "PT403",
        );
        takeover_company_fixture(&db, &manager, &other_org).await?;

        let own_template = save_course(
            &db,
            &customer,
            "template",
            None,
            &with_fields(&template, json!({ "owner_organisation_id": org })),
        )
        .await?;
        let edited = with_fields(
            &template,
            json!({ "prerequisites": "Use a practice environment" }),
        );
        let other_template = save_course(
            &db,
            &other_customer,
            "template",
            None,
            &with_fields(&template, json!({ "owner_organisation_id": other_org })),
        )
        .await?;

        // An edit needs an explicit company. Membership in the target company is not a substitute.
        assert_err_matches(
            save_course(&db, &multi, "template", Some(&other_template), &edited).await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &multi,
                "template",
                Some(&other_template),
                &with_fields(&edited, json!({ "owner_organisation_id": org })),
            )
            .await,
            forbidden,
        );
        assert_eq!(
            save_course(
                &db,
                &multi,
                "template",
                Some(&other_template),
                &with_fields(&edited, json!({ "owner_organisation_id": other_org })),
            )
            .await?,
            other_template
        );
        let own_edit = with_fields(&edited, json!({ "owner_organisation_id": org }));
        assert_eq!(
            save_course(&db, &peer, "template", Some(&own_template), &own_edit).await?,
            own_template
        );
        assert_eq!(
            db.actor(
                &customer,
                &format!(
                    "select prerequisites from public.course_templates where id={}",
                    q(&own_template)
                ),
            )
            .await?,
            edited["prerequisites"]
                .as_str()
                .expect("prerequisites string")
        );
        assert_eq!(
            db.actor(
                &other_customer,
                &format!(
                    "select count(*) from public.course_templates where id={}",
                    q(&own_template)
                ),
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.actor(
                &customer,
                &format!(
                    "select count(*) from public.course_templates where id in ({},{})",
                    q(&other_template),
                    q(&internal)
                ),
            )
            .await?,
            "0"
        );

        assert_err_matches(copy_template(&db, &multi, &other_template).await, forbidden);
        assert_err_matches(copy_template(&db, &customer, &own_template).await, forbidden);
        let own_copy = copy_template(&db, &manager, &own_template).await?;
        let neutral_copy = copy_template(&db, &manager, &internal).await?;
        assert_eq!(
            db.actor(
                &customer,
                &format!(
                    "select owner_organisation_id from public.course_templates where id={}",
                    q(&own_copy)
                ),
            )
            .await?,
            org
        );
        assert_eq!(
            db.actor(
                &other_customer,
                &format!(
                    "select count(*) from public.course_templates where id={}",
                    q(&own_copy)
                ),
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select owner_organisation_id is null from public.course_templates where id={}",
                q(&neutral_copy)
            ))
            .await?,
            "t"
        );
        assert_err_matches(
            save_course(&db, &customer, "template", None, &template).await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "template",
                None,
                &with_fields(&template, json!({ "owner_organisation_id": other_org })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "template",
                Some(&own_template),
                &with_fields(&edited, json!({ "owner_organisation_id": other_org })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &other_customer,
                "template",
                Some(&own_template),
                &own_edit,
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(&db, &customer, "template", Some(&internal), &template).await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &lecturer,
                "template",
                None,
                &with_fields(&template, json!({ "owner_organisation_id": org })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "template",
                Some(&own_template),
                &with_fields(&own_edit, json!({ "building_block_id": random_uuid() })),
            )
            .await,
            invalid,
        );

        let draft = json!({
            "template_id": own_template,
            "organisation_id": org,
            "time_zone": "Europe/Berlin",
            "delivery_type": "online",
            "venue": "",
            "published": false,
            "archived": false,
            "sessions": [{
                "starts_at": "2030-03-26T10:00:00+01:00",
                "ends_at": "2030-03-26T12:00:00+01:00",
            }],
        });
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "run",
                None,
                &with_fields(&draft, json!({ "published": true })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "run",
                None,
                &with_fields(&draft, json!({ "archived": true })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "run",
                None,
                &with_fields(&draft, json!({ "organisation_id": other_org })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &multi,
                "run",
                None,
                &with_fields(&draft, json!({ "template_id": other_template })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "run",
                None,
                &with_fields(&draft, json!({ "template_id": internal })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &other_customer,
                "run",
                None,
                &with_fields(&draft, json!({ "organisation_id": other_org })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            save_course(&db, &lecturer, "run", None, &draft).await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "run",
                None,
                &with_fields(&draft, json!({ "sessions": [] })),
            )
            .await,
            invalid,
        );
        // Neither global management nor direct maintenance writes can persist a cross-company run.
        assert_err_matches(
            save_course(
                &db,
                &manager,
                "run",
                None,
                &with_fields(&draft, json!({ "template_id": other_template })),
            )
            .await,
            invalid,
        );
        assert_err_matches(
            db.sql(&format!(
                "update public.course_templates set owner_organisation_id={} where id={}",
                q(&org),
                q(&other_template)
            ))
            .await,
            invalid,
        );
        let neutral_run = save_course(
            &db,
            &manager,
            "run",
            None,
            &with_fields(&draft, json!({ "template_id": neutral_copy })),
        )
        .await?;
        assert!(!neutral_run.is_empty());

        save_course(
            &db,
            &customer,
            "template",
            Some(&own_template),
            &with_fields(&own_edit, json!({ "archived": true })),
        )
        .await?;
        assert_err_matches(
            save_course(&db, &customer, "run", None, &draft).await,
            forbidden,
        );
        save_course(&db, &customer, "template", Some(&own_template), &own_edit).await?;
        let saved = save_course(&db, &customer, "run", None, &draft).await?;
        assert_eq!(
            db.actor(
                &peer,
                &format!(
                    "select published from public.course_runs where id={}",
                    q(&saved)
                ),
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.actor(
                &manager,
                &format!(
                    "select published from public.course_runs where id={}",
                    q(&saved)
                ),
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.actor(
                &peer,
                &format!(
                    "select count(*) from public.course_sessions where course_run_id={}",
                    q(&saved)
                ),
            )
            .await?,
            "1"
        );
        for user in [&lecturer, &other_customer] {
            assert_eq!(
                db.actor(
                    user,
                    &format!(
                        "select count(*) from public.course_runs where id={}",
                        q(&saved)
                    ),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    user,
                    &format!(
                        "select count(*) from public.course_sessions where course_run_id={}",
                        q(&saved)
                    ),
                )
                .await?,
                "0"
            );
        }
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where course_run_id={}",
                q(&saved)
            ))
            .await?,
            "0"
        );
        let snapshot = db
            .actor_json(
                &customer,
                &format!(
                    "select public.company_course_draft_snapshot({},{})",
                    q(&org),
                    q(&saved)
                ),
            )
            .await?;
        let reviewed_draft =
            with_fields(&draft, json!({ "expected_revision": snapshot["revision"] }));
        assert_eq!(
            save_course(
                &db,
                &customer,
                "run",
                Some(&saved),
                &with_fields(&reviewed_draft, json!({ "venue": "Updated company draft" })),
            )
            .await?,
            saved
        );
        assert_err_matches(
            save_course(&db, &other_customer, "run", Some(&saved), &reviewed_draft).await,
            forbidden,
        );
        assert_err_matches(
            save_course(
                &db,
                &multi,
                "run",
                Some(&saved),
                &with_fields(&reviewed_draft, json!({ "template_id": other_template })),
            )
            .await,
            forbidden,
        );
        assert_err_matches(
            db.actor(
                &customer,
                &format!("select public.set_course_visibility({},true,false)", q(&saved)),
            )
            .await,
            forbidden,
        );
        db.actor(
            &manager,
            &format!("select public.set_course_visibility({},true,false)", q(&saved)),
        )
        .await?;
        assert_err_matches(
            save_course(&db, &customer, "run", Some(&saved), &reviewed_draft).await,
            forbidden,
        );
        assert_eq!(
            db.actor(
                &lecturer,
                &format!(
                    "select count(*) from public.course_runs where id={}",
                    q(&saved)
                ),
            )
            .await?,
            "0"
        );
        assert_err_matches(
            save_course(
                &db,
                &customer,
                "template",
                Some(&own_template),
                &with_fields(&template, json!({ "owner_organisation_id": org })),
            )
            .await,
            "course_locked",
        );
        assert_eq!(
            save_course(&db, &manager, "template", Some(&own_template), &template).await?,
            own_template
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(&customer)
        ))
        .await?;
        assert_err_matches(
            save_course(&db, &customer, "template", Some(&own_template), &own_edit).await,
            forbidden,
        );
        assert_err_matches(
            save_course(&db, &customer, "run", None, &draft).await,
            forbidden,
        );
        assert_eq!(
            db.actor(
                &customer,
                &format!(
                    "select count(*) from public.course_templates where id={}",
                    q(&own_template)
                ),
            )
            .await?,
            "0"
        );
        println!(
            "PASS company template authoring, private draft, management publication, and live membership isolation"
        );

        Ok(())
    })
    .await
    .expect("db_company_course_template failed");
}

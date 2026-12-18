//! Ported from `scripts/delegated-people-db-tests.mjs`.
//! Exercises the live role, company and qualification boundaries with migrated PostgreSQL.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejects_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err("expected SQL/RPC rejection");
    assert!(
        err.matches(code),
        "expected error matching '{code}', got {err}"
    );
}

async fn call_public(db: &TestDatabase, who: &str, expression: &str) -> Result<String, QaError> {
    db.actor(who, &format!("select public.{expression}")).await
}

async fn call_public_json(
    db: &TestDatabase,
    who: &str,
    expression: &str,
) -> Result<Value, QaError> {
    let raw = call_public(db, who, expression).await?;
    Ok(serde_json::from_str(&raw)?)
}

#[tokio::test]
async fn db_delegated_people() {
    if !qa::require_portal_test_mode("db_delegated_people") {
        return;
    }

    with_default_test_database("delegated_people", |db| async move {
        let roles = [
            "admin",
            "management",
            "client",
            "client",
            "lecturer",
            "participant",
        ];
        let users: [String; 6] = std::array::from_fn(|_| random_uuid());
        let org = random_uuid();
        let foreign_org = random_uuid();
        let topic = random_uuid();

        let auth_users_values = users
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let user_roles_values = users
            .iter()
            .zip(roles.iter())
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let [admin, manager, company, other_company, lecturer, learner] = users;

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      {auth_users_values};
    insert into public.user_roles(user_id,role) values
      {user_roles_values};
    update public.profiles set display_name='Initial learner' where id={};
    insert into public.organisations(id,name) values
      ({},'Fictional company'),({},'Other fictional company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values
      ({},{}),({},{});
    insert into public.topics(id,label_de,label_en,kind) values
      ({},'Beispielthema','Fictional topic','topic');
  ",
            q(&learner),
            q(&org),
            q(&foreign_org),
            q(&company),
            q(&org),
            q(&other_company),
            q(&foreign_org),
            q(&topic),
        ))
        .await?;

        let expertise = |who: &str, target: &str, add: bool| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!("set_lecturer_expertise({},{},{add})", q(target), q(&topic));
            async move { call_public(&db, &who, &expr).await }
        };
        let review = || {
            let db = db.clone();
            let manager = manager.clone();
            let expr = format!("qualification_review({},{})", q(&lecturer), q(&topic));
            async move { call_public_json(&db, &manager, &expr).await }
        };
        let attest = |who: &str, verified: bool, version: i64| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!(
                "attest_qualification({},{},{verified},null,null,{version},{})",
                q(&lecturer),
                q(&topic),
                q(&random_uuid()),
            );
            async move { call_public(&db, &who, &expr).await }
        };

        assert_rejects_code(expertise(&company, &lecturer, true).await, "42501");
        assert_rejects_code(expertise(&manager, &learner, true).await, "22023");
        expertise(&manager, &lecturer, true).await?;
        expertise(&admin, &lecturer, true).await?;
        assert_eq!(review().await?["verified"], false);
        attest(&manager, true, 0).await?;
        assert_rejects_code(expertise(&admin, &lecturer, false).await, "PT409");
        attest(&admin, false, 1).await?;
        expertise(&manager, &lecturer, false).await?;
        assert_rejects_code(review().await, "22023");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.qualification_events where user_id={}",
                q(&lecturer)
            ))
            .await?,
            "3"
        );
        db.sql(&format!(
            "update public.topics set archived_at=now() where id={}",
            q(&topic)
        ))
        .await?;
        assert_rejects_code(expertise(&admin, &lecturer, true).await, "22023");
        println!(
            "PASS staff assign expertise independently of verification and preserve the review trail"
        );

        let identify = |who: &str, org_id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!("company_participant_profile({},{})", q(&learner), q(org_id));
            async move { call_public_json(&db, &who, &expr).await }
        };
        let save = |who: &str, edit: &Value, previous: &Value| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!(
                "save_company_participant_profile({},{},{}::jsonb,{}::jsonb)",
                q(&learner),
                q(&org),
                q(&edit.to_string()),
                q(&previous.to_string()),
            );
            async move { call_public_json(&db, &who, &expr).await }
        };
        let premium = |org_id: &str, enabled: bool, version: i64| {
            let db = db.clone();
            let admin = admin.clone();
            let expr = format!(
                "set_company_premium({},{enabled},{version},{})",
                q(org_id),
                q(&random_uuid()),
            );
            async move { call_public(&db, &admin, &expr).await }
        };

        let public_id = db
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&learner)
            ))
            .await?;

        let link = |who: &str, org_id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let expr = format!(
                "request_company_participant_link({},{},{})",
                q(org_id),
                q(&public_id),
                q(&random_uuid()),
            );
            async move { call_public(&db, &who, &expr).await }
        };
        let accept = |org_id: &str| {
            let db = db.clone();
            let learner = learner.clone();
            let expr = format!(
                "accept_company_participant_invitation({},1,{})",
                q(org_id),
                q(&random_uuid()),
            );
            async move { call_public(&db, &learner, &expr).await }
        };

        premium(&org, true, 0).await?;
        premium(&foreign_org, true, 0).await?;
        link(&company, &org).await?;
        assert_rejects_code(identify(&company, &org).await, "42501");
        accept(&org).await?;
        let original = identify(&company, &org).await?;
        let update = json!({
            "display_name": "Fictional learner",
            "locale": "en",
            "time_zone": "Australia/Brisbane",
        });
        assert_rejects_code(identify(&other_company, &org).await, "42501");
        assert_rejects_code(save(&other_company, &update, &original).await, "42501");
        let mut with_email = update.clone();
        with_email["email"] = json!("fake@example.invalid");
        assert_rejects_code(save(&company, &with_email, &original).await, "22023");
        assert_eq!(save(&company, &update, &original).await?, update);
        assert_rejects_code(save(&company, &original, &original).await, "40001");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where\n    actor_id={} and action='account.profile_updated' and resource_id={}\n    and details->>'organisation_id'={}",
                q(&company),
                q(&learner),
                q(&org),
            ))
            .await?,
            "1"
        );
        println!(
            "PASS company updates only permitted basic fields with a current membership and snapshot"
        );

        link(&other_company, &foreign_org).await?;
        accept(&foreign_org).await?;
        assert_rejects_code(identify(&company, &org).await, "42501");
        assert_rejects_code(save(&company, &original, &update).await, "42501");
        assert_rejects_code(identify(&other_company, &foreign_org).await, "42501");
        assert_eq!(save(&manager, &original, &update).await?, original);
        assert_eq!(save(&admin, &update, &original).await?, update);

        let client_account =
            call_public_json(&db, &manager, &format!("managed_profile({})", q(&company))).await?;
        let mut company_account_update = client_account.clone();
        company_account_update["display_name"] = json!("Fictional company contact");
        assert_eq!(
            call_public_json(
                &db,
                &manager,
                &format!(
                    "save_managed_profile({},{}::jsonb,{}::jsonb)",
                    q(&company),
                    q(&company_account_update.to_string()),
                    q(&client_account.to_string()),
                ),
            )
            .await?,
            company_account_update
        );
        let disabled: Value = serde_json::from_str(&premium(&org, false, 1).await?)?;
        assert_eq!(
            disabled,
            json!({
                "status": "updated",
                "enabled": false,
                "version": 2,
            })
        );
        assert_eq!(
            db.sql(&format!(
                "select private.standard_lms_read_enabled({})::text",
                q(&org)
            ))
            .await?,
            "true"
        );
        assert_eq!(identify(&manager, &org).await?, update);
        println!(
            "PASS staff access remains available through Standard LMS after Premium is disabled"
        );

        Ok(())
    })
    .await
    .expect("db_delegated_people failed");
}

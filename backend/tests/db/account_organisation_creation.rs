//! Ported from `scripts/account-organisation-creation-db-tests.mjs`.
//! Exercise account organisation creation and its actor-scoped retry contract.

use luminovia_backend::identifiers::is_uuid_lower;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected failure matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

#[tokio::test]
async fn db_account_organisation_creation() {
    if !qa::require_portal_test_mode("db_account_organisation_creation") {
        return;
    }

    with_default_test_database("account_org", |db| async move {
        let manager = random_uuid();
        let colleague = random_uuid();
        let learner = random_uuid();
        let request = random_uuid();
        let existing = random_uuid();
        let name = "Fictional Account Organisation";

        let create = |who: &str, request_id: &str, organisation_name: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let stmt = format!(
                "select public.create_account_organisation({},{})",
                q(request_id),
                q(organisation_name),
            );
            async move { db.actor(&who, &stmt).await }
        };

        let users_values = [&manager, &colleague, &learner]
            .iter()
            .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
    insert into auth.users(id,email,email_confirmed_at) values
      {users_values};
    insert into public.user_roles(user_id,role) values
      ({mgr},'management'),({col},'management'),({lrn},'participant');
    insert into public.role_permissions(role,permission) values
      ('management','organisations.manage') on conflict do nothing;
    insert into public.organisations(id,name) values ({ex},{org_name});
  ",
            mgr = q(&manager),
            col = q(&colleague),
            lrn = q(&learner),
            ex = q(&existing),
            org_name = q(name),
        ))
        .await?;

        assert_rejected(
            db.sql(&format!(
                "begin; set local role anon; select public.create_account_organisation({},{}); rollback;",
                q(&request),
                q(name),
            ))
            .await,
            "42501",
        );
        assert_rejected(create(&learner, &request, name).await, "42501");
        assert_rejected(create(&manager, &request, " \t\n").await, "22023");
        assert_rejected(
            create(&manager, &request, &"a".repeat(201)).await,
            "22023",
        );
        assert_rejected(
            db.actor(
                &manager,
                &format!("select public.create_account_organisation(null,{})", q(name)),
            )
            .await,
            "22023",
        );

        let padded_name = format!(" {name} ");
        let (created_res, retried_res) = tokio::join!(
            create(&manager, &request, name),
            create(&manager, &request, &padded_name),
        );
        let created = created_res?;
        let retried = retried_res?;
        assert!(
            is_uuid_lower(&created),
            "expected lowercase UUID, got {created}"
        );
        assert_eq!(retried, created);
        assert_ne!(created, existing);
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.organisations organisation
      where organisation.id={created_q} and organisation.name={name_q}
      and organisation.archived_at is null and not exists (
        select 1 from private.company_premium_settings premium
        where premium.organisation_id=organisation.id and premium.enabled
      )",
                created_q = q(&created),
                name_q = q(name),
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events
      where resource_id={} and actor_id={} and action='organisation.saved'",
                q(&created),
                q(&manager),
            ))
            .await?,
            "1"
        );
        assert_rejected(
            create(&manager, &request, "Different organisation").await,
            "22023",
        );

        let other = create(&colleague, &request, name).await?;
        assert_ne!(other, created);
        assert_ne!(other, existing);
        assert_eq!(create(&colleague, &request, name).await?, other);

        db.sql(&format!(
            "delete from public.user_roles where user_id={} and role='management'",
            q(&manager),
        ))
        .await?;
        assert_rejected(create(&manager, &request, name).await, "42501");
        assert_rejected(create(&manager, &random_uuid(), name).await, "42501");

        db.sql(&format!(
            "delete from public.organisations where id={}",
            q(&other),
        ))
        .await?;
        assert_rejected(create(&colleague, &request, name).await, "22023");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.organisations where name={}",
                q(name),
            ))
            .await?,
            "2"
        );

        println!("Account organisation creation database checks passed.");
        Ok(())
    })
    .await
    .expect("db_account_organisation_creation failed");
}

//! Ported from `scripts/company-lms-activation-db-tests.mjs`.
//! Verify delegated activation independently from entitlement and retained Standard access.

use serde_json::Value;
use serde_json::json;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn assert_rejected<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected failure matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

async fn read_activation(db: &TestDatabase, id: &str, org_id: &str) -> Result<Value, QaError> {
    db.actor_json(
        id,
        &format!("select public.company_lms_activation({})", q(org_id)),
    )
    .await
}

async fn set_activation(
    db: &TestDatabase,
    id: &str,
    field: &str,
    enabled: bool,
    version: i64,
    org_id: &str,
) -> Result<Value, QaError> {
    db.actor_json(
        id,
        &format!(
            "select public.set_company_lms_activation({},{},{enabled},{version})",
            q(org_id),
            q(field),
        ),
    )
    .await
}

#[tokio::test]
async fn db_company_lms_activation() {
    if !qa::require_portal_test_mode("db_company_lms_activation") {
        return;
    }

    with_default_test_database("company_lms_activation", |db| async move {
        let org = random_uuid();
        let other = random_uuid();
        let admin = random_uuid();
        let management = random_uuid();
        let client = random_uuid();
        let participant = random_uuid();

        for (id, role) in [
            (&admin, "admin"),
            (&management, "management"),
            (&client, "client"),
            (&participant, "participant"),
        ] {
            let email = format!("{id}@example.invalid");
            db.sql(&format!(
                "insert into auth.users(id,email) values ({},{});
       insert into public.user_roles(user_id,role) values ({},{})",
                q(id),
                q(&email),
                q(id),
                q(role),
            ))
            .await?;
        }
        db.sql(&format!(
            "insert into public.organisations(id,name) values ({},'Example training'),({},'Other company');
    insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{})",
            q(&org),
            q(&other),
            q(&client),
            q(&org),
        ))
        .await?;

        assert_eq!(
            read_activation(&db, &client, &org).await?,
            json!({
                "entitled": false,
                "active": false,
                "delegated": false,
                "can_delegate": false,
                "version": 0,
            })
        );

        for denied in [
            read_activation(&db, &client, &other).await,
            read_activation(&db, &participant, &org).await,
            set_activation(&db, &client, "delegation", true, 0, &org).await,
            set_activation(&db, &client, "activation", true, 0, &other).await,
        ] {
            assert_rejected(denied, "42501");
        }

        assert_eq!(
            set_activation(&db, &management, "delegation", true, 0, &org).await?["version"],
            1
        );
        assert_rejected(
            set_activation(&db, &client, "activation", true, 1, &org).await,
            "42501",
        );

        let request_id = random_uuid();
        db.actor(
            &admin,
            &format!(
                "select public.set_company_premium({},true,1,{})",
                q(&org),
                q(&request_id),
            ),
        )
        .await?;

        assert_eq!(read_activation(&db, &client, &org).await?["active"], true);
        assert_eq!(
            set_activation(&db, &client, "activation", false, 2, &org).await?["active"],
            false
        );
        assert_eq!(
            db.sql(&format!("select private.company_premium_enabled({})", q(&org)))
                .await?,
            "f"
        );
        assert_rejected(
            set_activation(&db, &client, "activation", true, 2, &org).await,
            "40001",
        );
        assert_eq!(
            set_activation(&db, &client, "activation", true, 3, &org).await?["active"],
            true
        );
        assert_eq!(
            db.sql(&format!("select private.company_premium_enabled({})", q(&org)))
                .await?,
            "t"
        );

        set_activation(&db, &admin, "delegation", false, 4, &org).await?;
        assert_rejected(
            set_activation(&db, &client, "activation", false, 5, &org).await,
            "42501",
        );
        assert_eq!(
            set_activation(&db, &management, "activation", false, 5, &org).await?["entitled"],
            true
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where actor_id={} and action='company.lms_activation' and resource_id={}",
                q(&client),
                q(&org),
            ))
            .await?,
            "2"
        );

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now() where user_id={}",
            q(&client),
        ))
        .await?;
        assert_rejected(read_activation(&db, &client, &org).await, "42501");

        db.sql(&format!(
            "update public.organisations set archived_at=now() where id={}",
            q(&org),
        ))
        .await?;
        assert_rejected(
            set_activation(&db, &admin, "activation", true, 6, &org).await,
            "42501",
        );

        println!("PASS company LMS grants, self-service, scope, revision, archive, removal and audit");
        Ok(())
    })
    .await
    .expect("db_company_lms_activation failed");
}

//! Ported from `scripts/account-creation-db-tests.mjs`.
//! Actual account creation/role hierarchy and guest-only database boundaries.

use serde_json::Value;

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

fn assert_sql_state(err: &QaError, code: &str) {
    assert!(err.matches(code), "expected SQLSTATE {code}, got: {err}");
}

async fn service(db: &TestDatabase, text: &str) -> Result<String, QaError> {
    db.sql(&format!("begin;set local role service_role;{text};commit;"))
        .await
}

async fn reserve(
    db: &TestDatabase,
    who: &str,
    role: &str,
    org_id: Option<&str>,
    key: &str,
    email: &str,
) -> Result<Value, QaError> {
    let org_sql = org_id.map_or_else(|| "null".to_owned(), q);
    db.actor_json(
        who,
        &format!(
            "select public.reserve_account_creation({},'Fictional new user',{},{org_sql},{})",
            q(email),
            q(role),
            q(key),
        ),
    )
    .await
}

#[tokio::test]
async fn db_account_creation() {
    if !qa::require_portal_test_mode("db_account_creation") {
        return;
    }

    with_default_test_database("account_creation", |db| async move {
        let admin = random_uuid();
        let peer_admin = random_uuid();
        let manager = random_uuid();
        let lecturer = random_uuid();
        let guest = random_uuid();
        let retired = random_uuid();
        let org = random_uuid();

        let users_values = [&admin, &peer_admin, &manager, &lecturer, &guest, &retired]
            .into_iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values{users_values};\
             insert into public.user_roles(user_id,role) values\
             ('{admin}','admin'),('{peer_admin}','admin'),('{manager}','management'),\
             ('{lecturer}','lecturer'),('{guest}','guest'),('{retired}','participant');\
             insert into public.organisations(id,name) values('{org}','Fictional account creation company')"
        ))
        .await?;

        let mut created: Vec<(String, &'static str)> = Vec::new();
        for role in [
            "admin",
            "management",
            "senior_lecturer",
            "lecturer",
            "guest",
            "client",
            "participant",
        ] {
            let email = format!("created-{}@example.invalid", random_uuid());
            let key = random_uuid();
            let org_opt = (role == "client").then_some(org.as_str());
            let r = reserve(&db, &admin, role, org_opt, &key, &email).await?;
            let id = random_uuid();
            assert_eq!(r["status"], "reserved");
            let creation_id = r["creation_id"]
                .as_str()
                .ok_or_else(|| QaError::new("missing creation_id"))?;
            db.sql(&format!(
                "insert into auth.users(id,email) values('{id}',{})",
                q(&email)
            ))
            .await?;
            service(
                &db,
                &format!("select public.complete_account_creation('{creation_id}','{id}',true)"),
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select role from public.user_roles where user_id='{id}'"
                ))
                .await?,
                role
            );
            assert_eq!(
                reserve(&db, &admin, role, org_opt, &key, &email).await?["status"],
                "created"
            );
            if role == "client" {
                assert_eq!(
                    db.sql(&format!(
                        "select organisation_id from public.client_organisation_memberships where user_id='{id}'"
                    ))
                    .await?,
                    org
                );
            }
            created.push((id, role));
        }

        let err = reserve(
            &db,
            &manager,
            "admin",
            None,
            &random_uuid(),
            &format!("created-{}@example.invalid", random_uuid()),
        )
        .await
        .expect_err("manager cannot reserve admin");
        assert_sql_state(&err, "42501");

        let err = reserve(
            &db,
            &manager,
            "client",
            Some(&org),
            &random_uuid(),
            &format!("created-{}@example.invalid", random_uuid()),
        )
        .await
        .expect_err("manager cannot reserve client");
        assert_sql_state(&err, "42501");

        let err = reserve(
            &db,
            &admin,
            "owner",
            None,
            &random_uuid(),
            &format!("created-{}@example.invalid", random_uuid()),
        )
        .await
        .expect_err("admin cannot reserve owner");
        assert_sql_state(&err, "42501");

        let err = reserve(
            &db,
            &admin,
            "client",
            None,
            &random_uuid(),
            &format!("created-{}@example.invalid", random_uuid()),
        )
        .await
        .expect_err("client requires organisation");
        assert_sql_state(&err, "22023");

        let err = db
            .actor(
                &lecturer,
                &format!(
                    "select public.complete_account_creation('{}','{}',true)",
                    random_uuid(),
                    random_uuid()
                ),
            )
            .await
            .expect_err("lecturer cannot complete account creation");
        assert_sql_state(&err, "42501");

        let new_admin_id = created
            .iter()
            .find(|(_, role)| *role == "admin")
            .map(|(id, _)| id.as_str())
            .ok_or_else(|| QaError::new("missing created admin"))?;
        db.actor(
            &admin,
            &format!("select public.set_account_roles('{new_admin_id}',array['lecturer'])"),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select role from public.user_roles where user_id='{new_admin_id}'"
            ))
            .await?,
            "lecturer"
        );

        let err = db
            .actor(
                &admin,
                &format!(
                    "select public.set_account_roles('{admin}',array['admin','senior_lecturer'])"
                ),
            )
            .await
            .expect_err("admin cannot edit own roles");
        assert_sql_state(&err, "42501");

        db.actor(
            &admin,
            &format!("select public.set_account_roles('{peer_admin}',array['admin','lecturer'])"),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select array_agg(role order by role)::text\n        from public.user_roles where user_id='{peer_admin}'"
            ))
            .await?,
            "{admin,lecturer}"
        );

        let err = db
            .actor(
                &manager,
                &format!("select public.set_user_active('{peer_admin}',false)"),
            )
            .await
            .expect_err("manager cannot deactivate peer_admin");
        assert_sql_state(&err, "42501");

        db.actor(
            &admin,
            &format!("select public.set_user_active('{peer_admin}',false)"),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select active from public.profiles where id='{peer_admin}'"
            ))
            .await?,
            "f"
        );

        db.actor(
            &admin,
            &format!("select public.set_user_active('{peer_admin}',true)"),
        )
        .await?;
        db.actor(
            &admin,
            &format!("select public.set_account_roles('{peer_admin}',array['admin'])"),
        )
        .await?;

        let err = db
            .actor(
                &manager,
                &format!("select public.set_account_roles('{lecturer}',array['admin'])"),
            )
            .await
            .expect_err("manager cannot grant admin");
        assert_sql_state(&err, "42501");

        // A missing/unauthorised company binding must roll back the role edit.
        let err = db
            .actor(
                &admin,
                &format!(
                    "select public.set_account_roles_with_organisation('{lecturer}',array['client'],'{}')",
                    random_uuid()
                ),
            )
            .await
            .expect_err("missing company must reject");
        assert_sql_state(&err, "22023");
        assert_eq!(
            db.sql(&format!(
                "select role from public.user_roles where user_id='{lecturer}'"
            ))
            .await?,
            "lecturer"
        );

        db.actor(
            &admin,
            &format!(
                "select public.set_account_roles_with_organisation('{lecturer}',array['client'],'{org}')"
            ),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.client_organisation_memberships where user_id='{lecturer}' and organisation_id='{org}' and removed_at is null"
            ))
            .await?,
            "1"
        );

        db.actor(
            &admin,
            &format!("select public.set_account_roles('{lecturer}',array['lecturer'])"),
        )
        .await?;

        let revoked_email = format!("revoked-{}@example.invalid", random_uuid());
        let r = reserve(&db, &manager, "guest", None, &random_uuid(), &revoked_email).await?;
        let pending = random_uuid();
        let pending_creation_id = r["creation_id"]
            .as_str()
            .ok_or_else(|| QaError::new("missing creation_id"))?;
        db.sql(&format!(
            "insert into auth.users(id,email) values('{pending}',{});\
             delete from public.user_roles where user_id='{manager}'",
            q(&revoked_email)
        ))
        .await?;
        let err = service(
            &db,
            &format!("select public.complete_account_creation('{pending_creation_id}','{pending}',true)"),
        )
        .await
        .expect_err("revoked manager authority must reject");
        assert_sql_state(&err, "42501");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.user_roles where user_id='{pending}'"
            ))
            .await?,
            "0"
        );

        // PostgREST invokes this hook for every database role. Non-user requests
        // must never evaluate authenticated-only helpers (SQL AND is not a guard).
        db.sql("begin;set local role service_role;select public.require_portal_access();rollback;")
            .await?;
        db.sql("begin;set local role anon;select public.require_portal_access();rollback;")
            .await?;
        assert_eq!(db.actor(&guest, "select public.portal_access()").await?, "t");
        assert_eq!(
            db.actor(&guest, "select private.actor_active()").await?,
            "f"
        );
        assert_eq!(
            db.actor(&retired, "select public.portal_access()").await?,
            "f"
        );
        assert_eq!(
            db.actor(&guest, "select count(*) from public.profiles")
                .await?,
            "1"
        );
        assert_eq!(
            db.actor(&guest, "select count(*) from public.user_roles")
                .await?,
            "1"
        );
        db.actor(
            &guest,
            &format!("update public.profiles set display_name='Guest updated' where id='{guest}'"),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select display_name from public.profiles where id='{guest}'"
            ))
            .await?,
            "Guest updated"
        );

        let err = db
            .actor(
                &guest,
                &format!("update public.profiles set active=false where id='{guest}'"),
            )
            .await
            .expect_err("guest cannot update active");
        assert_sql_state(&err, "42501");

        for path in [
            "/rpc/people_directory",
            "/jobs",
            "/rpc/save_taxonomy_topic",
            "/rpc/account_users",
        ] {
            let err = db
                .actor(
                    &guest,
                    &format!(
                        "select set_config('request.path',{},true);select public.require_portal_access()",
                        q(path)
                    ),
                )
                .await
                .expect_err("guest must be denied non-profile paths");
            assert_sql_state(&err, "42501");
        }
        db.actor(
            &guest,
            "select set_config('request.path','/profiles',true);select public.require_portal_access()",
        )
        .await?;

        let err = db
            .actor(&guest, "select * from private.account_creation_requests")
            .await
            .expect_err("guest cannot read private.account_creation_requests");
        assert_sql_state(&err, "42501");

        println!(
            "PASS seven explicitly assigned account roles, company binding, idempotency and current authority; admin peer roles and activation with protected self roles, guest own-only profile and unconfirmed participant denial"
        );
        Ok(())
    })
    .await
    .expect("db_account_creation failed");
}

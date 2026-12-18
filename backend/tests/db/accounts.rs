//! PostgreSQL regression groups for accounts, roles and reserved invitations.
//! Ported from `scripts/accounts-db-tests.mjs`.

use std::collections::HashSet;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::db::{TestDatabase, q};

fn format_rpc_args(args: &[Value]) -> Result<String, qa::QaError> {
    let mut parts = Vec::with_capacity(args.len());
    for value in args {
        let formatted = match value {
            Value::Null => "null".to_owned(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::String(s) => q(s),
            other => {
                return Err(qa::QaError::new(format!(
                    "Unsupported RPC argument type in accounts test: {other}"
                )));
            }
        };
        parts.push(formatted);
    }
    Ok(parts.join(","))
}

fn account_contract_route(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "account_me" => Some(("/v1/me", "get")),
        "save_account_profile" => Some(("/v1/me", "patch")),
        "account_role_catalog" => Some(("/v1/roles", "get")),
        "set_account_roles" | "set_account_roles_with_organisation" => {
            Some(("/v1/users/{id}/roles", "put"))
        }
        "manage_client_organisation" => {
            Some(("/v1/users/{id}/organisations/{organisationId}", "put"))
        }
        _ => None,
    }
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[Value],
    aal: &str,
) -> Result<Value, qa::QaError> {
    let joined = format_rpc_args(args)?;
    let value = db
        .actor_with_aal(who, aal, &format!("select public.{name}({joined})"))
        .await?;
    if let Some((path, method)) = account_contract_route(name) {
        let json_str = if value.is_empty() { "null" } else { &value };
        let parsed: Value = serde_json::from_str(json_str)?;
        qa::contracts::account_response(path, method, 200, &parsed)?;
        return Ok(parsed);
    }
    Ok(match serde_json::from_str::<Value>(&value) {
        Ok(parsed) => parsed,
        Err(_) => Value::String(value),
    })
}

#[tokio::test]
async fn db_accounts() {
    if !qa::require_portal_test_mode("db_accounts") {
        return;
    }

    qa::db::with_default_test_database("accounts_test", |db| async move {
        let mut checks = 0_usize;

        let admin = qa::util::random_uuid();
        let peer_admin = qa::util::random_uuid();
        let manager = qa::util::random_uuid();
        let lecturer = qa::util::random_uuid();
        let peer = qa::util::random_uuid();
        let delegated = qa::util::random_uuid();
        let promotable = qa::util::random_uuid();
        let client = qa::util::random_uuid();
        let participant = qa::util::random_uuid();
        let org = qa::util::random_uuid();

        let all_ids = [
            &admin,
            &peer_admin,
            &manager,
            &lecturer,
            &peer,
            &delegated,
            &promotable,
            &client,
            &participant,
        ];
        let user_values = all_ids
            .iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email) values {user_values};
      insert into public.user_roles(user_id, role)
      values ('{admin}', 'admin'),
             ('{peer_admin}', 'admin'),
             ('{manager}', 'management'),
             ('{lecturer}', 'lecturer'),
             ('{peer}', 'lecturer'),
             ('{delegated}', 'lecturer'),
             ('{promotable}', 'lecturer'),
             ('{client}', 'client'),
             ('{participant}', 'participant');
      update public.profiles
      set display_name='Fictional account';
      insert into public.organisations(id, name)
      values ('{org}', 'Fictional API customer');"
        ))
        .await?;

        // 1. Each account gets only its own current identity and roles, never secrets
        {
            let me = rpc(&db, &lecturer, "account_me", &[], "aal1").await?;
            assert_eq!(me["profile"]["id"], lecturer);
            assert_eq!(me["roles"], json!(["lecturer"]));
            assert_eq!(me["permissions"], json!([]));
            assert!(
                !me.as_object()
                    .is_some_and(|obj| obj.contains_key("assurance_level"))
            );

            let roles = rpc(&db, &admin, "account_role_catalog", &[], "aal1").await?;
            let roles_arr = roles.as_array().ok_or("roles must be an array")?;
            assert_eq!(roles_arr.len(), 7);
            assert!(
                roles_arr
                    .iter()
                    .any(|entry| entry["role"] == "participant")
            );
            assert!(
                roles_arr
                    .iter()
                    .any(|entry| entry["role"] == "lecturer" && entry["assignable"] == true)
            );

            let err = rpc(&db, &lecturer, "account_role_catalog", &[], "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let admin_me = rpc(&db, &admin, "account_me", &[], "aal1").await?;
            assert!(
                admin_me["permissions"]
                    .as_array()
                    .is_some_and(|perms| perms.iter().any(|p| p == "jobs.manage"))
            );
            assert!(
                !admin_me
                    .as_object()
                    .is_some_and(|obj| obj.contains_key("assurance_level"))
            );
            assert!(
                me["profile"]["email"]
                    .as_str()
                    .is_some_and(|email| email.ends_with("@example.invalid"))
            );
            assert!(
                !me.as_object()
                    .is_some_and(|obj| obj.contains_key("password"))
            );
            assert!(
                !me.as_object()
                    .is_some_and(|obj| obj.contains_key("service_role"))
            );

            let anon_err = db
                .sql("set role anon;select public.account_me()")
                .await
                .expect_err("expected permission denied");
            assert!(anon_err.matches("permission denied"), "{anon_err}");

            checks += 1;
            println!("PASS Each account gets only its own current identity and roles, never secrets");
        }

        // 2. Own profile changes persist; role, activity, foreign IDs and invalid JSON fields cannot be forged
        {
            let profile_json = serde_json::to_string(&json!({
                "display_name": "API teacher",
                "bio_de": "Eigener Text",
                "time_zone": "Australia/Brisbane",
            }))?;
            rpc(
                &db,
                &lecturer,
                "save_account_profile",
                &[json!(profile_json)],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &lecturer, "account_me", &[], "aal1").await?["profile"]["time_zone"],
                "Australia/Brisbane"
            );

            for payload in [
                json!({ "id": peer }),
                json!({ "active": false }),
                json!({ "roles": ["admin"] }),
                json!({ "display_name": { "nested": "x" } }),
                json!({ "time_zone": "Not/AZone" }),
            ] {
                let err = rpc(
                    &db,
                    &lecturer,
                    "save_account_profile",
                    &[json!(serde_json::to_string(&payload)?)],
                    "aal1",
                )
                .await
                .expect_err("expected profile validation error");
                assert!(
                    err.matches("Unknown profile field") || err.matches("Invalid profile"),
                    "{err}"
                );
            }

            let err = db
                .actor(
                    &lecturer,
                    &format!("update public.profiles set time_zone='Not/AZone' where id='{lecturer}'"),
                )
                .await
                .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            checks += 1;
            println!("PASS Own profile changes persist; role, activity, foreign IDs and invalid JSON fields cannot be forged");
        }

        // 3. Account directory follows current database roles and excludes auth credential internals
        {
            let err = rpc(&db, &lecturer, "account_users", &[], "aal1")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let result = rpc(
                &db,
                &admin,
                "account_users",
                &[json!("API teacher"), json!(25), json!(0)],
                "aal1",
            )
            .await?;
            assert_eq!(result["total"], 1);
            assert_eq!(result["items"][0]["id"], lecturer);
            assert!(
                !result["items"][0]
                    .as_object()
                    .is_some_and(|obj| obj.contains_key("encrypted_password"))
            );

            db.sql(&format!(
                "update public.profiles set display_name='API teacher' where id='{peer}'"
            ))
            .await?;
            let duplicate_names = rpc(
                &db,
                &admin,
                "account_users",
                &[json!("API teacher"), json!(25), json!(0)],
                "aal1",
            )
            .await?;
            assert_eq!(duplicate_names["total"], 2);

            let lecturer_public_id = result["items"][0]["luminovia_user_id"]
                .as_str()
                .ok_or("missing luminovia_user_id")?
                .to_lowercase();
            for search in [lecturer.to_uppercase(), lecturer_public_id] {
                let exact = rpc(
                    &db,
                    &admin,
                    "account_users",
                    &[json!(format!(" {search} ")), json!(25), json!(0)],
                    "aal1",
                )
                .await?;
                assert_eq!(exact["total"], 1);
                assert_eq!(exact["items"][0]["id"], lecturer);
                let err = rpc(
                    &db,
                    &peer,
                    "account_users",
                    &[json!(search), json!(25), json!(0)],
                    "aal1",
                )
                .await
                .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }

            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "account_users",
                    &[json!(qa::util::random_uuid()), json!(25), json!(0)],
                    "aal1",
                )
                .await?["total"],
                0
            );

            for bad_args in [
                [json!(""), json!(101), json!(0)],
                [json!(""), Value::Null, json!(0)],
                [json!(""), json!(10), Value::Null],
            ] {
                let err = rpc(&db, &admin, "account_users", &bad_args, "aal1")
                    .await
                    .expect_err("expected Invalid pagination");
                assert!(err.matches("Invalid pagination"), "{err}");
            }

            checks += 1;
            println!("PASS Account directory follows current database roles and excludes auth credential internals");
        }

        // 4. Every fixture account receives a unique stable public ID without granting lookup authority
        {
            let fixture_accounts: HashSet<&str> = [
                admin.as_str(),
                peer_admin.as_str(),
                manager.as_str(),
                lecturer.as_str(),
                peer.as_str(),
                delegated.as_str(),
                promotable.as_str(),
                client.as_str(),
                participant.as_str(),
            ]
            .into_iter()
            .collect();

            let directory = rpc(
                &db,
                &admin,
                "account_users",
                &[json!(""), json!(100), json!(0)],
                "aal1",
            )
            .await?;
            let items = directory["items"]
                .as_array()
                .ok_or("directory.items must be array")?;
            let rows: Vec<&Value> = items
                .iter()
                .filter(|item| {
                    item["id"]
                        .as_str()
                        .is_some_and(|id| fixture_accounts.contains(id))
                })
                .collect();
            assert_eq!(rows.len(), fixture_accounts.len());

            let peer_authority = rows
                .iter()
                .copied()
                .find(|row| row["id"] == peer_admin)
                .ok_or("missing peerAdmin in directory")?;
            assert_eq!(peer_authority["can_assign_roles"], true);
            assert_eq!(peer_authority["can_change_active"], true);

            let mut public_ids = HashSet::new();
            for row in &rows {
                let public_id = row["luminovia_user_id"]
                    .as_str()
                    .ok_or("missing luminovia_user_id")?;
                public_ids.insert(public_id);
                assert!(
                    qa::contracts::ecma_regex_matches(
                        r"^LV-[0-9A-F]{4}(?:-[0-9A-F]{4}){4}$",
                        public_id
                    )?,
                    "invalid public ID {public_id}"
                );
            }
            assert_eq!(public_ids.len(), fixture_accounts.len());

            let admin_public_id = rows
                .iter()
                .copied()
                .find(|row| row["id"] == admin)
                .ok_or("missing admin in directory")?["luminovia_user_id"]
                .as_str()
                .ok_or("missing admin luminovia_user_id")?
                .to_owned();

            let err = db
                .actor(
                    &lecturer,
                    &format!(
                        "update public.profiles set luminovia_user_id='LV-FFFF-FFFF-FFFF-FFFF-FFFF' where id='{admin}'"
                    ),
                )
                .await
                .expect_err("expected 42501 or 23514");
            assert!(err.matches("42501") || err.matches("23514"), "{err}");

            let after_denied_write = rpc(
                &db,
                &admin,
                "account_users",
                &[json!(""), json!(100), json!(0)],
                "aal1",
            )
            .await?;
            let actual_admin_public_id = after_denied_write["items"]
                .as_array()
                .ok_or("items array")?
                .iter()
                .find(|row| row["id"] == admin)
                .ok_or("missing admin after denied write")?["luminovia_user_id"]
                .as_str();
            assert_eq!(actual_admin_public_id, Some(admin_public_id.as_str()));

            let err = rpc(
                &db,
                &lecturer,
                "account_users",
                &[json!(""), json!(100), json!(0)],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            checks += 1;
            println!("PASS Every fixture account receives a unique stable public ID without granting lookup authority");
        }

        // 5. Only administrators can grant management or admin; management can grant subordinate roles
        {
            let err = rpc(
                &db,
                &manager,
                "set_account_roles",
                &[json!(lecturer), json!("{admin}")],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rpc(
                &db,
                &manager,
                "set_account_roles",
                &[json!(lecturer), json!("{management}")],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            rpc(
                &db,
                &manager,
                "set_account_roles",
                &[json!(delegated), json!("{senior_lecturer}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &delegated, "account_me", &[], "aal1").await?["roles"],
                json!(["senior_lecturer"])
            );

            let err = rpc(
                &db,
                &manager,
                "set_account_roles",
                &[json!(manager), json!("{admin}")],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rpc(
                &db,
                &lecturer,
                "set_account_roles",
                &[json!(lecturer), json!("{admin}")],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(promotable), json!("{management}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &promotable, "account_me", &[], "aal1").await?["roles"],
                json!(["management"])
            );

            rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(promotable), json!("{admin}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &promotable, "account_me", &[], "aal1").await?["roles"],
                json!(["admin"])
            );

            let err = rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(peer_admin), json!("{admin,owner}")],
                "aal1",
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");

            rpc(
                &db,
                &peer_admin,
                "set_account_roles",
                &[json!(promotable), json!("{lecturer}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &promotable, "account_me", &[], "aal1").await?["roles"],
                json!(["lecturer"])
            );

            rpc(
                &db,
                &peer_admin,
                "set_account_roles",
                &[json!(peer), json!("{lecturer,senior_lecturer}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &peer, "account_me", &[], "aal1").await?["roles"],
                json!(["lecturer", "senior_lecturer"])
            );

            rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(peer), json!("{lecturer,participant,senior_lecturer}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &peer, "account_me", &[], "aal1").await?["roles"],
                json!(["lecturer", "participant", "senior_lecturer"])
            );

            let err = rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(peer), json!("{fake_role}")],
                "aal1",
            )
            .await
            .expect_err("expected Invalid roles");
            assert!(err.matches("Invalid roles"), "{err}");

            checks += 1;
            println!("PASS Only administrators can grant management or admin; management can grant subordinate roles");
        }

        // 6. The last active administrator and self-suspension are protected, and role changes are audited
        {
            db.sql(&format!(
                "update public.profiles set active=false where id='{peer_admin}'"
            ))
            .await?;
            let res = rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(admin), json!("{lecturer}")],
                "aal1",
            )
            .await;
            db.sql(&format!(
                "update public.profiles set active=true where id='{peer_admin}'"
            ))
            .await?;
            let err = res.expect_err("expected Last active administrator protected");
            assert!(err.matches("Last active administrator protected"), "{err}");

            let err = rpc(
                &db,
                &peer_admin,
                "set_user_active",
                &[json!(peer_admin), json!(false)],
                "aal1",
            )
            .await
            .expect_err("expected Self-deactivation");
            assert!(err.matches("Self-deactivation"), "{err}");

            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where action='account.roles_changed' and resource_id='{peer}'"
                ))
                .await?,
                "2"
            );

            checks += 1;
            println!("PASS The last active administrator and self-suspension are protected, and role changes are audited");
        }

        // 7. An internal administrator can toggle their own lecturer role while the retired role remains unavailable
        {
            let before = db
                .sql(&format!(
                    "select array_agg(role order by role)::text from public.user_roles where user_id='{admin}'"
                ))
                .await?;
            assert_eq!(before, "{admin}");
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[json!(admin), json!("{admin,lecturer}")],
                    "aal1",
                )
                .await?["roles"],
                json!(["admin", "lecturer"])
            );
            let err = rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(admin), json!("{admin,owner,lecturer}")],
                "aal1",
            )
            .await
            .expect_err("expected 22023");
            assert!(err.matches("22023"), "{err}");
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[json!(admin), json!("{admin}")],
                    "aal1",
                )
                .await?["roles"],
                json!(["admin"])
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where action='account.roles_changed' and resource_id='{admin}'"
                ))
                .await?,
                "2"
            );

            checks += 1;
            println!("PASS An internal administrator can toggle their own lecturer role while the retired role remains unavailable");
        }

        // 8. Administrators can compose their own supported roles and atomically demote to a linked client
        {
            let err = rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(admin), json!("{admin,client}")],
                "aal1",
            )
            .await
            .expect_err("expected Client organisation required");
            assert!(err.matches("Client organisation required"), "{err}");

            rpc(
                &db,
                &admin,
                "set_account_roles_with_organisation",
                &[
                    json!(admin),
                    json!("{admin,management,lecturer,participant,client}"),
                    json!(org),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &admin, "account_me", &[], "aal1").await?["roles"],
                json!(["admin", "client", "lecturer", "management", "participant"])
            );

            let err = rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(admin), json!("{admin,senior_lecturer}")],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            rpc(
                &db,
                &admin,
                "set_account_roles_with_organisation",
                &[json!(admin), json!("{client}"), json!(org)],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &admin, "account_me", &[], "aal1").await?["roles"],
                json!(["client"])
            );
            assert_eq!(
                db.actor(&admin, "select id from public.client_organisations()")
                    .await?,
                org
            );

            let err = rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(admin), json!("{admin,client}")],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            rpc(
                &db,
                &peer_admin,
                "set_account_roles",
                &[json!(admin), json!("{admin}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &admin, "account_me", &[], "aal1").await?["roles"],
                json!(["admin"])
            );

            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[json!(peer_admin), json!("{admin,management}")],
                    "aal1",
                )
                .await?["roles"],
                json!(["admin", "management"])
            );
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[json!(peer_admin), json!("{admin}")],
                    "aal1",
                )
                .await?["roles"],
                json!(["admin"])
            );

            checks += 1;
            println!("PASS Administrators can compose their own supported roles and atomically demote to a linked client");
        }

        // 9. Management assigns existing company membership and learner/lecturer roles without gross finance
        {
            let authorised = rpc(&db, &manager, "commission_access", &[], "aal1").await?;
            assert_eq!(authorised["can_manage_client_memberships"], true);
            assert_eq!(authorised["can_manage_gross"], false);

            let err = rpc(
                &db,
                &manager,
                "set_account_roles_with_organisation",
                &[
                    json!(lecturer),
                    json!("{client,participant}"),
                    json!(qa::util::random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("expected valid organisation");
            assert!(err.matches("valid organisation"), "{err}");

            assert_eq!(
                rpc(&db, &lecturer, "account_me", &[], "aal1").await?["roles"],
                json!(["lecturer"])
            );

            rpc(
                &db,
                &manager,
                "set_account_roles_with_organisation",
                &[
                    json!(lecturer),
                    json!("{client,lecturer,participant}"),
                    json!(org),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &lecturer, "account_me", &[], "aal1").await?["roles"],
                json!(["client", "lecturer", "participant"])
            );
            assert_eq!(
                db.actor(
                    &manager,
                    &format!(
                        "select count(*) from public.client_organisation_memberships where user_id='{lecturer}' and organisation_id='{org}' and removed_at is null"
                    ),
                )
                .await?,
                "1"
            );

            rpc(
                &db,
                &manager,
                "manage_client_organisation",
                &[json!(lecturer), json!(org), json!(true)],
                "aal1",
            )
            .await?;
            assert_eq!(
                db.actor(&lecturer, "select count(*) from public.client_organisations()")
                    .await?,
                "0"
            );

            rpc(
                &db,
                &manager,
                "set_account_roles",
                &[json!(lecturer), json!("{lecturer}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &lecturer, "account_me", &[], "aal1").await?["roles"],
                json!(["lecturer"])
            );

            let err = rpc(
                &db,
                &manager,
                "manage_client_organisation",
                &[json!(admin), json!(org), json!(false)],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            checks += 1;
            println!("PASS Management assigns existing company membership and learner/lecturer roles without gross finance");
        }

        // 10. A reviewed role change rejects a newer role set before changing roles or granting company access
        {
            let target = qa::util::random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values('{target}','{target}@example.invalid');
              insert into public.user_roles(user_id,role) values('{target}','lecturer');"
            ))
            .await?;
            let reviewed = rpc(
                &db,
                &manager,
                "account_users",
                &[json!(target), json!(25), json!(0)],
                "aal1",
            )
            .await?;
            assert_eq!(reviewed["items"][0]["roles"], json!(["lecturer"]));

            rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(target), json!("{lecturer,participant}")],
                "aal1",
            )
            .await?;

            let err = rpc(
                &db,
                &manager,
                "set_account_roles_checked",
                &[
                    json!(target),
                    json!("{client,lecturer,participant}"),
                    json!("{lecturer}"),
                    json!(org),
                ],
                "aal1",
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            assert_eq!(
                rpc(&db, &target, "account_me", &[], "aal1").await?["roles"],
                json!(["lecturer", "participant"])
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.client_organisation_memberships
              where user_id='{target}' and removed_at is null"
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events
              where resource_id='{target}' and action='account.roles_changed'"
                ))
                .await?,
                "1"
            );

            assert_eq!(
                rpc(
                    &db,
                    &manager,
                    "set_account_roles_checked",
                    &[
                        json!(target),
                        json!("{client,lecturer,participant}"),
                        json!("{participant,lecturer}"),
                        json!(org),
                    ],
                    "aal1",
                )
                .await?["roles"],
                json!(["client", "lecturer", "participant"])
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.client_organisation_memberships
              where user_id='{target}' and organisation_id='{org}' and removed_at is null"
                ))
                .await?,
                "1"
            );

            let err = rpc(
                &db,
                &lecturer,
                "set_account_roles_checked",
                &[json!(target), json!("{lecturer}"), json!("{guest}")],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let own_roles = "{admin}";
            rpc(
                &db,
                &peer_admin,
                "set_account_roles",
                &[json!(admin), json!("{admin,lecturer}")],
                "aal1",
            )
            .await?;
            let err = rpc(
                &db,
                &admin,
                "set_account_roles_checked",
                &[json!(admin), json!("{admin,management}"), json!(own_roles)],
                "aal1",
            )
            .await
            .expect_err("expected PT409");
            assert!(err.matches("PT409"), "{err}");

            assert_eq!(
                rpc(&db, &admin, "account_me", &[], "aal1").await?["roles"],
                json!(["admin", "lecturer"])
            );
            rpc(
                &db,
                &admin,
                "set_account_roles_checked",
                &[json!(admin), json!(own_roles), json!("{lecturer,admin}")],
                "aal1",
            )
            .await?;

            checks += 1;
            println!("PASS A reviewed role change rejects a newer role set before changing roles or granting company access");
        }

        // 11. Concurrent mutual administrator removal cannot eliminate every administrator
        {
            let args1 = [json!(peer_admin), json!("{lecturer}")];
            let args2 = [json!(admin), json!("{lecturer}")];
            let (r1, r2) = tokio::join!(
                rpc(&db, &admin, "set_account_roles", &args1, "aal1"),
                rpc(&db, &peer_admin, "set_account_roles", &args2, "aal1"),
            );
            let fulfilled = [r1.is_ok(), r2.is_ok()].into_iter().filter(|&ok| ok).count();
            assert_eq!(fulfilled, 1);

            assert_eq!(
                db.sql(
                    "select count(distinct ur.user_id) from public.user_roles ur join public.profiles p on p.id=ur.user_id where ur.role = 'admin' and p.active"
                )
                .await?,
                "1"
            );
            db.sql(&format!(
                "insert into public.user_roles(user_id,role) values('{admin}','admin'),('{peer_admin}','admin') on conflict do nothing;"
            ))
            .await?;

            checks += 1;
            println!("PASS Concurrent mutual administrator removal cannot eliminate every administrator");
        }

        // 12. An administrator can manage a peer profile, company and activation while Management cannot
        {
            let baseline = rpc(&db, &admin, "managed_profile", &[json!(peer_admin)], "aal1").await?;
            let mut changes = baseline.clone();
            changes
                .as_object_mut()
                .ok_or("baseline must be an object")?
                .insert(
                    "display_name".to_owned(),
                    json!("Fictional peer administrator"),
                );
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "save_managed_profile",
                    &[
                        json!(peer_admin),
                        json!(serde_json::to_string(&changes)?),
                        json!(serde_json::to_string(&baseline)?),
                    ],
                    "aal1",
                )
                .await?,
                changes
            );

            rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(peer_admin), json!("{admin}")],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "set_account_roles_checked",
                    &[
                        json!(peer_admin),
                        json!("{admin,client}"),
                        json!("{admin}"),
                        json!(org),
                    ],
                    "aal1",
                )
                .await?,
                json!({ "id": peer_admin, "roles": ["admin", "client"] })
            );

            rpc(
                &db,
                &admin,
                "manage_client_organisation",
                &[json!(peer_admin), json!(org), json!(true)],
                "aal1",
            )
            .await?;
            rpc(
                &db,
                &admin,
                "set_user_active",
                &[json!(peer_admin), json!(false)],
                "aal1",
            )
            .await?;

            let display_name = changes["display_name"]
                .as_str()
                .ok_or("missing display_name")?;
            let peer_list = rpc(
                &db,
                &admin,
                "account_users",
                &[json!(display_name), json!(25), json!(0)],
                "aal1",
            )
            .await?;
            let peer_account = peer_list["items"]
                .as_array()
                .ok_or("items array")?
                .iter()
                .find(|item| item["id"] == peer_admin)
                .ok_or("missing peer_admin in directory")?;
            assert_eq!(peer_account["active"], false);
            assert_eq!(peer_account["can_change_active"], true);

            rpc(
                &db,
                &admin,
                "set_user_active",
                &[json!(peer_admin), json!(true)],
                "aal1",
            )
            .await?;

            let changes_json = serde_json::to_string(&changes)?;
            let baseline_json = serde_json::to_string(&baseline)?;
            for (operation, args) in [
                ("set_account_roles", vec![json!(peer_admin), json!("{lecturer}")]),
                ("managed_profile", vec![json!(peer_admin)]),
                (
                    "save_managed_profile",
                    vec![
                        json!(peer_admin),
                        json!(baseline_json),
                        json!(changes_json),
                    ],
                ),
                (
                    "manage_client_organisation",
                    vec![json!(peer_admin), json!(org), json!(false)],
                ),
                ("set_user_active", vec![json!(peer_admin), json!(false)]),
            ] {
                let err = rpc(&db, &manager, operation, &args, "aal1")
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
            }

            let manager_view = rpc(
                &db,
                &manager,
                "account_users",
                &[json!(display_name), json!(25), json!(0)],
                "aal1",
            )
            .await?;
            let manager_peer = manager_view["items"]
                .as_array()
                .ok_or("items array")?
                .iter()
                .find(|item| item["id"] == peer_admin)
                .ok_or("missing peer_admin in manager directory")?;
            assert_eq!(manager_peer["can_change_active"], false);

            rpc(
                &db,
                &admin,
                "set_account_roles",
                &[json!(peer_admin), json!("{admin}")],
                "aal1",
            )
            .await?;

            checks += 1;
            println!("PASS An administrator can manage a peer profile, company and activation while Management cannot");
        }

        // 13. Role removal and suspension use the same lock and cannot race into zero active administrators
        {
            let args1 = [json!(peer_admin), json!("{lecturer}")];
            let args2 = [json!(admin), json!(false)];
            let (r1, r2) = tokio::join!(
                rpc(&db, &admin, "set_account_roles", &args1, "aal1"),
                rpc(&db, &peer_admin, "set_user_active", &args2, "aal1"),
            );
            let fulfilled = [r1.is_ok(), r2.is_ok()].into_iter().filter(|&ok| ok).count();
            assert_eq!(fulfilled, 1);

            assert_eq!(
                db.sql(
                    "select count(distinct ur.user_id) from public.user_roles ur join public.profiles p on p.id=ur.user_id where ur.role = 'admin' and p.active"
                )
                .await?,
                "1"
            );
            db.sql(&format!(
                "update public.profiles set active=true where id='{admin}';insert into public.user_roles(user_id,role) values('{admin}','admin'),('{peer_admin}','admin') on conflict do nothing;"
            ))
            .await?;

            checks += 1;
            println!("PASS Role removal and suspension use the same lock and cannot race into zero active administrators");
        }

        let invite_key = qa::util::random_uuid();
        let invitation: Value;

        // 14. Client invitations bind exact role, organisation and request identity before any external send
        {
            invitation = rpc(
                &db,
                &admin,
                "reserve_account_invitation",
                &[
                    json!("fictional-client@example.invalid"),
                    json!("Client"),
                    json!("client"),
                    json!(org),
                    json!(invite_key),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(invitation["status"], "reserved");
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "reserve_account_invitation",
                    &[
                        json!("fictional-client@example.invalid"),
                        json!("Client"),
                        json!("client"),
                        json!(org),
                        json!(invite_key),
                    ],
                    "aal1",
                )
                .await?["status"],
                "in_progress"
            );
            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "reserve_account_invitation",
                    &[
                        json!("fictional-client@example.invalid"),
                        json!("Client"),
                        json!("lecturer"),
                        Value::Null,
                        json!(invite_key),
                    ],
                    "aal1",
                )
                .await?["status"],
                "idempotency_conflict"
            );

            let err = rpc(
                &db,
                &manager,
                "reserve_account_invitation",
                &[
                    json!("another@example.invalid"),
                    json!("Client"),
                    json!("management"),
                    Value::Null,
                    json!(qa::util::random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("expected Only subordinate invitation");
            assert!(err.matches("Only subordinate invitation"), "{err}");

            let err = rpc(
                &db,
                &admin,
                "reserve_account_invitation",
                &[
                    json!("bad@example.invalid"),
                    json!("Client"),
                    json!("lecturer"),
                    json!(org),
                    json!(qa::util::random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("expected Valid client organisation");
            assert!(err.matches("Valid client organisation"), "{err}");

            checks += 1;
            println!("PASS Client invitations bind exact role, organisation and request identity before any external send");
        }

        // 15. Completion is server-only and grants only the reserved role and reserved organisation
        {
            let invitation_id = invitation["invitation_id"]
                .as_str()
                .ok_or("missing invitation_id")?;

            let err = rpc(
                &db,
                &admin,
                "complete_account_invitation",
                &[
                    json!(invitation_id),
                    json!(client),
                    json!("Untrusted"),
                    json!(true),
                ],
                "aal1",
            )
            .await
            .expect_err("expected permission denied");
            assert!(err.matches("permission denied"), "{err}");

            db.sql(&format!(
                "begin;set local role service_role;set local request.jwt.claim.role='service_role';select public.complete_account_invitation('{invitation_id}','{client}','Client',true);commit;"
            ))
            .await?;

            assert_eq!(
                rpc(
                    &db,
                    &admin,
                    "reserve_account_invitation",
                    &[
                        json!("fictional-client@example.invalid"),
                        json!("Client"),
                        json!("client"),
                        json!(org),
                        json!(invite_key),
                    ],
                    "aal1",
                )
                .await?["status"],
                "already_sent"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.client_organisation_memberships where user_id='{client}' and organisation_id='{org}' and removed_at is null"
                ))
                .await?,
                "1"
            );
            assert_eq!(
                rpc(&db, &client, "account_me", &[], "aal1").await?["roles"],
                json!(["client"])
            );

            checks += 1;
            println!("PASS Completion is server-only and grants only the reserved role and reserved organisation");
        }

        // 16. A revoked inviter cannot complete a pending privileged invitation
        {
            let pending = rpc(
                &db,
                &manager,
                "reserve_account_invitation",
                &[
                    json!("guest-api@example.invalid"),
                    json!("Guest"),
                    json!("guest"),
                    Value::Null,
                    json!(qa::util::random_uuid()),
                ],
                "aal1",
            )
            .await?;
            let pending_id = pending["invitation_id"]
                .as_str()
                .ok_or("missing pending invitation_id")?;

            db.sql(&format!("delete from public.user_roles where user_id='{manager}'"))
                .await?;
            let err = db
                .sql(&format!(
                    "begin;set local role service_role;set local request.jwt.claim.role='service_role';select public.complete_account_invitation('{pending_id}','{participant}','Student',true);commit;"
                ))
                .await
                .expect_err("expected Inviter authority revoked");
            assert!(err.matches("Inviter authority revoked"), "{err}");

            checks += 1;
            println!("PASS A revoked inviter cannot complete a pending privileged invitation");
        }

        // 17. Suspended accounts lose existing-token account/API access immediately
        {
            rpc(
                &db,
                &admin,
                "set_user_active",
                &[json!(lecturer), json!(false)],
                "aal1",
            )
            .await?;
            let err = rpc(&db, &lecturer, "account_me", &[], "aal1")
                .await
                .expect_err("expected Active login");
            assert!(err.matches("Active login"), "{err}");

            let err = rpc(
                &db,
                &lecturer,
                "save_account_profile",
                &[json!("{}")],
                "aal1",
            )
            .await
            .expect_err("expected Active login");
            assert!(err.matches("Active login"), "{err}");

            rpc(
                &db,
                &admin,
                "set_user_active",
                &[json!(lecturer), json!(true)],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(&db, &lecturer, "account_me", &[], "aal1").await?["profile"]["active"],
                true
            );

            checks += 1;
            println!("PASS Suspended accounts lose existing-token account/API access immediately");
        }

        // 18. Deleting an account cascades its recipient-owned notifications
        {
            let disposable = qa::util::random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values('{disposable}','notification-cleanup@example.invalid');insert into public.notifications(user_id,kind) values('{disposable}','account_cleanup_test');delete from auth.users where id='{disposable}';"
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where user_id='{disposable}'"
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.profiles where id='{disposable}'"
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!("PASS Deleting an account cascades its recipient-owned notifications");
        }

        println!(
            "\n{checks} account PostgreSQL checks passed (identity, roles, invitation binding and lifecycle races)."
        );
        Ok(())
    })
    .await
    .expect("db_accounts failed");
}

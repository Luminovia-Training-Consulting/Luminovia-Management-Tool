//! Ported from `scripts/delegated-pricing-db-tests.mjs`.
//! Real PostgreSQL upgrade/permission/quote privacy checks; disposable UUID database.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{random_uuid, read_migration_text};

#[derive(Clone, Copy)]
enum RpcArg<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Str(&'a str),
}

impl RpcArg<'_> {
    fn to_sql(self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Str(s) => q(s),
        }
    }
}

fn json_num(value: &Value) -> Result<f64, QaError> {
    if let Some(n) = value.as_f64() {
        return Ok(n);
    }
    if let Some(s) = value.as_str() {
        return s
            .parse::<f64>()
            .map_err(|err| QaError::new(format!("Expected numeric JSON value, got {s}: {err}")));
    }
    Err(QaError::new(format!(
        "Expected numeric JSON value, got {value}"
    )))
}

fn assert_num_eq(value: &Value, expected: f64, label: &str) {
    let actual = json_num(value).expect(label);
    assert!(
        (actual - expected).abs() < 1e-9,
        "{label}: expected {expected}, got {actual} ({value})"
    );
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[RpcArg<'_>],
    aal: &str,
) -> Result<Value, QaError> {
    let is_set_returning = matches!(name, "client_organisations" | "client_requests");
    let prefix = if is_set_returning {
        "coalesce(json_agg(x),'[]') from "
    } else {
        ""
    };
    let suffix = if is_set_returning { " x" } else { "" };
    let args_sql = args
        .iter()
        .copied()
        .map(RpcArg::to_sql)
        .collect::<Vec<_>>()
        .join(",");
    let value = db
        .actor_with_aal(
            who,
            aal,
            &format!("select {prefix}public.{name}({args_sql}){suffix}"),
        )
        .await?;
    Ok(serde_json::from_str(&value).unwrap_or(Value::String(value)))
}

fn pricing_payload(day: i64, gross: f64) -> Result<Value, QaError> {
    let base_ms = now_ms() + (100 + day) * 86_400_000;
    let starts_at = format_utc_millis(base_ms)?;
    let ends_at = format_utc_millis(base_ms + 3_600_000)?;
    Ok(json!({
        "title": format!("Fictional role pricing {day}"),
        "delivery_type": "online",
        "time_zone": "Europe/Berlin",
        "gross_amount": gross,
        "gross_total_amount": gross,
        "currency": "EUR",
        "rate_unit": "fixed_total",
        "sessions": [
            {
                "starts_at": starts_at,
                "ends_at": ends_at,
            }
        ],
        "topic_ids": [],
        "terms": "Immutable personal compensation",
        "requires_contract": false,
    }))
}

async fn offers(db: &TestDatabase, who: &str) -> Result<Value, QaError> {
    rpc(db, who, "job_offers", &[], "aal1").await
}

async fn offer(db: &TestDatabase, who: &str, id: &str) -> Result<Value, QaError> {
    let list = offers(db, who).await?;
    let rows = list
        .as_array()
        .ok_or_else(|| QaError::new(format!("Expected array from job_offers, got {list}")))?;
    rows.iter()
        .find(|row| row["id"].as_str() == Some(id))
        .cloned()
        .ok_or_else(|| QaError::new(format!("Offer {id} not found for {who}")))
}

async fn create_capacity_job(
    db: &TestDatabase,
    admin: &str,
    org: &str,
    day: i64,
    gross: f64,
    capacity: i64,
) -> Result<String, QaError> {
    let payload_str = pricing_payload(day, gross)?.to_string();
    let req_id = random_uuid();
    let created = rpc(
        db,
        admin,
        "create_capacity_job",
        &[
            RpcArg::Str(&payload_str),
            RpcArg::Int(capacity),
            RpcArg::Str(&req_id),
            RpcArg::Str(org),
            RpcArg::Null,
        ],
        "aal1",
    )
    .await?;
    created
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| QaError::new(format!("Expected string job id, got {created}")))
}

async fn claim_job(
    db: &TestDatabase,
    who: &str,
    id: &str,
    key: &str,
    version: Option<i64>,
) -> Result<Value, QaError> {
    let terms_version = match version {
        Some(v) => v,
        None => {
            let found = offer(db, who, id).await?;
            found["terms_version"]
                .as_i64()
                .ok_or_else(|| QaError::new(format!("Missing terms_version in {found}")))?
        }
    };
    rpc(
        db,
        who,
        "claim_job",
        &[
            RpcArg::Str(id),
            RpcArg::Str(key),
            RpcArg::Int(terms_version),
        ],
        "aal1",
    )
    .await
}

#[tokio::test]
async fn db_delegated_pricing() {
    if !crate::qa::require_portal_test_mode("db_delegated_pricing") {
        return;
    }

    with_test_database(
        "delegated_pricing",
        TestDatabaseOptions::migrations_through("20261115213550"),
        |db: Arc<TestDatabase>| async move {
            let mut checks: usize = 0;

            let owner = random_uuid();
            let admin = random_uuid();
            let manager = random_uuid();
            let teacher = random_uuid();
            let senior = random_uuid();
            let company = random_uuid();
            let guest = random_uuid();
            let org = random_uuid();
            let ids = [
                &owner, &admin, &manager, &teacher, &senior, &company, &guest,
            ];
            let users_values = ids
                .iter()
                .map(|id| format!("('{id}','{id}@example.invalid')"))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into auth.users(id,email) values{users_values};\
                 insert into public.user_roles(user_id,role) values('{owner}','owner'),('{admin}','admin'),('{manager}','management'),('{teacher}','lecturer'),('{senior}','senior_lecturer'),('{company}','client'),('{guest}','participant');\
                 insert into public.organisations(id,name) values('{org}','Fictional private pricing customer');"
            ))
            .await?;
            db.apply_password_only_permission_policy().await?;

            let payload0 = pricing_payload(0, 100.01)?.to_string();
            let req0 = random_uuid();
            let legacy_val = rpc(
                &db,
                &admin,
                "create_commission_job",
                &[
                    RpcArg::Str(&org),
                    RpcArg::Str(&payload0),
                    RpcArg::Int(50),
                    RpcArg::Str(&req0),
                ],
                "aal1",
            )
            .await?;
            let legacy = legacy_val
                .as_str()
                .ok_or_else(|| QaError::new(format!("Expected legacy job id, got {legacy_val}")))?
                .to_owned();

            let payload1 = pricing_payload(1, 100.01)?.to_string();
            let req1 = random_uuid();
            let untouched_val = rpc(
                &db,
                &admin,
                "create_commission_job",
                &[
                    RpcArg::Str(&org),
                    RpcArg::Str(&payload1),
                    RpcArg::Int(50),
                    RpcArg::Str(&req1),
                ],
                "aal1",
            )
            .await?;
            let untouched = untouched_val
                .as_str()
                .ok_or_else(|| {
                    QaError::new(format!("Expected untouched job id, got {untouched_val}"))
                })?
                .to_owned();

            let historic = rpc(
                &db,
                &teacher,
                "claim_job",
                &[
                    RpcArg::Str(&legacy),
                    RpcArg::Str(&random_uuid()),
                    RpcArg::Int(2),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(historic["status"], "confirmed");
            let historic_claim_id = historic["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new(format!("Missing claim_id in {historic}")))?
                .to_owned();

            let before_claim = db
                .sql(&format!(
                    "select row_to_json(c) from public.job_claims c where id='{historic_claim_id}'"
                ))
                .await?;
            let before_revenue = db
                .sql(&format!(
                    "select row_to_json(c) from private.claim_revenue_ledger c where claim_id='{historic_claim_id}'"
                ))
                .await?;

            db.sql(read_migration_text(
                "20261116020953_delegated_roles_and_private_role_pricing.sql",
            )?)
            .await?;

            // 1. Upgrade preserves complete historical accepted deal and private revenue bytes
            {
                assert_eq!(
                    db.sql(&format!(
                        "select row_to_json(c) from public.job_claims c where id='{historic_claim_id}'"
                    ))
                    .await?,
                    before_claim
                );
                assert_eq!(
                    db.sql(&format!(
                        "select row_to_json(c) from private.claim_revenue_ledger c where claim_id='{historic_claim_id}'"
                    ))
                    .await?,
                    before_revenue
                );
                assert_eq!(
                    db.sql(&format!(
                        "select pricing_mode from private.job_commission_offers where job_id='{legacy}'"
                    ))
                    .await?,
                    "legacy"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select pricing_mode from private.job_commission_offers where job_id='{untouched}'"
                    ))
                    .await?,
                    "role_split"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select amount from public.jobs where id='{untouched}'"
                    ))
                    .await?,
                    "0.00"
                );

                checks += 1;
                println!("PASS Upgrade preserves complete historical accepted deal and private revenue bytes");
            }

            // 2. Policy remains empty until administrative setup, never guessing a private production setting
            {
                assert_eq!(
                    rpc(&db, &admin, "commission_access", &[], "aal1").await?["policy_configured"],
                    false
                );
                assert_eq!(
                    offer(&db, &teacher, &untouched).await?["total_amount"],
                    Value::Null
                );
                let err = create_capacity_job(&db, &admin, &org, 9, 100.01, 1)
                    .await
                    .expect_err("expected error before compensation policy setup");
                assert!(err.matches("has not been configured"), "{err}");

                for who in [&manager, &teacher, &senior, &company, &guest] {
                    let err = rpc(
                        &db,
                        who,
                        "configure_compensation_policy",
                        &[RpcArg::Int(31), RpcArg::Int(73), RpcArg::Int(0)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected 42501 for non-admin configure_compensation_policy");
                    assert!(err.matches("42501"), "{err}");
                }

                assert_eq!(
                    rpc(
                        &db,
                        &admin,
                        "configure_compensation_policy",
                        &[RpcArg::Int(31), RpcArg::Int(73), RpcArg::Int(0)],
                        "aal1",
                    )
                    .await?["policy_version"],
                    1
                );

                let err = rpc(
                    &db,
                    &admin,
                    "configure_compensation_policy",
                    &[RpcArg::Int(32), RpcArg::Int(74), RpcArg::Int(0)],
                    "aal1",
                )
                .await
                .expect_err("expected 40001 for stale policy version");
                assert!(err.matches("40001"), "{err}");

                checks += 1;
                println!("PASS Policy remains empty until administrative setup, never guessing a private production setting");
            }

            // 3. Current catalogue gives admin/management only subordinate assignable roles and guest no permissions
            {
                let admin_roles = rpc(&db, &admin, "account_role_catalog", &[], "aal1").await?;
                let manager_roles = rpc(&db, &manager, "account_role_catalog", &[], "aal1").await?;

                let mut admin_assignable: Vec<&str> = admin_roles
                    .as_array()
                    .ok_or_else(|| QaError::new("expected admin_roles array"))?
                    .iter()
                    .filter(|row| row["assignable"] == true)
                    .filter_map(|row| row["role"].as_str())
                    .collect();
                admin_assignable.sort();
                assert_eq!(
                    admin_assignable,
                    vec![
                        "client",
                        "guest",
                        "lecturer",
                        "management",
                        "participant",
                        "senior_lecturer",
                    ]
                );

                let manager_rows = manager_roles
                    .as_array()
                    .ok_or_else(|| QaError::new("expected manager_roles array"))?;
                let mut manager_assignable: Vec<&str> = manager_rows
                    .iter()
                    .filter(|row| row["assignable"] == true)
                    .filter_map(|row| row["role"].as_str())
                    .collect();
                manager_assignable.sort();
                assert_eq!(
                    manager_assignable,
                    vec![
                        "client",
                        "guest",
                        "lecturer",
                        "participant",
                        "senior_lecturer",
                    ]
                );

                let guest_role_row = manager_rows
                    .iter()
                    .find(|row| row["role"] == "guest")
                    .ok_or_else(|| QaError::new("missing guest role row"))?;
                assert_eq!(guest_role_row["permissions"], json!([]));

                let users = rpc(
                    &db,
                    &manager,
                    "account_users",
                    &[RpcArg::Str(""), RpcArg::Int(50), RpcArg::Int(0)],
                    "aal1",
                )
                .await?;
                let owner_row = users["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected account_users items array"))?
                    .iter()
                    .find(|row| row["id"] == owner)
                    .ok_or_else(|| QaError::new("missing owner row in account_users"))?;
                assert_eq!(owner_row["can_assign_roles"], false);

                assert_eq!(
                    rpc(&db, &manager, "account_role_catalog", &[], "aal1").await?,
                    manager_roles
                );

                checks += 1;
                println!("PASS Current catalogue gives admin/management only subordinate assignable roles and guest no permissions");
            }

            // 4. Management assigns lecturer/senior/guest and never self/equal/higher or combined protected role targets
            {
                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&guest), RpcArg::Str("{guest}")],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    rpc(&db, &guest, "account_me", &[], "aal1").await?["roles"],
                    json!(["guest"])
                );
                let guest_perms: Value = serde_json::from_str(
                    &db.actor_with_aal(&guest, "aal1", "select to_json(public.get_my_permissions())")
                        .await?,
                )?;
                assert_eq!(guest_perms, json!([]));
                assert_eq!(offers(&db, &guest).await?, json!([]));

                for target in [&owner, &admin, &manager] {
                    let err = rpc(
                        &db,
                        &manager,
                        "set_account_roles",
                        &[RpcArg::Str(target), RpcArg::Str("{lecturer}")],
                        "aal1",
                    )
                    .await
                    .expect_err("expected 42501 for equal/higher target");
                    assert!(err.matches("42501"), "{err}");
                }
                for roles in ["{management}", "{admin}", "{owner}", "{lecturer,admin}"] {
                    let err = rpc(
                        &db,
                        &manager,
                        "set_account_roles",
                        &[RpcArg::Str(&guest), RpcArg::Str(roles)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected 42501 for protected role target");
                    assert!(err.matches("42501"), "{err}");
                }

                rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[RpcArg::Str(&guest), RpcArg::Str("{management}")],
                    "aal1",
                )
                .await?;
                let err = rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&guest), RpcArg::Str("{guest}")],
                    "aal1",
                )
                .await
                .expect_err("expected 42501 when manager modifies management account");
                assert!(err.matches("42501"), "{err}");

                let err = rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[RpcArg::Str(&admin), RpcArg::Str("{lecturer}")],
                    "aal1",
                )
                .await
                .expect_err("expected 42501 when admin modifies own roles");
                assert!(err.matches("42501"), "{err}");

                rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[RpcArg::Str(&guest), RpcArg::Str("{guest}")],
                    "aal1",
                )
                .await?;

                checks += 1;
                println!("PASS Management assigns lecturer/senior/guest and never self/equal/higher or combined protected role targets");
            }

            // 5. Suspension and membership APIs cannot sidestep protected-account role hierarchy
            {
                for target in [&owner, &admin, &manager] {
                    let err = rpc(
                        &db,
                        &manager,
                        "set_user_active",
                        &[RpcArg::Str(target), RpcArg::Bool(false)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected 42501 for manager suspending equal/higher");
                    assert!(err.matches("42501"), "{err}");
                }
                let err = rpc(
                    &db,
                    &admin,
                    "set_user_active",
                    &[RpcArg::Str(&owner), RpcArg::Bool(false)],
                    "aal1",
                )
                .await
                .expect_err("expected 42501 for admin suspending owner");
                assert!(err.matches("42501"), "{err}");

                rpc(
                    &db,
                    &manager,
                    "set_user_active",
                    &[RpcArg::Str(&guest), RpcArg::Bool(false)],
                    "aal1",
                )
                .await?;
                let err = rpc(&db, &guest, "account_me", &[], "aal1")
                    .await
                    .expect_err("expected Active login error for suspended guest");
                assert!(err.matches("Active login"), "{err}");

                rpc(
                    &db,
                    &manager,
                    "set_user_active",
                    &[RpcArg::Str(&guest), RpcArg::Bool(true)],
                    "aal1",
                )
                .await?;

                let err = rpc(
                    &db,
                    &manager,
                    "manage_client_organisation",
                    &[RpcArg::Str(&admin), RpcArg::Str(&org), RpcArg::Bool(false)],
                    "aal1",
                )
                .await
                .expect_err("expected 42501 for manager modifying admin org membership");
                assert!(err.matches("42501"), "{err}");

                let err = rpc(
                    &db,
                    &manager,
                    "manage_client_organisation",
                    &[RpcArg::Str(&company), RpcArg::Str(&org), RpcArg::Bool(false)],
                    "aal1",
                )
                .await
                .expect_err("expected 42501 for manager modifying client org membership");
                assert!(err.matches("42501"), "{err}");

                rpc(
                    &db,
                    &admin,
                    "manage_client_organisation",
                    &[RpcArg::Str(&company), RpcArg::Str(&org), RpcArg::Bool(false)],
                    "aal1",
                )
                .await?;

                checks += 1;
                println!("PASS Suspension and membership APIs cannot sidestep protected-account role hierarchy");
            }

            // 6. Subordinate invitation rights apply before sending and again at server-only completion
            {
                for role in ["management", "admin", "owner"] {
                    let email = format!("{}@example.invalid", random_uuid());
                    let req = random_uuid();
                    let err = rpc(
                        &db,
                        &manager,
                        "reserve_account_invitation",
                        &[
                            RpcArg::Str(&email),
                            RpcArg::Str("Fictional"),
                            RpcArg::Str(role),
                            RpcArg::Null,
                            RpcArg::Str(&req),
                        ],
                        "aal1",
                    )
                    .await
                    .expect_err("expected 42501 for manager inviting equal/higher role");
                    assert!(err.matches("42501"), "{err}");
                }

                let email_client_org = format!("{}@example.invalid", random_uuid());
                let req_client_org = random_uuid();
                let err = rpc(
                    &db,
                    &manager,
                    "reserve_account_invitation",
                    &[
                        RpcArg::Str(&email_client_org),
                        RpcArg::Str("Fictional"),
                        RpcArg::Str("client"),
                        RpcArg::Str(&org),
                        RpcArg::Str(&req_client_org),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected 42501 for manager inviting client with org");
                assert!(err.matches("42501"), "{err}");

                let email_client_no_org = format!("{}@example.invalid", random_uuid());
                let req_client_no_org = random_uuid();
                let no_grant = rpc(
                    &db,
                    &manager,
                    "reserve_account_invitation",
                    &[
                        RpcArg::Str(&email_client_no_org),
                        RpcArg::Str("Fictional"),
                        RpcArg::Str("client"),
                        RpcArg::Null,
                        RpcArg::Str(&req_client_no_org),
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(no_grant["status"], "reserved");

                let email_senior = format!("{}@example.invalid", random_uuid());
                let req_senior = random_uuid();
                let invitation = rpc(
                    &db,
                    &manager,
                    "reserve_account_invitation",
                    &[
                        RpcArg::Str(&email_senior),
                        RpcArg::Str("Fictional"),
                        RpcArg::Str("senior_lecturer"),
                        RpcArg::Null,
                        RpcArg::Str(&req_senior),
                    ],
                    "aal1",
                )
                .await?;
                let invitation_id = invitation["invitation_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new(format!("Missing invitation_id in {invitation}")))?;

                rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[RpcArg::Str(&manager), RpcArg::Str("{guest}")],
                    "aal1",
                )
                .await?;

                let err = db
                    .sql(&format!(
                        "begin;set local role service_role;select public.complete_account_invitation('{invitation_id}','{guest}','Fictional',true);commit"
                    ))
                    .await
                    .expect_err("expected Inviter authority revoked error");
                assert!(err.matches("Inviter authority revoked"), "{err}");

                rpc(
                    &db,
                    &admin,
                    "set_account_roles",
                    &[RpcArg::Str(&manager), RpcArg::Str("{management}")],
                    "aal1",
                )
                .await?;

                checks += 1;
                println!("PASS Subordinate invitation rights apply before sending and again at server-only completion");
            }

            // 7. Combined company/staff accounts cannot combine customer gross and personal net access
            {
                for roles in [
                    "{client,lecturer}",
                    "{client,senior_lecturer}",
                    "{client,management}",
                ] {
                    let err = rpc(
                        &db,
                        &admin,
                        "set_account_roles",
                        &[RpcArg::Str(&guest), RpcArg::Str(roles)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected separate accounts error");
                    assert!(err.matches("separate accounts"), "{err}");
                }

                db.sql(&format!(
                    "insert into public.user_roles(user_id,role) values('{company}','lecturer')"
                ))
                .await?;
                assert_eq!(
                    rpc(&db, &company, "client_organisations", &[], "aal1").await?,
                    json!([])
                );
                assert_eq!(
                    rpc(&db, &company, "client_requests", &[], "aal1").await?,
                    json!([])
                );
                db.sql(&format!(
                    "delete from public.user_roles where user_id='{company}' and role='lecturer'"
                ))
                .await?;

                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&company), RpcArg::Str("{guest}")],
                    "aal1",
                )
                .await?;
                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&company), RpcArg::Str("{client}")],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    rpc(&db, &company, "client_organisations", &[], "aal1").await?,
                    json!([])
                );

                let err = rpc(
                    &db,
                    &manager,
                    "manage_client_organisation",
                    &[RpcArg::Str(&company), RpcArg::Str(&org), RpcArg::Bool(false)],
                    "aal1",
                )
                .await
                .expect_err("expected 42501 for manager managing client org");
                assert!(err.matches("42501"), "{err}");

                rpc(
                    &db,
                    &admin,
                    "manage_client_organisation",
                    &[RpcArg::Str(&company), RpcArg::Str(&org), RpcArg::Bool(false)],
                    "aal1",
                )
                .await?;

                checks += 1;
                println!("PASS Combined company/staff accounts cannot combine customer gross and personal net access");
            }

            // 8. Only administrative permission responses contain policy, gross or platform amounts
            {
                for who in [&manager, &teacher, &senior, &company, &guest] {
                    let access = rpc(&db, who, "commission_access", &[], "aal1").await?;
                    assert!(
                        !access
                            .as_object()
                            .is_some_and(|o| o.contains_key("regular_lecturer_percent"))
                    );
                    assert!(
                        !access
                            .as_object()
                            .is_some_and(|o| o.contains_key("senior_lecturer_percent"))
                    );

                    let err = db
                        .actor(who, "select * from private.job_commission_offers")
                        .await
                        .expect_err("expected permission denied on private.job_commission_offers");
                    assert!(err.matches("permission denied"), "{err}");

                    let err = db
                        .actor(who, "select private.role_net(100,auth.uid(),null)")
                        .await
                        .expect_err("expected permission denied on private.role_net");
                    assert!(err.matches("permission denied"), "{err}");

                    let err = db
                        .actor_with_aal(who, "aal1", "select * from public.commission_report()")
                        .await
                        .expect_err("expected Gross finance permission error on commission_report");
                    assert!(err.matches("Gross finance permission"), "{err}");

                    let err = rpc(
                        &db,
                        who,
                        "commission_offer_policy",
                        &[RpcArg::Str(&untouched)],
                        "aal1",
                    )
                    .await
                    .expect_err(
                        "expected Gross finance permission error on commission_offer_policy",
                    );
                    assert!(err.matches("Gross finance permission"), "{err}");
                }

                let access = rpc(&db, &admin, "commission_access", &[], "aal1").await?;
                assert_eq!(access["regular_lecturer_percent"].as_f64(), Some(31.0));
                assert_eq!(access["senior_lecturer_percent"].as_f64(), Some(73.0));
                let password_only_access =
                    rpc(&db, &admin, "commission_access", &[], "aal1").await?;
                assert_eq!(password_only_access["regular_lecturer_percent"].as_f64(), Some(31.0));
                assert_eq!(password_only_access["senior_lecturer_percent"].as_f64(), Some(73.0));
                // The later individual compensation DTO is exercised by
                // manual-pricing-db-tests on the current migration set.

                checks += 1;
                println!("PASS Only administrative permission responses contain policy, gross or platform amounts");
            }

            // 9. Maximum lecturer budget uses the captured senior price per position and keeps confidential totals administrative
            {
                let budget_job = create_capacity_job(&db, &admin, &org, 10, 100.01, 3).await?;
                let admin_state = rpc(
                    &db,
                    &admin,
                    "job_lifecycle",
                    &[RpcArg::Str(&budget_job)],
                    "aal1",
                )
                .await?;
                let owner_state = rpc(
                    &db,
                    &owner,
                    "job_lifecycle",
                    &[RpcArg::Str(&budget_job)],
                    "aal1",
                )
                .await?;
                assert_num_eq(&admin_state["max_net_budget"], 219.03, "admin max_net_budget");
                assert_num_eq(&owner_state["max_net_budget"], 219.03, "owner max_net_budget");
                let admin_offer = offer(&db, &admin, &budget_job).await?;
                assert!(
                    (json_num(&admin_offer["total_amount"])? * 3.0 - 93.0).abs() < 1e-9,
                    "expected admin offer total * 3 == 93, got {}",
                    admin_offer["total_amount"]
                );

                for who in [&manager, &teacher, &senior] {
                    assert_eq!(
                        rpc(&db, who, "job_lifecycle", &[RpcArg::Str(&budget_job)], "aal1")
                            .await?["max_net_budget"],
                        Value::Null
                    );
                }
                assert_num_eq(
                    &rpc(
                        &db,
                        &admin,
                        "job_lifecycle",
                        &[RpcArg::Str(&budget_job)],
                        "aal1",
                    )
                    .await?["max_net_budget"],
                    219.03,
                    "admin max_net_budget recheck",
                );

                let receipt =
                    claim_job(&db, &teacher, &budget_job, &random_uuid(), None).await?;
                assert_eq!(receipt["status"], "confirmed");
                let receipt_claim_id = receipt["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new(format!("Missing claim_id in {receipt}")))?;

                let accepted = db
                    .sql(&format!(
                        "select row_to_json(c) from public.job_claims c where id='{receipt_claim_id}'"
                    ))
                    .await?;
                let revenue = db
                    .sql(&format!(
                        "select row_to_json(r) from private.claim_revenue_ledger r where claim_id='{receipt_claim_id}'"
                    ))
                    .await?;

                assert_num_eq(
                    &rpc(
                        &db,
                        &admin,
                        "job_lifecycle",
                        &[RpcArg::Str(&budget_job)],
                        "aal1",
                    )
                    .await?["max_net_budget"],
                    219.03,
                    "admin max_net_budget after claim",
                );
                assert_eq!(
                    db.sql(&format!(
                        "select row_to_json(c) from public.job_claims c where id='{receipt_claim_id}'"
                    ))
                    .await?,
                    accepted
                );
                assert_eq!(
                    db.sql(&format!(
                        "select row_to_json(r) from private.claim_revenue_ledger r where claim_id='{receipt_claim_id}'"
                    ))
                    .await?,
                    revenue
                );
                assert_num_eq(
                    &rpc(&db, &admin, "job_lifecycle", &[RpcArg::Str(&legacy)], "aal1")
                        .await?["max_net_budget"],
                    50.0,
                    "admin legacy max_net_budget",
                );
                assert_num_eq(
                    &rpc(&db, &manager, "job_lifecycle", &[RpcArg::Str(&legacy)], "aal1")
                        .await?["max_net_budget"],
                    50.0,
                    "manager legacy max_net_budget",
                );
                assert_eq!(
                    db.sql(&format!(
                        "select row_to_json(c) from public.job_claims c where id='{historic_claim_id}'"
                    ))
                    .await?,
                    before_claim
                );
                assert_eq!(
                    db.sql(&format!(
                        "select row_to_json(r) from private.claim_revenue_ledger r where claim_id='{historic_claim_id}'"
                    ))
                    .await?,
                    before_revenue
                );

                checks += 1;
                println!("PASS Maximum lecturer budget uses the captured senior price per position and keeps confidential totals administrative");
            }

            // 10. Raw REST table has no pay quote; own role-specific RPC quote has exact net with no gross or percentage keys
            let id = create_capacity_job(&db, &admin, &org, 2, 100.01, 2).await?;
            {
                for who in [&teacher, &senior, &manager] {
                    let raw: Value = serde_json::from_str(
                        &db.actor_with_aal(
                            who,
                            "aal1",
                            &format!("select row_to_json(j) from public.jobs j where id='{id}'"),
                        )
                        .await?,
                    )?;
                    assert_num_eq(&raw["amount"], 0.0, "raw jobs.amount");
                    assert_num_eq(&raw["total_amount"], 0.0, "raw jobs.total_amount");
                }
                let regular = offer(&db, &teacher, &id).await?;
                let higher = offer(&db, &senior, &id).await?;
                let managed = offer(&db, &manager, &id).await?;
                assert_num_eq(&regular["total_amount"], 31.0, "regular total_amount");
                assert_num_eq(&higher["total_amount"], 73.01, "higher total_amount");
                assert_eq!(managed["total_amount"], Value::Null);
                for row in [&regular, &higher, &managed] {
                    let has_sensitive = row.as_object().is_some_and(|obj| {
                        obj.keys().any(|key| {
                            key.contains("gross")
                                || key.contains("platform")
                                || key.contains("percent")
                                || key.contains("pricing_mode")
                        })
                    });
                    assert!(!has_sensitive, "unexpected sensitive key in {row}");
                }
                assert_ne!(regular["terms_version"], higher["terms_version"]);

                checks += 1;
                println!("PASS Raw REST table has no pay quote; own role-specific RPC quote has exact net with no gross or percentage keys");
            }

            // 11. Tampered quote, opposite-role quote and pre-promotion quote cannot accept a different deal
            {
                let quote = offer(&db, &teacher, &id).await?;
                let senior_quote = offer(&db, &senior, &id).await?;
                let quote_ver = quote["terms_version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("missing quote terms_version"))?;
                let senior_ver = senior_quote["terms_version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("missing senior_quote terms_version"))?;

                assert_eq!(
                    claim_job(&db, &teacher, &id, &random_uuid(), Some(senior_ver))
                        .await?["status"],
                    "terms_changed"
                );
                assert_eq!(
                    claim_job(&db, &teacher, &id, &random_uuid(), Some(quote_ver + 10))
                        .await?["status"],
                    "terms_changed"
                );
                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&teacher), RpcArg::Str("{senior_lecturer}")],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    claim_job(&db, &teacher, &id, &random_uuid(), Some(quote_ver))
                        .await?["status"],
                    "terms_changed"
                );
                assert_num_eq(
                    &offer(&db, &teacher, &id).await?["total_amount"],
                    73.01,
                    "promoted teacher offer",
                );
                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&teacher), RpcArg::Str("{lecturer}")],
                    "aal1",
                )
                .await?;

                checks += 1;
                println!("PASS Tampered quote, opposite-role quote and pre-promotion quote cannot accept a different deal");
            }

            // 12. Different roles claim one capacity offer at separate exact pay with conserved private revenue
            let key = random_uuid();
            let first_claim: String;
            {
                let first = claim_job(&db, &teacher, &id, &key, None).await?;
                assert_eq!(first["status"], "confirmed");
                first_claim = first["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new(format!("Missing claim_id in {first}")))?
                    .to_owned();
                assert_eq!(
                    claim_job(&db, &senior, &id, &random_uuid(), None).await?["status"],
                    "confirmed"
                );

                let net = db
                    .sql_json(&format!(
                        "select json_agg(total_amount order by total_amount) from public.job_claims where job_id='{id}'"
                    ))
                    .await?;
                let net_arr = net
                    .as_array()
                    .ok_or_else(|| QaError::new(format!("Expected json_agg array, got {net}")))?;
                assert_eq!(net_arr.len(), 2);
                assert_num_eq(&net_arr[0], 31.0, "net[0]");
                assert_num_eq(&net_arr[1], 73.01, "net[1]");

                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.claim_revenue_ledger where job_id='{id}' and gross_total_amount=platform_total_amount+lecturer_net_total_amount"
                    ))
                    .await?,
                    "2"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.assignment_sessions where claim_id in(select id from public.job_claims where job_id='{id}')"
                    ))
                    .await?,
                    "2"
                );

                checks += 1;
                println!("PASS Different roles claim one capacity offer at separate exact pay with conserved private revenue");
            }

            // 13. Later senior promotion cannot reprice accepted claims and idempotent old quote retry keeps original receipt
            {
                let before = db
                    .sql(&format!(
                        "select row_to_json(c) from public.job_claims c where id='{first_claim}'"
                    ))
                    .await?;
                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&teacher), RpcArg::Str("{senior_lecturer}")],
                    "aal1",
                )
                .await?;
                let retry = claim_job(&db, &teacher, &id, &key, Some(21)).await?;
                assert_eq!(retry["status"], "confirmed");
                assert_eq!(retry["claim_id"], first_claim);
                assert_eq!(
                    db.sql(&format!(
                        "select row_to_json(c) from public.job_claims c where id='{first_claim}'"
                    ))
                    .await?,
                    before
                );

                let err = db
                    .sql(&format!(
                        "update private.claim_revenue_ledger set lecturer_net_total_amount=999 where claim_id='{first_claim}'"
                    ))
                    .await
                    .expect_err("expected immutable error on claim_revenue_ledger update");
                assert!(err.matches("immutable"), "{err}");

                let err = rpc(
                    &db,
                    &admin,
                    "set_job_commission",
                    &[
                        RpcArg::Str(&id),
                        RpcArg::Int(200),
                        RpcArg::Int(200),
                        RpcArg::Null,
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected Only unaccepted error on set_job_commission");
                assert!(err.matches("Only unaccepted"), "{err}");

                checks += 1;
                println!("PASS Later senior promotion cannot reprice accepted claims and idempotent old quote retry keeps original receipt");
            }

            // 14. Rounding uses exact cents and platform receives only residual; fixed policy rejects arbitrary parameters
            {
                let tiny = create_capacity_job(&db, &admin, &org, 3, 0.05, 2).await?;
                assert_num_eq(
                    &offer(&db, &senior, &tiny).await?["total_amount"],
                    0.04,
                    "senior tiny offer",
                );
                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&teacher), RpcArg::Str("{lecturer}")],
                    "aal1",
                )
                .await?;
                assert_num_eq(
                    &offer(&db, &teacher, &tiny).await?["total_amount"],
                    0.02,
                    "teacher tiny offer",
                );
                assert_eq!(
                    claim_job(&db, &teacher, &tiny, &random_uuid(), None).await?["status"],
                    "confirmed"
                );
                assert_eq!(
                    claim_job(&db, &senior, &tiny, &random_uuid(), None).await?["status"],
                    "confirmed"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.claim_revenue_ledger where job_id='{tiny}' and gross_total_amount=platform_total_amount+lecturer_net_total_amount"
                    ))
                    .await?,
                    "2"
                );
                let payload4 = pricing_payload(4, 100.01)?.to_string();
                let req4 = random_uuid();
                let err = rpc(
                    &db,
                    &admin,
                    "create_commission_job",
                    &[
                        RpcArg::Str(&org),
                        RpcArg::Str(&payload4),
                        RpcArg::Int(50),
                        RpcArg::Str(&req4),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected configured separately error");
                assert!(err.matches("configured separately"), "{err}");

                checks += 1;
                println!("PASS Rounding uses exact cents and platform receives only residual; fixed policy rejects arbitrary parameters");
            }

            // 15. Policy changes affect future offers while quoted and accepted offer snapshots remain stable
            {
                let pending = create_capacity_job(&db, &admin, &org, 5, 100.0, 1).await?;
                let before = offer(&db, &teacher, &pending).await?;
                let updated = rpc(
                    &db,
                    &admin,
                    "configure_compensation_policy",
                    &[RpcArg::Int(32), RpcArg::Int(74), RpcArg::Int(1)],
                    "aal1",
                )
                .await?;
                assert_eq!(updated["policy_version"], 2);
                assert_eq!(offer(&db, &teacher, &pending).await?, before);
                assert_num_eq(
                    &rpc(&db, &admin, "job_lifecycle", &[RpcArg::Str(&pending)], "aal1")
                        .await?["max_net_budget"],
                    73.0,
                    "pending max_net_budget",
                );

                let captured = rpc(
                    &db,
                    &admin,
                    "commission_offer_policy",
                    &[RpcArg::Str(&pending)],
                    "aal1",
                )
                .await?;
                assert_eq!(captured["regular_lecturer_percent"].as_f64(), Some(31.0));
                assert_eq!(captured["senior_lecturer_percent"].as_f64(), Some(73.0));
                assert_eq!(captured["policy_version"], 1);

                let future = create_capacity_job(&db, &admin, &org, 6, 100.0, 1).await?;
                assert_num_eq(
                    &offer(&db, &teacher, &future).await?["total_amount"],
                    32.0,
                    "future offer total_amount",
                );

                let before_ver = before["terms_version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("missing before terms_version"))?;
                assert_eq!(
                    claim_job(&db, &teacher, &pending, &random_uuid(), Some(before_ver))
                        .await?["status"],
                    "confirmed"
                );

                let err = rpc(
                    &db,
                    &admin,
                    "configure_compensation_policy",
                    &[RpcArg::Int(99), RpcArg::Int(10), RpcArg::Int(2)],
                    "aal1",
                )
                .await
                .expect_err("expected Invalid compensation error");
                assert!(err.matches("Invalid compensation"), "{err}");

                let audit = db
                    .actor_with_aal(
                        &manager,
                        "aal1",
                        "select coalesce(json_agg(a),'[]') from public.audit_events a",
                    )
                    .await?;
                assert!(
                    !(audit.contains("regular_percent")
                        || audit.contains("senior_percent")
                        || audit.contains("lecturer_percent")),
                    "unexpected policy percent key in audit_events: {audit}"
                );

                checks += 1;
                println!("PASS Policy changes affect future offers while quoted and accepted offer snapshots remain stable");
            }

            // 16. Duplicated commissioned offers capture the current private policy and remain claimable without changing accepted source history
            {
                let source_claims = db
                    .sql(&format!(
                        "select jsonb_agg(to_jsonb(c) order by c.id) from public.job_claims c where job_id='{id}'"
                    ))
                    .await?;
                let source_revenue = db
                    .sql(&format!(
                        "select jsonb_agg(to_jsonb(r) order by r.claim_id) from private.claim_revenue_ledger r where job_id='{id}'"
                    ))
                    .await?;
                let source_policy = rpc(
                    &db,
                    &admin,
                    "commission_offer_policy",
                    &[RpcArg::Str(&id)],
                    "aal1",
                )
                .await?;
                assert_eq!(source_policy["policy_version"], 1);

                let source_state =
                    rpc(&db, &admin, "job_lifecycle", &[RpcArg::Str(&id)], "aal1").await?;
                let source_version = source_state["version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("missing source_state version"))?;
                let request = random_uuid();
                let duplicate_payload =
                    json!({"title": "Fictional policy-versioned duplicate"}).to_string();
                let parameters = [
                    RpcArg::Str(&id),
                    RpcArg::Str("duplicate"),
                    RpcArg::Int(source_version),
                    RpcArg::Str(&request),
                    RpcArg::Str(&duplicate_payload),
                ];
                let duplicate_val =
                    rpc(&db, &admin, "manage_job_offer", &parameters, "aal1").await?;
                assert_eq!(
                    rpc(&db, &admin, "manage_job_offer", &parameters, "aal1").await?,
                    duplicate_val
                );
                let duplicate = duplicate_val
                    .as_str()
                    .ok_or_else(|| QaError::new(format!("Expected duplicate id, got {duplicate_val}")))?
                    .to_owned();
                assert_ne!(duplicate, id);

                let captured = rpc(
                    &db,
                    &admin,
                    "commission_offer_policy",
                    &[RpcArg::Str(&duplicate)],
                    "aal1",
                )
                .await?;
                assert_eq!(captured["regular_lecturer_percent"].as_f64(), Some(32.0));
                assert_eq!(captured["senior_lecturer_percent"].as_f64(), Some(74.0));
                assert_eq!(captured["policy_version"], 2);
                assert_eq!(
                    db.sql(&format!(
                        "select amount||','||total_amount from public.jobs where id='{duplicate}'"
                    ))
                    .await?,
                    "0.00,0.00"
                );

                let draft = rpc(
                    &db,
                    &admin,
                    "job_lifecycle",
                    &[RpcArg::Str(&duplicate)],
                    "aal1",
                )
                .await?;
                let draft_version = draft["version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("missing draft version"))?;
                let pub_req = random_uuid();
                rpc(
                    &db,
                    &admin,
                    "manage_job_offer",
                    &[
                        RpcArg::Str(&duplicate),
                        RpcArg::Str("published"),
                        RpcArg::Int(draft_version),
                        RpcArg::Str(&pub_req),
                        RpcArg::Str("{}"),
                    ],
                    "aal1",
                )
                .await?;

                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&guest), RpcArg::Str("{lecturer}")],
                    "aal1",
                )
                .await?;
                let quote = offer(&db, &guest, &duplicate).await?;
                assert_num_eq(&quote["amount"], 32.0, "guest duplicate amount");
                assert_num_eq(&quote["total_amount"], 32.0, "guest duplicate total_amount");
                assert_num_eq(
                    &offer(&db, &senior, &duplicate).await?["total_amount"],
                    74.01,
                    "senior duplicate total_amount",
                );

                let quote_ver = quote["terms_version"]
                    .as_i64()
                    .ok_or_else(|| QaError::new("missing quote terms_version"))?;
                let receipt =
                    claim_job(&db, &guest, &duplicate, &random_uuid(), Some(quote_ver)).await?;
                assert_eq!(receipt["status"], "confirmed");
                let receipt_claim_id = receipt["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new(format!("Missing claim_id in {receipt}")))?;
                assert_eq!(
                    db.sql(&format!(
                        "select total_amount from public.job_claims where id='{receipt_claim_id}'"
                    ))
                    .await?,
                    "32.00"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select jsonb_agg(to_jsonb(c) order by c.id) from public.job_claims c where job_id='{id}'"
                    ))
                    .await?,
                    source_claims
                );
                assert_eq!(
                    db.sql(&format!(
                        "select jsonb_agg(to_jsonb(r) order by r.claim_id) from private.claim_revenue_ledger r where job_id='{id}'"
                    ))
                    .await?,
                    source_revenue
                );
                assert_eq!(
                    rpc(
                        &db,
                        &admin,
                        "commission_offer_policy",
                        &[RpcArg::Str(&id)],
                        "aal1"
                    )
                    .await?,
                    source_policy
                );
                rpc(
                    &db,
                    &manager,
                    "set_account_roles",
                    &[RpcArg::Str(&guest), RpcArg::Str("{guest}")],
                    "aal1",
                )
                .await?;

                checks += 1;
                println!("PASS Duplicated commissioned offers capture the current private policy and remain claimable without changing accepted source history");
            }

            // 17. Own company request/spend projections expose gross only, no net or split
            {
                let requests = db
                    .actor_json(
                        &company,
                        "select coalesce(json_agg(r),'[]') from public.client_requests() r",
                    )
                    .await?;
                assert!(
                    !requests
                        .as_array()
                        .ok_or_else(|| QaError::new("expected client_requests array"))?
                        .is_empty()
                );
                let requests_json = requests.to_string();
                assert!(
                    !(requests_json.contains("lecturer_net")
                        || requests_json.contains("platform_percent")
                        || requests_json.contains("regular_lecturer_percent")
                        || requests_json.contains("senior_lecturer_percent")),
                    "unexpected net/split key in client_requests: {requests_json}"
                );
                assert_eq!(offers(&db, &company).await?, json!([]));
                for who in [&company, &guest] {
                    for version in [1, 21, 999] {
                        assert_eq!(
                            rpc(
                                &db,
                                who,
                                "claim_job",
                                &[
                                    RpcArg::Str(&id),
                                    RpcArg::Str(&random_uuid()),
                                    RpcArg::Int(version),
                                ],
                                "aal1",
                            )
                            .await?["status"],
                            "not_eligible"
                        );
                    }
                }

                checks += 1;
                println!("PASS Own company request/spend projections expose gross only, no net or split");
            }

            // 18. Anonymous/private helper execution and forged metadata cannot supply roles or pay
            {
                let err = db
                    .sql("set role anon;select public.job_offers()")
                    .await
                    .expect_err("expected permission denied for anon job_offers");
                assert!(err.matches("permission denied"), "{err}");

                let err = db
                    .actor(&guest, "select private.claim_job_base(null,null,null)")
                    .await
                    .expect_err("expected permission denied for private.claim_job_base");
                assert!(err.matches("permission denied"), "{err}");

                let forged_claims = json!({
                    "sub": guest,
                    "aal": "aal1",
                    "role": "authenticated",
                    "user_metadata": {
                        "roles": ["admin", "senior_lecturer"],
                    },
                })
                .to_string();
                let answer = db
                    .actor(
                        &guest,
                        &format!(
                            "set local request.jwt.claims={};select public.commission_access()",
                            q(&forged_claims)
                        ),
                    )
                    .await?;
                let parsed: Value = serde_json::from_str(&answer)?;
                assert_eq!(parsed["can_manage_gross"], false);

                checks += 1;
                println!("PASS Anonymous/private helper execution and forged metadata cannot supply roles or pay");
            }

            println!("\n{checks} delegated-role/private-pricing PostgreSQL checks passed.");
            Ok(())
        },
    )
    .await
    .expect("db_delegated_pricing failed");
}

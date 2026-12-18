//! Ported from `scripts/company-employee-accounts-db-tests.mjs`.
//! Native company membership and account authority checks against a disposable SQL database.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::Value;

use crate::qa;
use crate::qa::db::{TestDatabase, q, with_default_test_database};

async fn list_employees(
    db: &Arc<TestDatabase>,
    who: &str,
    org: &str,
    at: &str,
    id: &str,
    limit: i64,
) -> Result<Value, qa::QaError> {
    db.actor_json(
        who,
        &format!(
            "select public.company_employee_accounts({},{at},{id},{limit})",
            q(org)
        ),
    )
    .await
}

async fn manage_membership(
    db: &Arc<TestDatabase>,
    who: &str,
    user: &str,
    org: &str,
    remove: bool,
) -> Result<String, qa::QaError> {
    db.actor(
        who,
        &format!(
            "select public.manage_client_organisation({},{},{remove})",
            q(user),
            q(org)
        ),
    )
    .await
}

async fn own_membership(
    db: &Arc<TestDatabase>,
    who: &str,
    org: &str,
) -> Result<String, qa::QaError> {
    db.actor(
        who,
        &format!(
            "select count(*) from public.client_organisation_memberships where user_id={} and organisation_id={} and removed_at is null",
            q(who),
            q(org)
        ),
    )
    .await
}

fn item_by_id<'a>(items: &'a [Value], target_id: &str) -> &'a Value {
    items
        .iter()
        .find(|item| item["id"].as_str() == Some(target_id))
        .unwrap_or_else(|| panic!("expected employee item for {target_id}"))
}

fn assert_err_code<T: std::fmt::Debug>(res: Result<T, qa::QaError>, code: &str, label: &str) {
    let err = res.expect_err(label);
    assert!(err.matches(code), "{label}: expected {code}, got {err}");
}

#[tokio::test]
async fn db_company_employee_accounts() {
    if !qa::require_portal_test_mode("db_company_employee_accounts") {
        return;
    }

    with_default_test_database("company_employee_accounts", |db| async move {
        let admin = qa::util::random_uuid();
        let manager = qa::util::random_uuid();
        let first = qa::util::random_uuid();
        let second = qa::util::random_uuid();
        let elevated = qa::util::random_uuid();
        let foreign = qa::util::random_uuid();
        let removed = qa::util::random_uuid();
        let wrong_role = qa::util::random_uuid();
        let company = qa::util::random_uuid();
        let other_company = qa::util::random_uuid();

        let people = [
            &admin,
            &manager,
            &first,
            &second,
            &elevated,
            &foreign,
            &removed,
            &wrong_role,
        ];
        let roles = [
            (&admin, "admin"),
            (&manager, "management"),
            (&first, "client"),
            (&second, "client"),
            (&elevated, "admin"),
            (&elevated, "client"),
            (&foreign, "client"),
            (&removed, "client"),
            (&wrong_role, "lecturer"),
        ];

        let users_sql = people
            .iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{})", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        let roles_sql = roles
            .iter()
            .map(|(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");
        let people_in_sql = people.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");

        db.sql(&format!(
            "insert into auth.users(id,email) values\n    {users_sql};\n    \
             insert into public.user_roles(user_id,role) values {roles_sql};\n    \
             update public.profiles set display_name = 'Fictional employee' where id in ({people_in_sql});\n    \
             insert into public.organisations(id,name) values ({},'Fictional company'),({},'Other fictional company');\n    \
             insert into public.client_organisation_memberships(user_id,organisation_id,created_at,removed_at) values\n      \
               ({},{},'2006-01-03T08:00:00Z',null),\n      \
               ({},{},'2006-01-03T08:00:00Z',null),\n      \
               ({},{},'2006-01-03T08:00:00Z',now()),\n      \
               ({},{},'2006-01-03T08:00:00Z',null);",
            q(&company),
            q(&other_company),
            q(&elevated),
            q(&company),
            q(&foreign),
            q(&other_company),
            q(&removed),
            q(&company),
            q(&wrong_role),
            q(&company),
        ))
        .await?;

        manage_membership(&db, &admin, &first, &company, false).await?;
        manage_membership(&db, &admin, &second, &company, false).await?;
        manage_membership(&db, &admin, &first, &other_company, false).await?;
        db.sql(&format!(
            "update public.profiles set active = false where id={};",
            q(&second)
        ))
        .await?;

        let employees = list_employees(&db, &admin, &company, "null", "null", 25).await?;
        let emp_items = employees["items"]
            .as_array()
            .ok_or_else(|| qa::QaError::new("expected employees.items array"))?;
        let emp_ids: BTreeSet<&str> = emp_items.iter().filter_map(|x| x["id"].as_str()).collect();
        assert_eq!(
            emp_ids,
            BTreeSet::from([first.as_str(), second.as_str(), elevated.as_str()])
        );
        assert_eq!(
            item_by_id(emp_items, &first)["email"].as_str(),
            Some(format!("{first}@example.invalid").as_str())
        );
        assert_eq!(item_by_id(emp_items, &second)["active"], false);
        assert_eq!(item_by_id(emp_items, &elevated)["can_manage"], true);
        assert_eq!(item_by_id(emp_items, &first)["can_manage"], true);

        let other_employees =
            list_employees(&db, &admin, &other_company, "null", "null", 25).await?;
        let other_ids: BTreeSet<&str> = other_employees["items"]
            .as_array()
            .ok_or_else(|| qa::QaError::new("expected other employees.items array"))?
            .iter()
            .filter_map(|x| x["id"].as_str())
            .collect();
        assert_eq!(
            other_ids,
            BTreeSet::from([first.as_str(), foreign.as_str()])
        );
        assert_eq!(own_membership(&db, &first, &company).await?, "1");

        let page = list_employees(&db, &admin, &company, "null", "null", 1).await?;
        let page_items = page["items"]
            .as_array()
            .ok_or_else(|| qa::QaError::new("expected page.items array"))?;
        let boundary = &page_items[0];
        let boundary_added_at = boundary["added_at"]
            .as_str()
            .ok_or_else(|| qa::QaError::new("expected boundary.added_at"))?;
        let boundary_id = boundary["id"]
            .as_str()
            .ok_or_else(|| qa::QaError::new("expected boundary.id"))?;
        let remaining = list_employees(
            &db,
            &admin,
            &company,
            &q(boundary_added_at),
            &q(boundary_id),
            25,
        )
        .await?;
        assert_eq!(page["has_more"], true);
        assert_eq!(remaining["has_more"], false);
        let remaining_items = remaining["items"]
            .as_array()
            .ok_or_else(|| qa::QaError::new("expected remaining.items array"))?;
        let combined: Vec<Value> = page_items
            .iter()
            .chain(remaining_items.iter())
            .cloned()
            .collect();
        assert_eq!(combined, *emp_items);

        assert_err_code(
            list_employees(&db, &admin, &company, &q(boundary_added_at), "null", 25).await,
            "22023",
            "unpaired cursor rejected",
        );
        assert_err_code(
            list_employees(
                &db,
                &admin,
                &qa::util::random_uuid(),
                "null",
                "null",
                25,
            )
            .await,
            "42501",
            "unknown company rejected",
        );
        println!("PASS distinct employees, explicit target authority, company scope and cursor pages");

        assert_err_code(
            list_employees(&db, &first, &company, "null", "null", 25).await,
            "42501",
            "client list rejected",
        );
        assert_err_code(
            list_employees(&db, &foreign, &company, "null", "null", 25).await,
            "42501",
            "foreign client list rejected",
        );
        assert_err_code(
            manage_membership(&db, &first, &foreign, &company, false).await,
            "42501",
            "client membership edit rejected",
        );
        assert_err_code(
            manage_membership(&db, &manager, &elevated, &company, true).await,
            "42501",
            "manager removing elevated member rejected",
        );
        manage_membership(&db, &admin, &elevated, &company, true).await?;
        assert_eq!(own_membership(&db, &elevated, &company).await?, "0");

        db.sql("delete from public.role_permissions where role='management' and permission='users.manage'")
            .await?;
        assert_err_code(
            list_employees(&db, &manager, &company, "null", "null", 25).await,
            "42501",
            "manager without permission rejected",
        );
        assert_eq!(
            db.sql(
                "select has_function_privilege('anon','public.company_employee_accounts(uuid,timestamptz,uuid,integer)','execute')",
            )
            .await?,
            "f"
        );
        println!("PASS no company self-service, elevated-account protection and missing-grant denial");

        manage_membership(&db, &admin, &first, &company, true).await?;
        assert_eq!(own_membership(&db, &first, &company).await?, "0");
        assert_eq!(own_membership(&db, &first, &other_company).await?, "1");
        let after_revoke = list_employees(&db, &admin, &company, "null", "null", 25).await?;
        let mut remaining_ids: Vec<&str> = after_revoke["items"]
            .as_array()
            .ok_or_else(|| qa::QaError::new("expected after_revoke.items array"))?
            .iter()
            .filter_map(|x| x["id"].as_str())
            .collect();
        remaining_ids.sort();
        assert_eq!(remaining_ids, vec![second.as_str()]);
        assert_eq!(
            db.sql(&format!(
                "select active from public.profiles where id={}",
                q(&first)
            ))
            .await?,
            "t"
        );
        assert_eq!(
            db.sql(&format!(
                "select role from public.user_roles where user_id={}",
                q(&first)
            ))
            .await?,
            "client"
        );
        println!("PASS revocation removes only the chosen company membership and keeps the separate login");
        Ok(())
    })
    .await
    .expect("db_company_employee_accounts failed");
}

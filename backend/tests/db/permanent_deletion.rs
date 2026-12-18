//! Ported from `scripts/permanent-deletion-db-tests.mjs`.
//! Real disposable PostgreSQL checks for permanent-deletion scope, authority,
//! and fencing. Auth claims and Storage metadata are emulated; native
//! byte/Auth/HTTP deletion is checked separately by the API suite.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::contracts::account_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

/// Executes a SQL statement under the restricted `service_role` database role.
async fn service(db: &TestDatabase, statement: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin;set local role service_role;set local request.jwt.claims='{{\"role\":\"service_role\"}}';{statement};commit;"
    ))
    .await
}

/// Calls a public RPC function as an authenticated actor and validates deletion
/// responses against the Account OpenAPI contract.
async fn call(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &str,
    aal: &str,
) -> Result<Value, QaError> {
    let wire = db
        .actor_with_aal(who, aal, &format!("select public.{name}({args})"))
        .await?;
    let val: Value = serde_json::from_str(&wire)?;
    match name {
        "deletion_access" => account_response("/v1/deletions/access", "get", 200, &val)?,
        "deletion_resources" => account_response("/v1/deletions/resources", "get", 200, &val)?,
        "deletion_preview" => account_response("/v1/deletions/preview", "post", 200, &val)?,
        "deletion_operations" => account_response("/v1/deletions/operations", "get", 200, &val)?,
        "deletion_confirm" => {
            if val.get("status").and_then(Value::as_str) == Some("completed") {
                account_response("/v1/deletions/operations/{id}", "post", 200, &val)?;
            } else {
                account_response("/v1/deletions/confirm", "post", 202, &val)?;
            }
        }
        _ => {}
    }
    Ok(val)
}

/// Calls a `_deletion_<name>` worker function as `service_role`.
async fn worker(db: &TestDatabase, name: &str, args: &str) -> Result<Value, QaError> {
    let wire = service(db, &format!("select public._deletion_{name}({args})")).await?;
    let val: Value = serde_json::from_str(&wire)?;
    if name == "complete" {
        account_response("/v1/deletions/operations/{id}", "post", 200, &val)?;
    }
    Ok(val)
}

async fn plan(db: &TestDatabase, kind: &str, id: &str, who: &str) -> Result<Value, QaError> {
    call(
        db,
        who,
        "deletion_preview",
        &format!("{},{}", q(kind), q(id)),
        "aal1",
    )
    .await
}

async fn confirm(
    db: &TestDatabase,
    preview: &Value,
    who: &str,
    request_id: &str,
) -> Result<Value, QaError> {
    let plan_id = preview["plan_id"]
        .as_str()
        .ok_or_else(|| QaError::new("preview missing plan_id"))?;
    call(
        db,
        who,
        "deletion_confirm",
        &format!("{},{},'DELETE'", q(plan_id), q(request_id)),
        "aal1",
    )
    .await
}

async fn permit(db: &TestDatabase, operation: &Value, who: &str) -> Result<Value, QaError> {
    let op_id = operation["operation_id"]
        .as_str()
        .ok_or_else(|| QaError::new("operation missing operation_id"))?;
    call(db, who, "deletion_execution", &q(op_id), "aal1").await
}

fn key(operation: &Value, execution: &Value) -> String {
    let op_id = operation["operation_id"]
        .as_str()
        .expect("operation_id must be a string");
    let permit_id = execution["permit_id"]
        .as_str()
        .expect("permit_id must be a string");
    format!("{},{}", q(op_id), q(permit_id))
}

fn expect_code<T: std::fmt::Debug>(res: Result<T, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected failure with code {code}"));
    assert!(err.matches(code), "expected code {code}, got: {err}");
}

fn str_field<'a>(val: &'a Value, field: &str) -> &'a str {
    val[field]
        .as_str()
        .unwrap_or_else(|| panic!("expected string field '{field}' in {val}"))
}

fn has_string(arr: &Value, target: &str) -> bool {
    arr.as_array()
        .is_some_and(|items| items.iter().any(|v| v.as_str() == Some(target)))
}

fn has_blocker_kind(preview: &Value, kind: &str) -> bool {
    preview["blockers"]
        .as_array()
        .is_some_and(|items| items.iter().any(|b| b["kind"].as_str() == Some(kind)))
}

#[tokio::test]
async fn db_permanent_deletion() {
    if !crate::qa::require_portal_test_mode("db_permanent_deletion") {
        return;
    }

    with_default_test_database("permanent_deletion", |db| async move {
        let mut checks: usize = 0;

        let admin = random_uuid();
        let owner = random_uuid();
        let other = random_uuid();
        let manager = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id, email)
               values
    ({},'permanent-admin@example.invalid'),({},'permanent-owner@example.invalid'),
    ({},'permanent-other@example.invalid'),({},'permanent-manager@example.invalid');
    insert into public.user_roles(user_id,role) values ({},'admin'),({},'lecturer'),({},'lecturer'),({},'management');
    create schema storage;create table storage.objects(bucket_id text,name text,primary key(bucket_id,name));
    create trigger permanent_deletion_storage_fence before insert or update on storage.objects for each row execute function private.guard_deleted_storage_path();",
            q(&admin),
            q(&owner),
            q(&other),
            q(&manager),
            q(&admin),
            q(&owner),
            q(&other),
            q(&manager),
        ))
        .await?;

        let reserve = {
            let db = db.clone();
            let owner = owner.clone();
            move |who: Option<&str>, replace: Option<&str>| {
                let db = db.clone();
                let who_str = who.unwrap_or(&owner).to_owned();
                let replace_sql = match replace {
                    Some(r) => q(r),
                    None => "null".to_owned(),
                };
                async move {
                    call(
                        &db,
                        &who_str,
                        "reserve_document",
                        &format!(
                            "'Fictional private deletion.pdf','application/pdf',100,'personal','material',null,null,{},{},null",
                            q(&random_uuid()),
                            replace_sql
                        ),
                        "aal1",
                    )
                    .await
                }
            }
        };

        // Group 1
        {
            let target = random_uuid();
            let recovery = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values
            ({},'permanent-peer@example.invalid'),({},'permanent-recovery@example.invalid');
            insert into public.user_roles(user_id,role) values ({},'admin'),({},'admin');",
                q(&target),
                q(&recovery),
                q(&target),
                q(&recovery),
            ))
            .await?;
            expect_code(plan(&db, "account", &admin, &admin).await, "42501");
            expect_code(plan(&db, "account", &target, &manager).await, "42501");
            let preview = plan(&db, "account", &target, &admin).await?;
            assert_eq!(preview["can_confirm"], true);
            expect_code(
                call(
                    &db,
                    &admin,
                    "deletion_confirm",
                    &format!(
                        "{},{},'cancel'",
                        q(str_field(&preview, "plan_id")),
                        q(&random_uuid())
                    ),
                    "aal1",
                )
                .await,
                "22023",
            );
            let operation = confirm(&db, &preview, &admin, &random_uuid()).await?;
            assert_eq!(
                db.sql(&format!(
                    "select active from public.profiles where id={}",
                    q(&target)
                ))
                .await?,
                "f"
            );
            expect_code(permit(&db, &operation, &target).await, "42501");
            expect_code(permit(&db, &operation, &manager).await, "42501");
            let p = permit(&db, &operation, &admin).await?;
            assert!(!str_field(&p, "permit_id").is_empty());
            db.sql(&format!(
                "update public.profiles set active=false where id={};",
                q(&admin)
            ))
            .await?;

            let inner_res: Result<(), QaError> = async {
                expect_code(permit(&db, &operation, &admin).await, "42501");
                let execution = permit(&db, &operation, &recovery).await?;
                let applied = worker(&db, "apply", &key(&operation, &execution)).await?;
                assert_eq!(applied["id"], target);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.profiles where id={}",
                        q(&target)
                    ))
                    .await?,
                    "0"
                );
                db.sql(&format!("delete from auth.users where id={};", q(&target)))
                    .await?;
                let completed = worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution)),
                )
                .await?;
                assert_eq!(completed["status"], "completed");
                assert_eq!(
                    db.sql(
                        "select count(*) from public.user_roles r join public.profiles p on p.id=r.user_id
                where r.role='admin' and p.active"
                    )
                    .await?,
                    "1"
                );
                Ok(())
            }
            .await;

            let cleanup_res = db
                .sql(&format!(
                    "update public.profiles set active=true where id={};
                delete from auth.users where id={};",
                    q(&admin),
                    q(&recovery),
                ))
                .await;
            inner_res?;
            cleanup_res?;

            checks += 1;
            println!(
                "PASS Only an administrator peer can confirm and resume administrator account deletion"
            );
        }

        let document = reserve(None, None).await?;
        let second = reserve(Some(&owner), Some(str_field(&document, "document_id"))).await?;

        // Group 2
        {
            let target = random_uuid();
            let other_event = random_uuid();
            db.sql(&format!(
                "insert into public.personal_events(id,user_id,title,starts_at,ends_at) values
            ({},{},'Fictional reviewed appointment','2040-04-02 09:00Z','2040-04-02 10:00Z'),
            ({},{},'Fictional retained appointment','2040-04-03 09:00Z','2040-04-03 10:00Z');",
                q(&target),
                q(&owner),
                q(&other_event),
                q(&owner),
            ))
            .await?;
            let stale = plan(&db, "personal_event", &other_event, &owner).await?;
            let preview = db
                .actor_json(
                    &owner,
                    &format!(
                        "set local timezone to 'Europe/Berlin'; select public.deletion_preview('personal_event',{})",
                        q(&target)
                    ),
                )
                .await?;
            let receipt = random_uuid();
            let operation = db
                .actor_json(
                    &owner,
                    &format!(
                        "set local timezone to 'Australia/Brisbane';
            select public.deletion_confirm({},{},'DELETE')",
                        q(str_field(&preview, "plan_id")),
                        q(&receipt),
                    ),
                )
                .await?;
            let expired_permit = permit(&db, &operation, &owner).await?;
            let active_permit = permit(&db, &operation, &owner).await?;
            db.sql(&format!(
                "update private.deletion_plans set expires_at=statement_timestamp()-interval '1 minute'
            where id in ({},{});
          update private.deletion_permits set expires_at=statement_timestamp()-interval '1 minute'
            where id={};",
                q(str_field(&stale, "plan_id")),
                q(str_field(&preview, "plan_id")),
                q(str_field(&expired_permit, "permit_id")),
            ))
            .await?;
            assert_eq!(
                db.sql("select private.prune_administration_activity()")
                    .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_plans where id in ({},{})",
                    q(str_field(&stale, "plan_id")),
                    q(str_field(&preview, "plan_id")),
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_permits where id in ({},{})",
                    q(str_field(&expired_permit, "permit_id")),
                    q(str_field(&active_permit, "permit_id")),
                ))
                .await?,
                "1"
            );
            expect_code(
                confirm(&db, &stale, &owner, &random_uuid()).await,
                "22023",
            );
            assert_eq!(
                confirm(&db, &preview, &owner, &receipt).await?["operation_id"],
                operation["operation_id"]
            );
            worker(&db, "apply", &key(&operation, &active_permit)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &active_permit))
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                confirm(&db, &preview, &owner, &receipt).await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.personal_events where id={}",
                    q(&other_event)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where actor_id={} and resource_id={} and action='resource.deletion.completed'",
                    q(&owner),
                    q(&target),
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!(
                "PASS Expired review payloads are pruned and an authorised pending deletion keeps its scope and audit receipt"
            );
        }

        // Group 3
        {
            let company = random_uuid();
            let standalone = random_uuid();
            let assigned = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional contacts company');
          insert into public.organisation_contacts(id,organisation_id,name) values
            ({},{},'Fictional removable contact'),
            ({},{},'Fictional assigned contact');
          insert into public.course_templates(id,title) values({},'Fictional contacts template');
          insert into public.course_runs(id,template_id,organisation_id) values({},{},{});",
                q(&company),
                q(&standalone),
                q(&company),
                q(&assigned),
                q(&company),
                q(&template),
                q(&run),
                q(&template),
                q(&company),
            ))
            .await?;
            let access = call(&db, &manager, "deletion_access", "", "aal1").await?;
            assert!(has_string(&access["kinds"], "organisation_contact"));
            assert!(!has_string(&access["kinds"], "organisation"));
            assert!(!has_string(
                &call(&db, &owner, "deletion_access", "", "aal1").await?["kinds"],
                "organisation_contact"
            ));
            expect_code(
                plan(&db, "organisation", &company, &manager).await,
                "42501",
            );
            expect_code(
                plan(&db, "organisation_contact", &standalone, &owner).await,
                "42501",
            );

            let previous = plan(&db, "organisation_contact", &assigned, &manager).await?;
            assert_eq!(previous["can_confirm"], true);
            db.sql(&format!(
                "insert into private.company_dispatch_settings(organisation_id,contact_id)
            values({},{});
          insert into private.course_workspace_settings(run_id,contact_id)
            values({},{});",
                q(&company),
                q(&assigned),
                q(&run),
                q(&assigned),
            ))
            .await?;
            expect_code(
                confirm(&db, &previous, &manager, &random_uuid()).await,
                "40001",
            );
            let protected_contact = plan(&db, "organisation_contact", &assigned, &manager).await?;
            assert_eq!(protected_contact["can_confirm"], false);
            let mut blocker_kinds: Vec<String> = protected_contact["blockers"]
                .as_array()
                .expect("blockers array")
                .iter()
                .map(|b| str_field(b, "kind").to_owned())
                .collect();
            blocker_kinds.sort();
            assert_eq!(
                blocker_kinds,
                vec![
                    "private.company_dispatch_settings",
                    "private.course_workspace_settings",
                ]
            );
            expect_code(
                confirm(&db, &protected_contact, &manager, &random_uuid()).await,
                "23503",
            );

            let removable = plan(&db, "organisation_contact", &standalone, &manager).await?;
            assert_eq!(removable["label"], "Fictional removable contact");
            assert_eq!(removable["can_confirm"], true);
            assert_eq!(removable["counts"]["public.organisation_contacts"], 1);
            let operation = confirm(&db, &removable, &manager, &random_uuid()).await?;
            db.sql(&format!(
                "delete from public.user_roles where user_id={} and role='management'",
                q(&manager)
            ))
            .await?;
            expect_code(permit(&db, &operation, &manager).await, "42501");
            db.sql(&format!(
                "insert into public.user_roles(user_id,role) values({},'management')",
                q(&manager)
            ))
            .await?;
            let execution = permit(&db, &operation, &manager).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.organisation_contacts where id={}",
                    q(&standalone)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.organisations where id={}",
                    q(&company)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.organisation_contacts where id={}",
                    q(&assigned)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select contact_id from private.company_dispatch_settings where organisation_id={}",
                    q(&company)
                ))
                .await?,
                assigned
            );
            assert_eq!(
                db.sql(&format!(
                    "select contact_id from private.course_workspace_settings where run_id={}",
                    q(&run)
                ))
                .await?,
                assigned
            );

            checks += 1;
            println!(
                "PASS Organisation managers delete only the reviewed standalone contact and keep live references protected"
            );
        }

        // Group 4
        {
            let company = random_uuid();
            let foreign_company = random_uuid();
            let source = random_uuid();
            let replacement = random_uuid();
            let archived = random_uuid();
            let foreign = random_uuid();
            let template = random_uuid();
            let spare = random_uuid();
            let runs: Vec<String> = (0..61).map(|_| random_uuid()).collect();
            let all_runs_sql = runs
                .iter()
                .chain(std::iter::once(&spare))
                .map(|id| format!("({},{},{})", q(id), q(&template), q(&company)))
                .collect::<Vec<_>>()
                .join(",");
            let ws_sql = runs
                .iter()
                .map(|id| format!("({},{},3)", q(id), q(&source)))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into public.organisations(id,name) values
            ({},'Fictional contacts company'),({},'Fictional other company');
          insert into public.organisation_contacts(id,organisation_id,name,archived_at) values
            ({},{},'Fictional source',null),
            ({},{},'Fictional replacement',null),
            ({},{},'Fictional archived',now()),
            ({},{},'Fictional foreign',null);
          insert into public.course_templates(id,title) values({},'Fictional contact transfer');
          insert into public.course_runs(id,template_id,organisation_id) values
            {all_runs_sql};
          insert into private.course_workspace_settings(run_id,contact_id,version) values
            {ws_sql};
          insert into private.company_dispatch_settings(organisation_id,contact_id) values
            ({},{}),({},{});",
                q(&company),
                q(&foreign_company),
                q(&source),
                q(&company),
                q(&replacement),
                q(&company),
                q(&archived),
                q(&company),
                q(&foreign),
                q(&foreign_company),
                q(&template),
                q(&company),
                q(&source),
                q(&foreign_company),
                q(&foreign),
            ))
            .await?;

            let transfer = |preview: &Value, contact: Option<&str>, who: &str| {
                let db = db.clone();
                let plan_id = str_field(preview, "plan_id").to_owned();
                let contact_arg = match contact {
                    Some(c) => q(c),
                    None => "null".to_owned(),
                };
                let who = who.to_owned();
                async move {
                    call(
                        &db,
                        &who,
                        "reassign_organisation_contact",
                        &format!("{},{contact_arg}", q(&plan_id)),
                        "aal1",
                    )
                    .await
                }
            };

            let initial = plan(&db, "organisation_contact", &source, &manager).await?;
            assert_eq!(
                initial["contact_reassignment"],
                json!({
                    "course_count": 61,
                    "company_default_count": 1,
                    "replacements": [{ "id": replacement, "name": "Fictional replacement" }],
                    "has_more": false,
                })
            );
            expect_code(transfer(&initial, Some(&replacement), &owner).await, "22023");
            for invalid in [&source, &archived, &foreign] {
                expect_code(transfer(&initial, Some(invalid), &manager).await, "22023");
            }
            db.sql(&format!(
                "delete from private.course_workspace_settings where run_id={};
            insert into private.course_workspace_settings(run_id,contact_id,version) values({},{},3);",
                q(&runs[0]),
                q(&spare),
                q(&source),
            ))
            .await?;
            expect_code(transfer(&initial, Some(&replacement), &manager).await, "40001");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_workspace_settings where contact_id={}",
                    q(&source)
                ))
                .await?,
                "61"
            );

            let fresh = plan(&db, "organisation_contact", &source, &manager).await?;
            assert_eq!(
                transfer(&fresh, Some(&replacement), &manager).await?,
                json!({ "course_count": 61, "company_default_count": 1 })
            );
            expect_code(transfer(&fresh, Some(&replacement), &manager).await, "22023");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_workspace_settings where contact_id={} and version=4",
                    q(&replacement)
                ))
                .await?,
                "61"
            );
            assert_eq!(
                db.sql(&format!(
                    "select contact_id from private.company_dispatch_settings where organisation_id={}",
                    q(&company)
                ))
                .await?,
                replacement
            );
            assert_eq!(
                db.sql(&format!(
                    "select contact_id from private.company_dispatch_settings where organisation_id={}",
                    q(&foreign_company)
                ))
                .await?,
                foreign
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where resource_id={} and action='organisation.contact.reassigned'",
                    q(&source)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.organisation_contacts where id={}",
                    q(&source)
                ))
                .await?,
                "1"
            );

            let removable = plan(&db, "organisation_contact", &source, &manager).await?;
            assert_eq!(removable["can_confirm"], true);
            let operation = confirm(&db, &removable, &manager, &random_uuid()).await?;
            let execution = permit(&db, &operation, &manager).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.organisation_contacts where id={}",
                    q(&source)
                ))
                .await?,
                "0"
            );
            let clear = plan(&db, "organisation_contact", &replacement, &manager).await?;
            assert_eq!(clear["contact_reassignment"]["replacements"], json!([]));
            assert_eq!(
                transfer(&clear, None, &manager).await?,
                json!({ "course_count": 61, "company_default_count": 1 })
            );
            let run_in_list = runs
                .iter()
                .chain(std::iter::once(&spare))
                .map(|id| q(id))
                .collect::<Vec<_>>()
                .join(",");
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_workspace_settings where contact_id is null and version=5 and run_id in ({run_in_list})"
                ))
                .await?,
                "61"
            );
            assert_eq!(
                db.sql(&format!(
                    "select contact_id is null from private.company_dispatch_settings where organisation_id={}",
                    q(&company)
                ))
                .await?,
                "t"
            );
            assert_eq!(
                plan(&db, "organisation_contact", &replacement, &manager).await?["can_confirm"],
                true
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_runs where organisation_id={}",
                    q(&company)
                ))
                .await?,
                "62"
            );

            checks += 1;
            println!(
                "PASS A reviewed contact can transfer all 61 course links and the company default before deletion"
            );
        }

        // Group 5
        {
            let template = random_uuid();
            let run = random_uuid();
            let sibling = random_uuid();
            let session = random_uuid();
            let sibling_session = random_uuid();
            db.sql(&format!(
                "insert into public.course_templates(id,title) values({},'Fictional deletion template');
          insert into public.course_runs(id,template_id) values({},{}),({},{});
          insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values
            ({},{},'2044-01-05 09:00+00','2044-01-05 10:00+00'),
            ({},{},'2044-01-06 09:00+00','2044-01-06 10:00+00');",
                q(&template),
                q(&run),
                q(&template),
                q(&sibling),
                q(&template),
                q(&session),
                q(&run),
                q(&sibling_session),
                q(&sibling),
            ))
            .await?;
            assert!(has_string(
                &call(&db, &manager, "deletion_access", "", "aal1").await?["kinds"],
                "course_run"
            ));
            expect_code(plan(&db, "course_run", &run, &owner).await, "42501");
            let stale = plan(&db, "course_run", &run, &manager).await?;
            db.sql(&format!(
                "update public.course_sessions set ends_at='2044-01-05 11:00+00' where id={}",
                q(&session)
            ))
            .await?;
            expect_code(
                confirm(&db, &stale, &manager, &random_uuid()).await,
                "40001",
            );
            let previews = call(
                &db,
                &manager,
                "preview_course_deletions",
                &format!("array[{},{}]::uuid[]", q(&run), q(&sibling)),
                "aal1",
            )
            .await?;
            let preview = &previews[0];
            let second_preview = &previews[1];
            assert_eq!(second_preview["id"], sibling);
            expect_code(
                call(
                    &db,
                    &manager,
                    "preview_course_deletions",
                    &format!("array[{},{}]::uuid[]", q(&run), q(&run)),
                    "aal1",
                )
                .await,
                "22023",
            );
            assert_eq!(preview["can_confirm"], true);
            assert_eq!(preview["counts"]["public.course_sessions"], 1);
            let date_selector = db
                .sql(&format!(
                    "
          select item->>'predicate' from private.deletion_plans p,
          lateral jsonb_array_elements(p.snapshot->'scope') item
          where p.id={} and item->>'table'='public.course_sessions'
        ",
                    q(str_field(preview, "plan_id"))
                ))
                .await?;
            // The frozen date list must use the UUID primary key index and include
            // the reviewed session only, even when both runs use the same template.
            assert_eq!(date_selector, format!("x.id = any(array[{}]::uuid[])", q(&session)));
            let operation = confirm(&db, preview, &manager, &random_uuid()).await?;
            expect_code(
                db.sql(&format!(
                    "insert into private.course_attendance_evidence(
          session_id,version_id,attached_by,source
        ) values({},{},{},'academy_scan')",
                    q(&session),
                    q(&random_uuid()),
                    q(&admin),
                ))
                .await,
                "55000",
            );
            db.sql(&format!(
                "delete from public.user_roles where user_id={} and role='management'",
                q(&manager)
            ))
            .await?;
            expect_code(permit(&db, &operation, &manager).await, "42501");
            db.sql(&format!(
                "insert into public.user_roles(user_id,role) values({},'management')",
                q(&manager)
            ))
            .await?;
            let execution = permit(&db, &operation, &manager).await?;
            expect_code(
                call(
                    &db,
                    &manager,
                    "_deletion_work_or_finish_course",
                    &key(&operation, &execution),
                    "aal1",
                )
                .await,
                "42501",
            );
            assert_eq!(
                worker(
                    &db,
                    "work_or_finish_course",
                    &key(&operation, &execution)
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_plans where target_id={}",
                    q(&run)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select scope from private.deletion_operations where id={}",
                    q(str_field(&operation, "operation_id"))
                ))
                .await?,
                "[]"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_runs where id={}",
                    q(&run)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_sessions where id={}",
                    q(&session)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_sessions where id={}",
                    q(&sibling_session)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_templates where id={}",
                    q(&template)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS Course management can delete an unused draft with dates without touching its template or another run"
            );
        }

        // Group 6
        {
            let company = random_uuid();
            let template = random_uuid();
            let draft = random_uuid();
            let sibling_draft = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional course creation company');
            insert into public.course_templates(id,title,owner_organisation_id)
            values({},'Fictional shared course creation template',{});",
                q(&company),
                q(&template),
                q(&company),
            ))
            .await?;

            let create_course = |id: &str, day: &str| {
                let db = db.clone();
                let manager = manager.clone();
                let template = template.clone();
                let company = company.clone();
                let id = id.to_owned();
                let day = day.to_owned();
                async move {
                    let draft_data = json!({
                        "run": {
                            "template_id": template,
                            "organisation_id": company,
                            "time_zone": "Europe/Berlin",
                            "delivery_type": "online",
                            "venue": "",
                            "sessions": [{
                                "starts_at": format!("2044-02-{day}T09:00:00+01:00"),
                                "ends_at": format!("2044-02-{day}T12:00:00+01:00"),
                            }],
                        },
                        "content": {},
                    });
                    let saved = call(
                        &db,
                        &manager,
                        "course_creator_draft_action",
                        &format!(
                            "{},{},{},{}::jsonb",
                            q("save"),
                            q(&id),
                            0,
                            q(&draft_data.to_string())
                        ),
                        "aal1",
                    )
                    .await?;
                    let mut created_data = draft_data;
                    created_data["next_action"] = json!("offer");
                    let rev = saved["revision"].as_i64().expect("revision");
                    let created = call(
                        &db,
                        &manager,
                        "course_creator_draft_action",
                        &format!(
                            "{},{},{},{}::jsonb",
                            q("create_course"),
                            q(&id),
                            rev,
                            q(&created_data.to_string())
                        ),
                        "aal1",
                    )
                    .await?;
                    assert_eq!(created["state"], "created");
                    Ok::<String, QaError>(str_field(&created, "course_run_id").to_owned())
                }
            };

            let run = create_course(&draft, "09").await?;
            let sibling_run = create_course(&sibling_draft, "10").await?;
            struct Root {
                run: String,
                draft: String,
                job: String,
                offer_draft: String,
            }
            let roots = [
                Root {
                    run: run.clone(),
                    draft: draft.clone(),
                    job: random_uuid(),
                    offer_draft: random_uuid(),
                },
                Root {
                    run: sibling_run.clone(),
                    draft: sibling_draft.clone(),
                    job: random_uuid(),
                    offer_draft: random_uuid(),
                },
            ];
            for item in &roots {
                let course = q(&item.run);
                let job = q(&item.job);
                let offer_draft = q(&item.offer_draft);
                db.sql(&format!(
                    "insert into private.training_course_delivery(course_run_id,defaults) values({course},'{{}}');
                insert into private.training_session_delivery(course_session_id,config)
                    select id,'{{}}'::jsonb from public.course_sessions where course_run_id={course};
                insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
                    values({job},{course},'Fictional linked draft','Fictional company','online','draft',50,50,'EUR','fixed_total','Fictional terms');
                insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
                    select {job},id,starts_at,ends_at from public.course_sessions where course_run_id={course};
                insert into private.training_offer_creator_drafts(id,owner_id,course_run_id,job_id,state,payload)
                    values({offer_draft},{},{course},{job},'created','{{}}');
                insert into private.job_publication_plans(job_id,job_version,state,audience,opens_at,selection_ends_at,worker_request_id)
                    values({job},1,'scheduled','selected','2044-01-04 09:00+00','2044-01-04 10:00+00',{});
                insert into private.job_publication_invitees(job_id,lecturer_id) values({job},{});",
                    q(&manager),
                    q(&random_uuid()),
                    q(&owner),
                ))
                .await?;
            }
            let dependencies = |item: &Root| -> Vec<(&'static str, String)> {
                vec![
                    ("public.course_runs", format!("id={}", q(&item.run))),
                    (
                        "private.course_creator_drafts",
                        format!("id={}", q(&item.draft)),
                    ),
                    (
                        "public.course_sessions",
                        format!("course_run_id={}", q(&item.run)),
                    ),
                    (
                        "private.training_course_delivery",
                        format!("course_run_id={}", q(&item.run)),
                    ),
                    ("public.jobs", format!("id={}", q(&item.job))),
                    ("public.job_sessions", format!("job_id={}", q(&item.job))),
                    (
                        "private.training_offer_creator_drafts",
                        format!("id={}", q(&item.offer_draft)),
                    ),
                    (
                        "private.job_publication_plans",
                        format!("job_id={}", q(&item.job)),
                    ),
                    (
                        "private.job_publication_invitees",
                        format!("job_id={}", q(&item.job)),
                    ),
                ]
            };
            let target_session = db
                .sql(&format!(
                    "select id from public.course_sessions where course_run_id={}",
                    q(&run)
                ))
                .await?;
            let sibling_session = db
                .sql(&format!(
                    "select id from public.course_sessions where course_run_id={}",
                    q(&sibling_run)
                ))
                .await?;
            let preview = plan(&db, "course_run", &run, &manager).await?;
            assert_eq!(preview["can_confirm"], true, "{}", preview["blockers"]);
            for (relation, _) in dependencies(&roots[0]) {
                assert_eq!(preview["counts"][relation], 1, "{relation}");
            }
            assert_eq!(
                preview["counts"]["private.training_session_delivery"], 1,
                "private.training_session_delivery"
            );
            let operation = confirm(&db, &preview, &manager, &random_uuid()).await?;
            expect_code(
                db.sql(&format!(
                    "update private.course_creator_drafts set revision=revision+1 where id={}",
                    q(&draft)
                ))
                .await,
                "55000",
            );
            let execution = permit(&db, &operation, &manager).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            for (index, expected, session) in [
                (0_usize, "0", &target_session),
                (1_usize, "1", &sibling_session),
            ] {
                let mut rows = dependencies(&roots[index]);
                rows.push((
                    "private.training_session_delivery",
                    format!("course_session_id={}", q(session)),
                ));
                for (relation, condition) in rows {
                    assert_eq!(
                        db.sql(&format!("select count(*) from {relation} where {condition}"))
                            .await?,
                        expected,
                        "{relation}"
                    );
                }
            }
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_templates where id={}",
                    q(&template)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.organisations where id={}",
                    q(&company)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.profiles where id={}",
                    q(&owner)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS DELETE cascades through course creation, delivery and linked offer records"
            );
        }

        // Group 7
        {
            let company = random_uuid();
            let contact = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let sibling = random_uuid();
            let retained_draft = random_uuid();
            let drafts: Vec<String> = (0..7).map(|_| random_uuid()).collect();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional shared course customer');
          insert into public.organisation_contacts(id,organisation_id,name,email)
            values({},{},'Fictional course contact','course-contact@example.invalid');
          insert into public.course_templates(id,title,owner_organisation_id)
            values({},'Fictional cloud course template',{});
          insert into public.course_runs(id,template_id,organisation_id) values
            ({},{},{}),({},{},{});
          insert into public.course_sessions(course_run_id,starts_at,ends_at)
            select {},'2044-03-01 09:00+00'::timestamptz + n * interval '1 day',
              '2044-03-01 12:00+00'::timestamptz + n * interval '1 day' from generate_series(0,8) n;
          insert into public.course_sessions(course_run_id,starts_at,ends_at)
            values({},'2044-04-01 09:00+00','2044-04-01 12:00+00');
          insert into private.course_workspace_settings(run_id,contact_id) values
            ({},{}),({},{});
          insert into private.company_dispatch_settings(organisation_id,contact_id) values({},{});",
                q(&company),
                q(&contact),
                q(&company),
                q(&template),
                q(&company),
                q(&run),
                q(&template),
                q(&company),
                q(&sibling),
                q(&template),
                q(&company),
                q(&run),
                q(&sibling),
                q(&run),
                q(&contact),
                q(&sibling),
                q(&contact),
                q(&company),
                q(&contact),
            ))
            .await?;

            // Autosaves belong to the exact course even before an offer exists.
            let mut run_rev = Value::Null;
            let mut sibling_rev = Value::Null;
            for course in [&run, &sibling] {
                let source =
                    call(&db, &manager, "course_run_job_defaults", &q(course), "aal1").await?;
                let sessions_len = source["sessions"]
                    .as_array()
                    .expect("sessions array")
                    .len();
                assert_eq!(sessions_len, if course == &run { 9 } else { 1 });
                if course == &run {
                    run_rev = source["source_revision"].clone();
                } else {
                    sibling_rev = source["source_revision"].clone();
                }
            }
            let save = |who: &str, course: &str, draft_id: &str, revision: i64, title: &str| {
                let db = db.clone();
                let source_revision = if course == run {
                    run_rev.clone()
                } else {
                    sibling_rev.clone()
                };
                let payload = json!({
                    "values": { "title": title },
                    "source_revision": source_revision,
                })
                .to_string();
                let who = who.to_owned();
                let course = course.to_owned();
                let draft_id = draft_id.to_owned();
                async move {
                    call(
                        &db,
                        &who,
                        "training_offer_creator_draft_action",
                        &format!(
                            "{},{},{revision},'save',{}::jsonb",
                            q(&course),
                            q(&draft_id),
                            q(&payload)
                        ),
                        "aal1",
                    )
                    .await
                }
            };
            for (index, draft_id) in drafts.iter().enumerate() {
                let who = if index == 0 { &admin } else { &manager };
                let result = save(
                    who,
                    &run,
                    draft_id,
                    0,
                    &format!("Fictional autosave {}", index + 1),
                )
                .await?;
                assert_eq!(result["state"], "editing");
                assert_eq!(result["job_id"], Value::Null);
            }
            save(
                &manager,
                &sibling,
                &retained_draft,
                0,
                "Fictional retained draft",
            )
            .await?;

            let stale = plan(&db, "course_run", &run, &manager).await?;
            save(&manager, &run, &drafts[1], 1, "Fictional amended autosave").await?;
            expect_code(
                confirm(&db, &stale, &manager, &random_uuid()).await,
                "40001",
            );
            let preview = plan(&db, "course_run", &run, &manager).await?;
            assert_eq!(preview["blockers"], json!([]));
            assert_eq!(preview["can_confirm"], true);
            assert_eq!(preview["counts"]["public.course_runs"], 1);
            assert_eq!(preview["counts"]["public.course_sessions"], 9);
            assert_eq!(preview["counts"]["private.course_workspace_settings"], 1);
            assert_eq!(preview["counts"]["private.training_offer_creator_drafts"], 7);
            assert_eq!(
                preview["counts"]
                    .get("public.organisation_contacts")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                0
            );
            assert_eq!(
                preview["counts"]
                    .get("public.jobs")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                0
            );

            let operation = confirm(&db, &preview, &manager, &random_uuid()).await?;
            expect_code(
                save(&manager, &run, &random_uuid(), 0, "Fictional late autosave").await,
                "55000",
            );
            let execution = permit(&db, &operation, &manager).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_runs where id={}",
                    q(&run)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_sessions where course_run_id={}",
                    q(&run)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.training_offer_creator_drafts where course_run_id={}",
                    q(&run)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select contact_id from private.course_workspace_settings where run_id={}",
                    q(&sibling)
                ))
                .await?,
                contact
            );
            assert_eq!(
                db.sql(&format!(
                    "select contact_id from private.company_dispatch_settings where organisation_id={}",
                    q(&company)
                ))
                .await?,
                contact
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.organisation_contacts where id={}",
                    q(&contact)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_templates where id={}",
                    q(&template)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.training_offer_creator_drafts where id={}",
                    q(&retained_draft)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS Unused draft with nine dates, a contact link and seven autosaved offers is removable"
            );
        }

        // Group 8
        {
            let template = random_uuid();
            let run = random_uuid();
            let sibling = random_uuid();
            let file = reserve(Some(&other), None).await?;
            let file_version_id = str_field(&file, "version_id");
            db.sql(&format!(
                "insert into public.course_templates(id,title) values({},'Fictional exam template');
          insert into public.course_runs(id,template_id) values({},{}),({},{});
          insert into public.course_sessions(course_run_id,starts_at,ends_at)
            select {},'2044-06-01 09:00+00'::timestamptz + n * interval '1 day',
              '2044-06-01 13:00+00'::timestamptz + n * interval '1 day' from generate_series(0,8) n;
          insert into private.training_offer_creator_drafts(id,owner_id,course_run_id,payload)
            select gen_random_uuid(),{},{},'{{}}'::jsonb from generate_series(1,8);
          insert into private.course_exam_settings(run_id,required,updated_by)
            values({},true,{}),({},true,{});
          insert into private.course_exam_preparation(run_id,lecturer_id,exam_version)
            values({},{},0),({},{},0);
          insert into private.course_exam_documents(run_id,version_id,audience,created_by)
            values({},{},'exam_staff',{}),
                  ({},{},'exam_staff',{})",
                q(&template),
                q(&run),
                q(&template),
                q(&sibling),
                q(&template),
                q(&run),
                q(&manager),
                q(&run),
                q(&run),
                q(&manager),
                q(&sibling),
                q(&manager),
                q(&run),
                q(&owner),
                q(&sibling),
                q(&owner),
                q(&run),
                q(file_version_id),
                q(&manager),
                q(&sibling),
                q(file_version_id),
                q(&manager),
            ))
            .await?;
            let preview = plan(&db, "course_run", &run, &manager).await?;
            assert_eq!(preview["blockers"], json!([]));
            assert_eq!(preview["can_confirm"], true);
            assert_eq!(preview["counts"]["private.training_offer_creator_drafts"], 8);
            let exam_relations = [
                "private.course_exam_settings",
                "private.course_exam_preparation",
                "private.course_exam_documents",
            ];
            for relation in exam_relations {
                assert_eq!(preview["counts"][relation], 1, "{relation}");
            }
            let operation = confirm(&db, &preview, &manager, &random_uuid()).await?;
            expect_code(
                db.sql(&format!(
                    "update private.course_exam_settings set required=false where run_id={}",
                    q(&run)
                ))
                .await,
                "55000",
            );
            let execution = permit(&db, &operation, &manager).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            for relation in exam_relations {
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from {relation} where run_id={}",
                        q(&run)
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from {relation} where run_id={}",
                        q(&sibling)
                    ))
                    .await?,
                    "1"
                );
            }
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where id={}",
                    q(file_version_id)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS Deleting a draft includes its exam preparation and file links while preserving the original file and sibling course"
            );
        }

        // Group 9
        {
            let template = random_uuid();
            let run = random_uuid();
            let sibling = random_uuid();
            let link = random_uuid();
            let sibling_link = random_uuid();
            let file = reserve(Some(&other), None).await?;
            let file_version_id = str_field(&file, "version_id");
            let day_title = "Fictional imported course";
            let day_starts_at = "2044-07-14T09:00:00Z";
            let day_ends_at = "2044-07-14T13:00:00Z";
            let day_json = json!([{
                "uid": random_uuid(),
                "title": day_title,
                "time_zone": "UTC",
                "starts_at": day_starts_at,
                "ends_at": day_ends_at,
            }])
            .to_string();
            assert_eq!(
                call(
                    &db,
                    &owner,
                    "import_my_calendar",
                    &format!("{}::jsonb", q(&day_json)),
                    "aal1"
                )
                .await?["created"],
                1
            );
            db.sql(&format!(
                "insert into public.course_templates(id,title) values({},{});
          insert into public.course_runs(id,template_id) values({},{}),({},{});
          insert into public.course_sessions(course_run_id,starts_at,ends_at)
            values({},{},{});
          insert into private.course_access_preparation(course_run_id,lecturer_id,access_key)
            values({},{},'fictional'),({},{},'other');
          insert into private.course_teaching_outlines(course_run_id,lecturer_id,version_id,revision)
            values({},{},{},1),({},{},{},1);
          insert into private.course_resources(id,run_id,version_id,audience,category,created_by)
            values({},{},{},'staff','material',{}),
                  ({},{},{},'all','material',{});
          insert into private.course_material_metadata_revisions(resource_id,revision,content,changed_by)
            values({},1,'{{\"title\":\"Course A\"}}',{}),({},1,'{{\"title\":\"Course B\"}}',{});
          insert into private.course_resource_acknowledgements(resource_id,user_id) values({},{});",
                q(&template),
                q(day_title),
                q(&run),
                q(&template),
                q(&sibling),
                q(&template),
                q(&run),
                q(day_starts_at),
                q(day_ends_at),
                q(&run),
                q(&owner),
                q(&sibling),
                q(&owner),
                q(&run),
                q(&other),
                q(file_version_id),
                q(&sibling),
                q(&other),
                q(file_version_id),
                q(&link),
                q(&run),
                q(file_version_id),
                q(&other),
                q(&sibling_link),
                q(&sibling),
                q(file_version_id),
                q(&other),
                q(&link),
                q(&other),
                q(&sibling_link),
                q(&other),
                q(&sibling_link),
                q(&owner),
            ))
            .await?;
            let protected_course = plan(&db, "course_run", &sibling, &manager).await?;
            assert_eq!(protected_course["can_confirm"], false);
            assert!(has_blocker_kind(
                &protected_course,
                "private.course_resource_acknowledgements"
            ));
            expect_code(
                confirm(&db, &protected_course, &manager, &random_uuid()).await,
                "23503",
            );
            let preview = plan(&db, "course_run", &run, &manager).await?;
            assert_eq!(preview["blockers"], json!([]));
            for relation in [
                "private.course_resources",
                "private.course_material_metadata_revisions",
                "private.course_teaching_outlines",
                "private.course_access_preparation",
            ] {
                assert_eq!(preview["counts"][relation], 1, "{relation}");
            }
            let operation = confirm(&db, &preview, &manager, &random_uuid()).await?;
            expect_code(
                db.sql(&format!(
                    "insert into private.course_resource_acknowledgements(resource_id,user_id)
            values({},{})",
                    q(&link),
                    q(&owner),
                ))
                .await,
                "55000",
            );
            expect_code(
                db.sql(&format!(
                    "insert into private.course_material_metadata_revisions(resource_id,revision,content)
            values({},2,'{{}}')",
                    q(&link),
                ))
                .await,
                "55000",
            );
            let execution = permit(&db, &operation, &manager).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_resources where id={}",
                    q(&link)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_material_metadata_revisions where resource_id={}",
                    q(&link)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_resource_acknowledgements where resource_id={}",
                    q(&sibling_link)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select version_id from private.course_teaching_outlines where course_run_id={}",
                    q(&sibling)
                ))
                .await?,
                file_version_id
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where id={}",
                    q(file_version_id)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.personal_events where user_id={} and title={} and import_key is not null",
                    q(&owner),
                    q(day_title),
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS Unused material and teaching outline links leave with their course while source files, private calendar events and student receipts are retained"
            );
        }

        // Group 10
        {
            let client = random_uuid();
            let company = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let sibling = random_uuid();
            let client_link = random_uuid();
            let hidden_link = random_uuid();
            let staff_link = random_uuid();
            let sibling_link = random_uuid();
            db.sql(&format!(
                "
          insert into auth.users(id,email) values ({},'material-company@example.invalid');
          insert into public.user_roles(user_id,role) values ({},'client');
          insert into public.organisations(id,name) values ({},'Fictional material company');
          insert into public.client_organisation_memberships(user_id,organisation_id) values ({},{});
          insert into public.course_templates(id,title) values ({},'Fictional material course');
          insert into public.course_runs(id,template_id,organisation_id)
          values ({},{},{}),({},{},{});
        ",
                q(&client),
                q(&client),
                q(&company),
                q(&client),
                q(&company),
                q(&template),
                q(&run),
                q(&template),
                q(&company),
                q(&sibling),
                q(&template),
                q(&company),
            ))
            .await?;

            let clean_material = |uploader: &str, name: &str| {
                let db = db.clone();
                let uploader = uploader.to_owned();
                let name = name.to_owned();
                async move {
                    let file = random_uuid();
                    let version = random_uuid();
                    let request = random_uuid();
                    let obj_path = format!("{uploader}/{file}/{version}");
                    let sha = "a".repeat(64);
                    db.sql(&format!(
                        "
              insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
              values ({},{},{},'personal','material',{},'text/plain',3,'clean',{});
              insert into public.document_versions
                (id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
              values ({},{},{},{},1,
                {},{},'text/plain',3,'clean',{});
              update public.documents set current_version_id={} where id={};
            ",
                        q(&file),
                        q(&uploader),
                        q(&uploader),
                        q(&name),
                        q(&request),
                        q(&version),
                        q(&file),
                        q(&uploader),
                        q(&request),
                        q(&obj_path),
                        q(&name),
                        q(&sha),
                        q(&version),
                        q(&file),
                    ))
                    .await?;
                    Ok::<(String, String), QaError>((file, version))
                }
            };
            let (customer_file, customer_version) =
                clean_material(&client, "Fictional company material.txt").await?;
            let (_, staff_version) =
                clean_material(&admin, "Fictional staff material.txt").await?;
            db.sql(&format!(
                "
          insert into private.course_resources(id,run_id,version_id,audience,category,created_by,ownership_kind)
          values ({},{},{},'client','material',{},'company'),
            ({},{},{},'participants','material',{},'company'),
            ({},{},{},'staff','material',{},'staff'),
            ({},{},{},'staff','material',{},'staff');
        ",
                q(&client_link),
                q(&run),
                q(&customer_version),
                q(&client),
                q(&hidden_link),
                q(&run),
                q(&customer_version),
                q(&client),
                q(&staff_link),
                q(&run),
                q(&staff_version),
                q(&admin),
                q(&sibling_link),
                q(&sibling),
                q(&staff_version),
                q(&admin),
            ))
            .await?;

            let customer_workspace = || {
                let db = db.clone();
                let client = client.clone();
                let args = q(&run);
                async move { call(&db, &client, "course_workspace", &args, "aal1").await }
            };
            let access = |who: &str, resource: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let args = format!("'resource',{}", q(resource));
                async move { call(&db, &who, "course_document_access", &args, "aal1").await }
            };
            let reuse_targets = |resource: &str| {
                let db = db.clone();
                let admin = admin.clone();
                let args = format!("{},''", q(resource));
                async move { call(&db, &admin, "course_material_reuse_targets", &args, "aal1").await }
            };
            assert_eq!(access(&client, &client_link).await?["id"], customer_version);
            let ws = customer_workspace().await?;
            let hidden_entry = ws["resources"]
                .as_array()
                .expect("resources array")
                .iter()
                .find(|r| r["id"].as_str() == Some(&hidden_link))
                .expect("hiddenLink present");
            assert_eq!(hidden_entry["version_id"], Value::Null);
            assert!(
                reuse_targets(&sibling_link)
                    .await?
                    .as_array()
                    .expect("reuseTargets array")
                    .iter()
                    .any(|r| r["id"].as_str() == Some(&run))
            );
            assert!(
                reuse_targets(&staff_link)
                    .await?
                    .as_array()
                    .expect("reuseTargets array")
                    .iter()
                    .any(|r| r["id"].as_str() == Some(&sibling))
            );

            let preview = plan(&db, "course_run", &run, &admin).await?;
            assert_eq!(preview["can_confirm"], true);
            let operation = confirm(&db, &preview, &admin, &random_uuid()).await?;
            assert_eq!(operation["status"], "pending");
            assert_eq!(customer_workspace().await?["resources"], json!([]));
            expect_code(access(&client, &client_link).await, "42501");
            expect_code(reuse_targets(&staff_link).await, "42501");
            assert!(
                !reuse_targets(&sibling_link)
                    .await?
                    .as_array()
                    .expect("reuseTargets array")
                    .iter()
                    .any(|r| r["id"].as_str() == Some(&run))
            );
            expect_code(
                call(
                    &db,
                    &admin,
                    "reuse_course_material",
                    &format!("{},{},false", q(&sibling_link), q(&run)),
                    "aal1",
                )
                .await,
                "42501",
            );
            assert_eq!(access(&admin, &sibling_link).await?["id"], staff_version);
            assert_eq!(
                db.actor(
                    &client,
                    &format!(
                        "select current_version_id from public.documents where id={}",
                        q(&customer_file)
                    )
                )
                .await?,
                customer_version
            );
            let execution = permit(&db, &operation, &admin).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );

            checks += 1;
            println!(
                "PASS Confirmed course deletion fences exact material links before workers remove them"
            );
        }

        // Group 11
        {
            let template = random_uuid();
            let unused = random_uuid();
            let sibling = random_uuid();
            let reviewed = random_uuid();
            let released = random_uuid();
            let excused = random_uuid();
            let policy = |run: &str, version: i64| {
                format!(
                    "insert into private.course_weighted_policies
          (run_id,version,threshold,missing_required,separate_reviewer,items,created_by)
          values({},{version},60,'block',false,'[{{\"key\":\"quiz\",\"weight\":100,\"treatment\":\"required\"}}]',{})",
                    q(run),
                    q(&admin),
                )
            };
            let review = |run: &str| {
                format!(
                    "insert into private.course_weighted_reviews
          (run_id,user_id,revision,policy_version,prior_release,fingerprint,snapshot,reason,reviewed_by)
          values({},{},1,1,0,repeat('a',64),'{{\"percent\":80,\"passed\":true}}','Fictional review',{})",
                    q(run),
                    q(&owner),
                    q(&admin),
                )
            };
            let all_policies = [&unused, &sibling, &reviewed, &released, &excused]
                .iter()
                .map(|r| policy(r, 1))
                .collect::<Vec<_>>()
                .join(";");
            db.sql(&format!(
                "insert into public.course_templates(id,title) values({},'Fictional weighted grading template');
          insert into public.course_runs(id,template_id) values
            ({},{}),({},{}),({},{}),
            ({},{}),({},{});
          {all_policies};
          insert into public.course_enrolments(course_run_id,user_id,enrolled_by) values
            ({},{},{}),({},{},{}),({},{},{});
          {};
          {};
          insert into private.course_weighted_releases(run_id,user_id,revision,review_revision,released_by)
            values({},{},1,1,{});
          insert into private.course_weighted_exemptions(run_id,user_id,policy_version,item_key,revision,excused,reason,created_by)
            values({},{},1,'quiz',1,true,'Fictional exemption',{});",
                q(&template),
                q(&unused),
                q(&template),
                q(&sibling),
                q(&template),
                q(&reviewed),
                q(&template),
                q(&released),
                q(&template),
                q(&excused),
                q(&template),
                q(&reviewed),
                q(&owner),
                q(&admin),
                q(&released),
                q(&owner),
                q(&admin),
                q(&excused),
                q(&owner),
                q(&admin),
                review(&reviewed),
                review(&released),
                q(&released),
                q(&owner),
                q(&admin),
                q(&excused),
                q(&owner),
                q(&admin),
            ))
            .await?;

            for run in [&reviewed, &released, &excused] {
                let protected_plan = plan(&db, "course_run", run, &manager).await?;
                assert_eq!(protected_plan["can_confirm"], false);
                assert!(has_blocker_kind(
                    &protected_plan,
                    "private.course_weighted_policies"
                ));
                expect_code(
                    confirm(&db, &protected_plan, &manager, &random_uuid()).await,
                    "23503",
                );
            }
            expect_code(
                db.sql(&format!(
                    "delete from private.course_weighted_policies where run_id={}",
                    q(&unused)
                ))
                .await,
                "42501",
            );
            expect_code(
                db.sql(&format!(
                    "update private.course_weighted_policies set threshold=61 where run_id={}",
                    q(&unused)
                ))
                .await,
                "42501",
            );
            let stale = plan(&db, "course_run", &unused, &manager).await?;
            assert_eq!(stale["can_confirm"], true);
            assert_eq!(stale["counts"]["private.course_weighted_policies"], 1);
            db.sql(&format!("{};", policy(&unused, 2))).await?;
            expect_code(
                confirm(&db, &stale, &manager, &random_uuid()).await,
                "40001",
            );
            let reviewed_plan = plan(&db, "course_run", &unused, &manager).await?;
            assert_eq!(
                reviewed_plan["counts"]["private.course_weighted_policies"],
                2
            );
            let operation = confirm(&db, &reviewed_plan, &manager, &random_uuid()).await?;
            expect_code(db.sql(&format!("{};", policy(&unused, 3))).await, "55000");
            expect_code(db.sql(&format!("{};", review(&unused))).await, "55000");
            let execution = permit(&db, &operation, &manager).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_runs where id={}",
                    q(&unused)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_weighted_policies where run_id={}",
                    q(&unused)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_weighted_policies where run_id in ({},{},{},{})",
                    q(&sibling),
                    q(&reviewed),
                    q(&released),
                    q(&excused),
                ))
                .await?,
                "4"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_weighted_reviews where run_id in ({},{})",
                    q(&reviewed),
                    q(&released),
                ))
                .await?,
                "2"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_weighted_releases where run_id={}",
                    q(&released)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_weighted_exemptions where run_id={}",
                    q(&excused)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS Approved course deletion includes unused weighted grading policies and preserves used evidence"
            );
        }

        // Group 12
        {
            let template = random_uuid();
            let published = random_uuid();
            let linked = random_uuid();
            let attended = random_uuid();
            let session = random_uuid();
            let linked_session = random_uuid();
            let jobs = [random_uuid(), random_uuid()];
            let jobs_sql = jobs
                .iter()
                .map(|job| {
                    format!(
                        "({},{},'Fictional offer','Fictional organisation','online','published',50,50,'EUR','fixed_total','Fictional terms')",
                        q(job),
                        q(&linked),
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into public.course_templates(id,title) values({},'Fictional protected template');
          insert into public.course_runs(id,template_id,published) values
            ({},{},true),({},{},false),({},{},false);
          insert into public.course_sessions(course_run_id,starts_at,ends_at)
            values ({},'2044-01-05 09:00+00','2044-01-05 10:00+00');
          insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
            values ({},{},'2044-01-05 09:00+00','2044-01-05 10:00+00'),
                   ({},{},'2044-01-05 09:00+00','2044-01-05 10:00+00');
          insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
            values {jobs_sql};
          insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at)
            select id,{},'2044-01-05 09:00+00','2044-01-05 10:00+00' from public.jobs where course_run_id={};
          insert into private.course_attendance(session_id,user_id,state) values({},{},'attended');",
                q(&template),
                q(&published),
                q(&template),
                q(&linked),
                q(&template),
                q(&attended),
                q(&template),
                q(&published),
                q(&session),
                q(&attended),
                q(&linked_session),
                q(&linked),
                q(&linked_session),
                q(&linked),
                q(&session),
                q(&owner),
            ))
            .await?;
            let hidden = plan(&db, "course_run", &attended, &manager).await?;
            assert_eq!(hidden["can_confirm"], false);
            assert!(has_blocker_kind(&hidden, "private.course_attendance"));
            expect_code(
                confirm(&db, &hidden, &manager, &random_uuid()).await,
                "23503",
            );
            for run in [&published, &linked] {
                let preview = plan(&db, "course_run", run, &manager).await?;
                assert_eq!(preview["can_confirm"], true);
                assert_eq!(preview["counts"]["public.course_sessions"], 1);
                if run == &linked {
                    assert_eq!(preview["counts"]["public.jobs"], 2);
                    assert_eq!(preview["counts"]["public.job_sessions"], 2);
                }
                let op = confirm(&db, &preview, &manager, &random_uuid()).await?;
                let execution = permit(&db, &op, &manager).await?;
                worker(&db, "apply", &key(&op, &execution)).await?;
                assert_eq!(
                    worker(
                        &db,
                        "complete",
                        &format!("{},true,true", key(&op, &execution))
                    )
                    .await?["status"],
                    "completed"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.course_runs where id={}",
                        q(run)
                    ))
                    .await?,
                    "0"
                );
            }
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where course_run_id={}",
                    q(&linked)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_sessions where id={}",
                    q(&session)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_templates where id={}",
                    q(&template)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS One confirmation deletes unused course dates and linked offers while retaining attended records"
            );
        }

        // Group 13
        {
            let company = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let sibling = random_uuid();
            let job = random_uuid();
            let claim = random_uuid();
            let room = random_uuid();
            let other_room = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional dispatch customer');
          insert into public.course_templates(id,title) values({},'Fictional shared template');
          insert into public.course_runs(id,template_id,organisation_id,published) values
            ({},{},{},true),({},{},{},true);
          insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
            values({},{},'Fictional accepted offer','Fictional dispatch customer','online','filled',50,50,'EUR','fixed_total','Fictional terms');
          insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
            values({},{},{},{},50,50,'EUR','fixed_total','Fictional terms',1);
          insert into public.chat_rooms(id,job_id,owner_id) values({},{},{});
          insert into public.chat_rooms(id,kind,course_run_id) values({},'participant_course',{});
          insert into public.chat_members(room_id,user_id) values({},{});
          insert into public.messages(room_id,sender_id,client_id,request_hash,body)
            values({},{},{},'fictional-hash','Fictional course message');
          insert into private.job_dispatch(job_id,organisation_id) values({},{});",
                q(&company),
                q(&template),
                q(&run),
                q(&template),
                q(&company),
                q(&sibling),
                q(&template),
                q(&company),
                q(&job),
                q(&run),
                q(&claim),
                q(&job),
                q(&owner),
                q(&random_uuid()),
                q(&room),
                q(&job),
                q(&owner),
                q(&other_room),
                q(&sibling),
                q(&room),
                q(&owner),
                q(&room),
                q(&owner),
                q(&random_uuid()),
                q(&job),
                q(&company),
            ))
            .await?;
            let preview = plan(&db, "course_run", &run, &manager).await?;
            assert_eq!(preview["can_confirm"], true, "{}", preview["blockers"]);
            for relation in [
                "public.jobs",
                "public.job_claims",
                "public.chat_rooms",
                "public.messages",
                "private.job_dispatch",
            ] {
                assert_eq!(preview["counts"][relation], 1, "{relation}");
            }
            let operation = confirm(&db, &preview, &manager, &random_uuid()).await?;
            let execution = permit(&db, &operation, &manager).await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_runs where id={}",
                    q(&run)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_claims where id={}",
                    q(&claim)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_rooms where id={}",
                    q(&room)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_rooms where id={}",
                    q(&other_room)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.course_templates where id={}",
                    q(&template)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS A reviewed course cascade includes its accepted assignment, dedicated rooms and dispatch"
            );
        }

        // Group 14
        {
            let job = random_uuid();
            db.sql(&format!(
                "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},'Fictional briefing job','Fictional organisation','online','archived',50,50,'EUR','fixed_total','Fictional terms');
      insert into private.job_briefings(job_id,version,contact_name) values({},1,'Fictional contact');
      insert into private.job_briefing_requests(actor_id,request_id,job_id,expected_version,request_payload,saved_version) values({},{},{},0,'{{}}'::jsonb,1);",
                q(&job),
                q(&job),
                q(&admin),
                q(&random_uuid()),
                q(&job),
            ))
            .await?;
            let preview = plan(&db, "job", &job, &admin).await?;
            assert_eq!(preview["can_confirm"], true);
            assert_eq!(preview["counts"]["private.job_briefings"], 1);
            assert_eq!(preview["counts"]["private.job_briefing_requests"], 1);
            let op = confirm(&db, &preview, &admin, &random_uuid()).await?;
            let execution = permit(&db, &op, &admin).await?;
            worker(&db, "apply", &key(&op, &execution)).await?;
            worker(
                &db,
                "complete",
                &format!("{},true,true", key(&op, &execution)),
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.job_briefings where job_id={}",
                    q(&job)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.job_briefing_requests where job_id={}",
                    q(&job)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.jobs where id={}",
                    q(&job)
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!("PASS A reviewed job purge includes its briefing and request records");
        }

        // Group 15
        {
            let company = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let course_date = random_uuid();
            let job = random_uuid();
            let sibling = random_uuid();
            let claim = random_uuid();
            let allocation = random_uuid();
            let room = random_uuid();
            let participant_room = random_uuid();
            let message = random_uuid();
            let comment = random_uuid();
            let request = random_uuid();
            let job_file = random_uuid();
            let room_file = random_uuid();
            let job_version = random_uuid();
            let room_version = random_uuid();
            let withdrawal = random_uuid();
            let substitution = random_uuid();
            let replacement = random_uuid();
            let replacement_request = random_uuid();
            let paths = [
                format!("fictional/job/{job_version}"),
                format!("fictional/room/{room_version}"),
            ];
            let notices = [
                (random_uuid(), "claim_confirmed", claim.clone()),
                (random_uuid(), "chat_message", message.clone()),
                (random_uuid(), "session_reminder", allocation.clone()),
                (random_uuid(), "course_offer_published", job.clone()),
                (
                    random_uuid(),
                    "assignment_withdrawal_requested",
                    withdrawal.clone(),
                ),
                (random_uuid(), "substitution_proposed", substitution.clone()),
                (random_uuid(), "replacement_available", replacement.clone()),
            ];
            let notice_ids = notices
                .iter()
                .map(|(id, _, _)| q(id))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional standalone job customer');
              insert into public.course_templates(id,title) values({},'Fictional standalone job template');
              insert into public.course_runs(id,template_id,organisation_id,published) values({},{},{},true);
              insert into public.course_sessions(id,course_run_id,starts_at,ends_at)
                values({},{},'2045-02-05 09:00+00','2045-02-05 10:00+00');
              insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
                values({},{},'Fictional accepted job','Fictional company','online','filled',50,50,'EUR','fixed_total','Fictional terms'),
                  ({},{},'Fictional sibling job','Fictional company','online','draft',50,50,'EUR','fixed_total','Fictional terms');
              insert into public.job_sessions(job_id,course_session_id,starts_at,ends_at) values
                ({},{},'2045-02-05 09:00+00','2045-02-05 10:00+00'),
                ({},{},'2045-02-05 09:00+00','2045-02-05 10:00+00');
              insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
                values({},{},{},{},50,50,'EUR','fixed_total','Fictional accepted terms',1);
              insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at)
                values({},{},{},'2045-02-05 09:00+00','2045-02-05 10:00+00');
              insert into public.claim_events(claim_id,actor_id,event_type) values({},{},'confirmed');
              insert into private.claim_revenue_ledger(claim_id,job_id,organisation_id,lecturer_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency)
                values({},{},{},{},100,100,50,50,50,50,'EUR');
              insert into public.chat_rooms(id,job_id,kind,course_run_id,owner_id) values
                ({},{},'lecturer_course',{},{}) ,({},null,'participant_course',{},null);
              insert into public.chat_members(room_id,user_id) values({},{});
              insert into public.messages(id,room_id,sender_id,client_id,request_hash,body)
                values({},{},{},{},'fictional-hash','Fictional lecturer message');
              insert into private.resource_comments(id,job_id,author_id,request_id,body)
                values({},{},{},{},'Fictional job discussion');
              insert into private.resource_comment_revisions(comment_id,version,actor_id,previous_body,action)
                values({},1,{},'Fictional previous comment','edit');
              insert into private.client_course_requests(id,organisation_id,requested_by,client_id,payload,job_id,status)
                values({},{},{},{},'{{}}',{},'published');
              insert into private.client_request_briefs(request_id,content) values({},'{{\"description\":\"Fictional job brief\"}}');
              insert into private.course_offer_mail_publications(job_id) values({});
              insert into private.assignment_withdrawals(id,claim_id,lecturer_id,status,reason)
                values({},{},{},'pending','Fictional withdrawal');
              insert into private.assignment_withdrawal_commands(actor_id,request_id,payload,withdrawal_id)
                values({},{},'{{}}',{});
              insert into private.job_substitutions(id,original_claim_id,job_id,target_user_id,proposed_by,request_id,reason,quote,quote_hash,expires_at)
                values({},{},{},{},{},{},'Fictional substitution','{{}}','fictional-hash',now()+interval '1 day');
              insert into private.replacement_offers(id,original_claim_id,requested_by,reason,mode,job_version)
                values({},{},{},'Fictional replacement','open',1);
              insert into private.replacement_requests(actor_id,request_id,payload,result)
                values({},{},jsonb_build_object('offer',{}::uuid),'{{}}');
              insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,room_id,original_name,mime_type,size_bytes,status,client_id) values
                ({},{},{},'job_before','material',{},null,'Fictional job material.txt','text/plain',100,'clean',{}),
                ({},{},{},'room','chat',null,{},'Fictional room file.txt','text/plain',100,'clean',{});
              insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status) values
                ({},{},{},{},1,{},'Fictional job material.txt','text/plain',100,'clean'),
                ({},{},{},{},1,{},'Fictional room file.txt','text/plain',100,'clean');
              update public.documents set current_version_id={} where id={};
              update public.documents set current_version_id={} where id={};",
                q(&company),
                q(&template),
                q(&run),
                q(&template),
                q(&company),
                q(&course_date),
                q(&run),
                q(&job),
                q(&run),
                q(&sibling),
                q(&run),
                q(&job),
                q(&course_date),
                q(&sibling),
                q(&course_date),
                q(&claim),
                q(&job),
                q(&owner),
                q(&random_uuid()),
                q(&allocation),
                q(&claim),
                q(&owner),
                q(&claim),
                q(&owner),
                q(&claim),
                q(&job),
                q(&company),
                q(&owner),
                q(&room),
                q(&job),
                q(&run),
                q(&owner),
                q(&participant_room),
                q(&run),
                q(&room),
                q(&owner),
                q(&message),
                q(&room),
                q(&owner),
                q(&random_uuid()),
                q(&comment),
                q(&job),
                q(&owner),
                q(&random_uuid()),
                q(&comment),
                q(&owner),
                q(&request),
                q(&company),
                q(&owner),
                q(&random_uuid()),
                q(&job),
                q(&request),
                q(&job),
                q(&withdrawal),
                q(&claim),
                q(&owner),
                q(&owner),
                q(&random_uuid()),
                q(&withdrawal),
                q(&substitution),
                q(&claim),
                q(&job),
                q(&other),
                q(&owner),
                q(&random_uuid()),
                q(&replacement),
                q(&claim),
                q(&owner),
                q(&owner),
                q(&replacement_request),
                q(&replacement),
                q(&job_file),
                q(&owner),
                q(&owner),
                q(&job),
                q(&random_uuid()),
                q(&room_file),
                q(&owner),
                q(&owner),
                q(&room),
                q(&random_uuid()),
                q(&job_version),
                q(&job_file),
                q(&owner),
                q(&random_uuid()),
                q(&paths[0]),
                q(&room_version),
                q(&room_file),
                q(&owner),
                q(&random_uuid()),
                q(&paths[1]),
                q(&job_version),
                q(&job_file),
                q(&room_version),
                q(&room_file),
            ))
            .await?;

            let before_notice = plan(&db, "job", &job, &admin).await?;
            assert_eq!(
                before_notice["can_confirm"],
                true,
                "{}",
                before_notice["blockers"]
            );
            let notices_sql = notices
                .iter()
                .map(|(id, kind, resource)| {
                    format!("({},{},{},{})", q(id), q(&owner), q(kind), q(resource))
                })
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into public.notifications(id,user_id,kind,resource_id) values {notices_sql};
              insert into private.notification_email_outbox(notification_id,occurrence_at)
                select id,created_at from public.notifications where id in ({notice_ids})
                on conflict do nothing;"
            ))
            .await?;
            expect_code(
                confirm(&db, &before_notice, &admin, &random_uuid()).await,
                "40001",
            );
            expect_code(plan(&db, "job", &job, &owner).await, "42501");
            let preview = plan(&db, "job", &job, &admin).await?;
            assert_eq!(preview["can_confirm"], true, "{}", preview["blockers"]);
            let owned_rows = [
                ("public.jobs", format!("id={}", q(&job))),
                ("public.job_sessions", format!("job_id={}", q(&job))),
                ("public.job_claims", format!("id={}", q(&claim))),
                (
                    "public.assignment_sessions",
                    format!("id={}", q(&allocation)),
                ),
                ("public.claim_events", format!("claim_id={}", q(&claim))),
                (
                    "private.claim_revenue_ledger",
                    format!("claim_id={}", q(&claim)),
                ),
                ("public.chat_rooms", format!("id={}", q(&room))),
                ("public.chat_members", format!("room_id={}", q(&room))),
                ("public.messages", format!("id={}", q(&message))),
                ("private.resource_comments", format!("id={}", q(&comment))),
                (
                    "private.resource_comment_revisions",
                    format!("comment_id={}", q(&comment)),
                ),
                (
                    "private.client_course_requests",
                    format!("id={}", q(&request)),
                ),
                (
                    "private.client_request_briefs",
                    format!("request_id={}", q(&request)),
                ),
                (
                    "private.course_offer_mail_publications",
                    format!("job_id={}", q(&job)),
                ),
                (
                    "private.assignment_withdrawals",
                    format!("id={}", q(&withdrawal)),
                ),
                (
                    "private.assignment_withdrawal_commands",
                    format!("withdrawal_id={}", q(&withdrawal)),
                ),
                (
                    "private.job_substitutions",
                    format!("id={}", q(&substitution)),
                ),
                (
                    "private.replacement_offers",
                    format!("id={}", q(&replacement)),
                ),
                (
                    "private.replacement_requests",
                    format!("request_id={}", q(&replacement_request)),
                ),
            ];
            for (relation, _) in &owned_rows {
                assert_eq!(preview["counts"][relation], 1, "{relation}");
            }
            assert_eq!(
                preview["counts"]["public.notifications"],
                notices.len() as i64
            );
            assert_eq!(
                preview["counts"]["private.notification_email_outbox"],
                notices.len() as i64
            );
            assert_eq!(preview["counts"]["public.documents"], 2);
            assert_eq!(preview["counts"]["public.document_versions"], 2);
            assert!(
                preview["counts"]["private.client_request_revisions"]
                    .as_i64()
                    .unwrap_or(0)
                    >= 2
            );
            assert_eq!(
                preview["counts"]
                    .get("public.course_runs")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                0
            );

            let op = confirm(&db, &preview, &admin, &random_uuid()).await?;
            let execution = permit(&db, &op, &admin).await?;
            let work = worker(&db, "work", &key(&op, &execution)).await?;
            assert_eq!(work["objects"].as_array().expect("objects").len(), 4);
            let work_paths: BTreeSet<String> = work["objects"]
                .as_array()
                .expect("objects")
                .iter()
                .map(|o| str_field(o, "path").to_owned())
                .collect();
            let expected_paths: BTreeSet<String> = paths.iter().cloned().collect();
            assert_eq!(work_paths, expected_paths);
            expect_code(
                db.sql(&format!(
                    "update private.resource_comments set body='Late edit' where id={}",
                    q(&comment)
                ))
                .await,
                "55000",
            );
            worker(&db, "apply", &key(&op, &execution)).await?;
            assert_eq!(
                worker(&db, "complete", &format!("{},true,true", key(&op, &execution)))
                    .await?["status"],
                "completed"
            );

            let extra_zero_rows = [
                (
                    "private.client_request_revisions",
                    format!("request_id={}", q(&request)),
                ),
                (
                    "public.documents",
                    format!("id in ({},{})", q(&job_file), q(&room_file)),
                ),
                (
                    "public.document_versions",
                    format!("id in ({},{})", q(&job_version), q(&room_version)),
                ),
                ("public.notifications", format!("id in ({notice_ids})")),
                (
                    "private.notification_email_outbox",
                    format!("notification_id in ({notice_ids})"),
                ),
            ];
            for (relation, selector) in owned_rows.iter().chain(extra_zero_rows.iter()) {
                assert_eq!(
                    db.sql(&format!("select count(*) from {relation} where {selector}"))
                        .await?,
                    "0",
                    "{relation}"
                );
            }
            for (relation, selector) in [
                ("public.organisations", format!("id={}", q(&company))),
                ("public.course_templates", format!("id={}", q(&template))),
                ("public.course_runs", format!("id={}", q(&run))),
                ("public.course_sessions", format!("id={}", q(&course_date))),
                ("public.jobs", format!("id={}", q(&sibling))),
                (
                    "public.job_sessions",
                    format!(
                        "job_id={} and course_session_id={}",
                        q(&sibling),
                        q(&course_date)
                    ),
                ),
                ("public.chat_rooms", format!("id={}", q(&participant_room))),
            ] {
                assert_eq!(
                    db.sql(&format!("select count(*) from {relation} where {selector}"))
                        .await?,
                    "1",
                    "{relation}"
                );
            }

            checks += 1;
            println!(
                "PASS A standalone job cascade removes its accepted work, discussion and files while keeping the course"
            );
        }

        // Group 16
        {
            let job = random_uuid();
            let sibling = random_uuid();
            let claim = random_uuid();
            let sibling_claim = random_uuid();
            let invoice = random_uuid();
            let file = random_uuid();
            let version = random_uuid();
            let invoice_obj_path = format!("fictional/invoice/{version}");
            db.sql(&format!(
                "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
          values({},'Fictional invoice job','Fictional company','online','filled',50,50,'EUR','fixed_total','Fictional terms'),
                ({},'Fictional sibling invoice job','Fictional company','online','filled',50,50,'EUR','fixed_total','Fictional terms');
          insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
            values({},{},{},{},50,50,'EUR','fixed_total','Fictional invoiced terms',1),
                  ({},{},{},{},50,50,'EUR','fixed_total','Fictional invoiced terms',1);
          insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
            values({},{},{},'personal','invoice','Fictional submitted invoice.pdf','application/pdf',100,'clean',{});
          insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
            values({},{},{},{},1,{},'Fictional submitted invoice.pdf','application/pdf',100,'clean',repeat('a',64));
          update public.documents set current_version_id={} where id={};
          insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,status)
            values({},{},'FICTIONAL-PURGE-SUBMITTED','2001-01-01','2001-02-01','EUR',50,{},{},'submitted');
          insert into public.invoice_items(invoice_id,claim_id) values({},{}),({},{});
          insert into private.document_organisation(user_id,document_id) values({},{});
          insert into private.job_matching_requirements(job_id,qualification_topics,teaching_languages)
            values({},'{{}}','{{de}}');",
                q(&job),
                q(&sibling),
                q(&claim),
                q(&job),
                q(&owner),
                q(&random_uuid()),
                q(&sibling_claim),
                q(&sibling),
                q(&owner),
                q(&random_uuid()),
                q(&file),
                q(&owner),
                q(&owner),
                q(&random_uuid()),
                q(&version),
                q(&file),
                q(&owner),
                q(&random_uuid()),
                q(&invoice_obj_path),
                q(&version),
                q(&file),
                q(&invoice),
                q(&owner),
                q(&version),
                q(&random_uuid()),
                q(&invoice),
                q(&claim),
                q(&invoice),
                q(&sibling_claim),
                q(&owner),
                q(&file),
                q(&job),
            ))
            .await?;

            let shared = plan(&db, "job", &job, &admin).await?;
            assert_eq!(shared["can_confirm"], false);
            assert_eq!(
                shared["counts"]
                    .get("public.invoices")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                0
            );
            assert!(has_blocker_kind(&shared, "public.invoice_items"));
            expect_code(confirm(&db, &shared, &admin, &random_uuid()).await, "23503");

            db.sql(&format!(
                "delete from public.invoice_items where invoice_id={} and claim_id={}",
                q(&invoice),
                q(&sibling_claim),
            ))
            .await?;
            let preview = plan(&db, "job", &job, &admin).await?;
            assert_eq!(preview["blockers"], json!([]));
            assert_eq!(preview["can_confirm"], true);
            let removed = [
                ("public.invoices", format!("id={}", q(&invoice))),
                ("public.invoice_items", format!("invoice_id={}", q(&invoice))),
                ("public.documents", format!("id={}", q(&file))),
                ("public.document_versions", format!("id={}", q(&version))),
                (
                    "private.document_organisation",
                    format!("document_id={}", q(&file)),
                ),
                (
                    "public.notifications",
                    format!("kind='invoice_submitted' and resource_id={}", q(&invoice)),
                ),
                (
                    "private.job_matching_requirements",
                    format!("job_id={}", q(&job)),
                ),
            ];
            for (relation, _) in &removed {
                assert_eq!(preview["counts"][relation], 1, "{relation}");
            }
            let operation = confirm(&db, &preview, &admin, &random_uuid()).await?;
            db.sql(
                "delete from public.role_permissions where role = 'admin' and permission = 'finance.manage'",
            )
            .await?;
            expect_code(permit(&db, &operation, &admin).await, "42501");
            db.sql("insert into public.role_permissions(role,permission) values('admin','finance.manage')")
                .await?;
            let execution = permit(&db, &operation, &admin).await?;
            let work = worker(&db, "work", &key(&operation, &execution)).await?;
            assert!(
                work["objects"]
                    .as_array()
                    .expect("objects")
                    .iter()
                    .any(|o| o["path"].as_str() == Some(&invoice_obj_path))
            );
            expect_code(
                db.sql(&format!(
                    "update private.job_matching_requirements set teaching_languages='{{en}}' where job_id={}",
                    q(&job)
                ))
                .await,
                "55000",
            );
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution))
                )
                .await?["status"],
                "completed"
            );
            for (relation, selector) in &removed {
                assert_eq!(
                    db.sql(&format!("select count(*) from {relation} where {selector}"))
                        .await?,
                    "0",
                    "{relation}"
                );
            }
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.job_claims where id={}",
                    q(&sibling_claim)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS An unreviewed single-job invoice is purged with its PDF and inbox while a shared invoice blocks"
            );
        }

        // Group 17
        {
            let job = random_uuid();
            let claim = random_uuid();
            let invoice = random_uuid();
            let file = random_uuid();
            let version = random_uuid();
            let invoice_obj_path = format!("fictional/invoice/{version}");
            db.sql(&format!(
                "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms)
          values({},'Fictional invoiced job','Fictional company','online','filled',50,50,'EUR','fixed_total','Fictional terms');
          insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version)
            values({},{},{},{},50,50,'EUR','fixed_total','Fictional invoiced terms',1);
          insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
            values({},{},{},'personal','invoice','Fictional approved invoice.pdf','application/pdf',100,'clean',{});
          insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
            values({},{},{},{},1,{},'Fictional approved invoice.pdf','application/pdf',100,'clean',repeat('a',64));
          update public.documents set current_version_id={} where id={};
          insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id,status)
            values({},{},'FICTIONAL-PURGE-BLOCKER','2001-01-01','2001-02-01','EUR',50,{},{},'approved');
          insert into public.invoice_items(invoice_id,claim_id) values({},{});",
                q(&job),
                q(&claim),
                q(&job),
                q(&owner),
                q(&random_uuid()),
                q(&file),
                q(&owner),
                q(&owner),
                q(&random_uuid()),
                q(&version),
                q(&file),
                q(&owner),
                q(&random_uuid()),
                q(&invoice_obj_path),
                q(&version),
                q(&file),
                q(&invoice),
                q(&owner),
                q(&version),
                q(&random_uuid()),
                q(&invoice),
                q(&claim),
            ))
            .await?;
            let preview = plan(&db, "job", &job, &admin).await?;
            assert_eq!(preview["can_confirm"], false);
            assert_eq!(preview["counts"]["public.job_claims"], 1);
            assert!(has_blocker_kind(&preview, "public.invoice_items"));
            expect_code(confirm(&db, &preview, &admin, &random_uuid()).await, "23503");
            assert_eq!(
                db.sql(&format!(
                    "select status from public.jobs where id={}",
                    q(&job)
                ))
                .await?,
                "filled"
            );
            assert_eq!(
                db.sql(&format!(
                    "select status from public.invoices where id={}",
                    q(&invoice)
                ))
                .await?,
                "approved"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invoice_items where invoice_id={} and claim_id={}",
                    q(&invoice),
                    q(&claim),
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!("PASS A standalone job purge cannot remove the source of an approved invoice");
        }

        // Group 18
        {
            let doc_id = str_field(&document, "document_id");
            assert!(
                has_string(
                    &call(&db, &owner, "deletion_access", "", "aal1").await?["kinds"],
                    "document"
                ),
                "An active password session with the owning role sees its authorized deletion kinds"
            );
            expect_code(plan(&db, "document", doc_id, &other).await, "42501");
            assert_eq!(
                call(
                    &db,
                    &owner,
                    "deletion_preview",
                    &format!("'document',{}", q(doc_id)),
                    "aal1"
                )
                .await?["can_confirm"],
                true
            );
            let retired = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values({},'retired-deletion@example.invalid');insert into public.user_roles(user_id,role) values({},'participant')",
                q(&retired),
                q(&retired),
            ))
            .await?;
            expect_code(plan(&db, "document", doc_id, &retired).await, "42501");
            expect_code(
                db.actor(&owner, "select * from private.deletion_operations")
                    .await,
                "42501",
            );
            expect_code(
                db.actor(
                    &owner,
                    &format!(
                        "select public._deletion_work({},{})",
                        q(&random_uuid()),
                        q(&random_uuid())
                    ),
                )
                .await,
                "42501",
            );
            expect_code(
                db.sql("begin;set local role anon;select public.deletion_access();commit;")
                    .await,
                "42501",
            );

            checks += 1;
            println!(
                "PASS Private registry and service work stay inaccessible; live permissions and exact ownership are authoritative"
            );
        }

        // Group 19
        {
            let room = random_uuid();
            let dm_file = random_uuid();
            let job = random_uuid();
            let job_file = random_uuid();
            let mut dm_pair = [owner.as_str(), manager.as_str()];
            dm_pair.sort();
            let dm_key = dm_pair.join(":");
            db.sql(&format!(
                "insert into public.chat_rooms(id,kind,dm_key) values({},'dm',{});
      insert into public.chat_members(room_id,user_id) values({},{}),({},{}),({},{});
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},'Fictional document job','Fictional organisation','online','archived',50,50,'EUR','fixed_total','Fictional terms');
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,room_id,original_name,mime_type,size_bytes,status,client_id) values({},{},{},'room','chat',{},'Fictional DM attachment.txt','text/plain',100,'clean',{});
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id) values({},{},{},'job_before','material',{},'Fictional job material.txt','text/plain',100,'clean',{})",
                q(&room),
                q(&dm_key),
                q(&room),
                q(&owner),
                q(&room),
                q(&manager),
                q(&room),
                q(&admin),
                q(&job),
                q(&dm_file),
                q(&owner),
                q(&owner),
                q(&room),
                q(&random_uuid()),
                q(&job_file),
                q(&owner),
                q(&owner),
                q(&job),
                q(&random_uuid()),
            ))
            .await?;
            let doc_id = str_field(&document, "document_id");
            for id in [doc_id, dm_file.as_str()] {
                expect_code(plan(&db, "document", id, &admin).await, "42501");
                let listed = call(
                    &db,
                    &admin,
                    "deletion_resources",
                    &format!("'document',{},null,30", q(id)),
                    "aal1",
                )
                .await?;
                assert_eq!(listed["items"], json!([]));
            }
            assert_eq!(
                plan(&db, "document", doc_id, &owner).await?["can_confirm"],
                true
            );
            assert_eq!(
                plan(&db, "document", &dm_file, &owner).await?["can_confirm"],
                true
            );
            assert_eq!(
                plan(&db, "document", &job_file, &admin).await?["can_confirm"],
                true
            );

            checks += 1;
            println!(
                "PASS Administrators cannot enumerate or purge another person's private or DM files but can manage authorised job material"
            );
        }

        // Group 20
        {
            let doc_id = str_field(&document, "document_id");
            let p = plan(&db, "document", doc_id, &owner).await?;
            assert_eq!(p["can_confirm"], true);
            assert_eq!(p["counts"]["public.document_versions"], 2);
            assert_eq!(
                db.sql(&format!(
                    "select deleted_at is null from public.documents where id={}",
                    q(doc_id)
                ))
                .await?,
                "t"
            );
            expect_code(
                call(
                    &db,
                    &owner,
                    "deletion_confirm",
                    &format!("{},{},'delete'", q(str_field(&p, "plan_id")), q(&random_uuid())),
                    "aal1",
                )
                .await,
                "22023",
            );
            expect_code(confirm(&db, &p, &other, &random_uuid()).await, "22023");
            expect_code(plan(&db, "auth.users", &owner, &admin).await, "42501");

            checks += 1;
            println!("PASS Preview changes nothing; wrong confirmation, target kind and actor are denied");
        }

        // Group 21
        {
            let doc_id = str_field(&document, "document_id");
            let p = plan(&db, "document", doc_id, &owner).await?;
            db.actor(
                &owner,
                &format!(
                    "select public.rename_document({},'Fictional revised.pdf',false)",
                    q(doc_id)
                ),
            )
            .await?;
            expect_code(confirm(&db, &p, &owner, &random_uuid()).await, "40001");
            assert_eq!(
                db.sql(&format!(
                    "select deleted_at is null from public.documents where id={}",
                    q(doc_id)
                ))
                .await?,
                "t"
            );

            checks += 1;
            println!(
                "PASS A changed preview cannot delete a newer document version or changed metadata"
            );
        }

        let doc_id = str_field(&document, "document_id");
        let doc_version_id = str_field(&document, "version_id");
        let doc_object_path = str_field(&document, "object_path");
        let second_version_id = str_field(&second, "version_id");
        let second_object_path = str_field(&second, "object_path");

        let request_id = random_uuid();
        db.sql(&format!(
            "insert into storage.objects values('portal-clean',{})",
            q(doc_object_path)
        ))
        .await?;
        let mut lease = service(
            &db,
            &format!(
                "select public.deletion_upload_begin({},{})",
                q(doc_id),
                q(second_version_id)
            ),
        )
        .await?;

        // Group 22
        {
            expect_code(
                service(
                    &db,
                    &format!(
                        "select public.deletion_upload_begin({},{})",
                        q(doc_id),
                        q(second_version_id)
                    ),
                )
                .await,
                "55000",
            );
            let old_version_lease = service(
                &db,
                &format!(
                    "select public.deletion_upload_begin({},{})",
                    q(doc_id),
                    q(doc_version_id)
                ),
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_upload_leases where document_id={}",
                    q(doc_id)
                ))
                .await?,
                "2"
            );
            service(
                &db,
                &format!(
                    "select public.deletion_upload_end({});select public.deletion_upload_end({})",
                    q(&old_version_lease),
                    q(&lease),
                ),
            )
            .await?;
            lease = service(
                &db,
                &format!(
                    "select public.deletion_upload_begin({},{})",
                    q(doc_id),
                    q(second_version_id)
                ),
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_upload_leases where document_id={}",
                    q(doc_id)
                ))
                .await?,
                "1"
            );

            checks += 1;
            println!(
                "PASS Only one active writer owns each immutable version; different versions and settled retries remain supported"
            );
        }

        // Group 23
        let original_plan = plan(&db, "document", doc_id, &owner).await?;
        let operation = confirm(&db, &original_plan, &owner, &request_id).await?;
        let execution = permit(&db, &operation, &owner).await?;
        {
            let work = worker(&db, "work", &key(&operation, &execution)).await?;
            assert_eq!(work["pending_uploads"], 1);
            let objects = work["objects"].as_array().expect("objects");
            assert_eq!(objects.len(), 4);
            let unique_paths: BTreeSet<&str> =
                objects.iter().map(|o| str_field(o, "path")).collect();
            assert_eq!(unique_paths.len(), 2);
            let unique_buckets: BTreeSet<&str> =
                objects.iter().map(|o| str_field(o, "bucket")).collect();
            assert_eq!(
                unique_buckets,
                BTreeSet::from(["portal-clean", "portal-quarantine"])
            );
            assert!(objects.iter().any(|o| o["path"].as_str() == Some(doc_object_path)));
            expect_code(
                worker(&db, "apply", &key(&operation, &execution)).await,
                "55000",
            );
            expect_code(
                service(
                    &db,
                    &format!(
                        "select public.deletion_upload_begin({},{})",
                        q(doc_id),
                        q(second_version_id)
                    ),
                )
                .await,
                "55000",
            );
            assert_eq!(
                db.actor(
                    &owner,
                    &format!(
                        "select count(*) from public.documents where id={}",
                        q(doc_id)
                    )
                )
                .await?,
                "0"
            );
            // Definer callers also depend on this gate, independently of restrictive RLS.
            assert_eq!(
                db.actor(
                    &owner,
                    &format!("select private.can_access_document({})", q(doc_id))
                )
                .await?,
                "f"
            );
            expect_code(
                service(
                    &db,
                    &format!(
                        "update public.documents set status='clean' where id={}",
                        q(doc_id)
                    ),
                )
                .await,
                "55000",
            );
            expect_code(reserve(Some(&owner), Some(doc_id)).await, "42501");

            checks += 1;
            println!(
                "PASS Confirm fixes both-bucket all-version manifest and waits for an existing service-owned upload lease"
            );
        }

        // Group 24
        {
            assert_eq!(
                confirm(&db, &original_plan, &owner, &request_id).await?["operation_id"],
                operation["operation_id"]
            );
            expect_code(
                call(
                    &db,
                    &owner,
                    "deletion_confirm",
                    &format!("{},{},'DELETE'", q(&random_uuid()), q(&request_id)),
                    "aal1",
                )
                .await,
                "22023",
            );
            expect_code(
                call(
                    &db,
                    &other,
                    "deletion_execution",
                    &q(str_field(&operation, "operation_id")),
                    "aal1",
                )
                .await,
                "42501",
            );
            expect_code(
                worker(
                    &db,
                    "work",
                    &format!(
                        "{},{}",
                        q(str_field(&operation, "operation_id")),
                        q(&random_uuid())
                    ),
                )
                .await,
                "42501",
            );
            expect_code(
                db.actor(
                    &owner,
                    &format!(
                        "select set_config('private.deletion_operation',{},true);select public.rename_document({},'Forgery.pdf',false)",
                        q(str_field(&operation, "operation_id")),
                        q(doc_id),
                    ),
                )
                .await,
                "42501",
            );

            checks += 1;
            println!(
                "PASS An exact retry resumes one operation; changed request reuse and caller-service forgery fail"
            );
        }

        // Group 25
        {
            service(
                &db,
                &format!("select public.deletion_upload_end({})", q(&lease)),
            )
            .await?;
            worker(&db, "apply", &key(&operation, &execution)).await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.documents where id={}",
                    q(doc_id)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.document_versions where document_id={}",
                    q(doc_id)
                ))
                .await?,
                "0"
            );
            expect_code(
                worker(
                    &db,
                    "complete",
                    &format!("{},false,true", key(&operation, &execution)),
                )
                .await,
                "55000",
            );
            expect_code(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution)),
                )
                .await,
                "55000",
            );
            db.sql(&format!(
                "delete from storage.objects where name={}",
                q(doc_object_path)
            ))
            .await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&operation, &execution)),
                )
                .await?["status"],
                "completed"
            );
            assert_eq!(
                call(
                    &db,
                    &owner,
                    "deletion_status",
                    &q(str_field(&operation, "operation_id")),
                    "aal1",
                )
                .await?["status"],
                "completed"
            );

            checks += 1;
            println!(
                "PASS Released upload lease permits real relational deletion; missing external acknowledgement cannot complete"
            );
        }

        // Group 26
        {
            for bucket in ["portal-clean", "portal-quarantine"] {
                expect_code(
                    db.sql(&format!(
                        "insert into storage.objects values({},{})",
                        q(bucket),
                        q(second_object_path)
                    ))
                    .await,
                    "55000",
                );
            }
            expect_code(
                db.sql(&format!(
                    "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,client_id) values({},{},{},'personal','material','Old identifier.pdf','application/pdf',100,{})",
                    q(doc_id),
                    q(&owner),
                    q(&owner),
                    q(&random_uuid()),
                ))
                .await,
                "55000",
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_storage_fences where path={}",
                    q(doc_object_path)
                ))
                .await?,
                "2"
            );

            checks += 1;
            println!(
                "PASS Completed old document IDs and exact clean/quarantine paths cannot be resurrected"
            );
        }

        // Group 27
        {
            let org = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional deletion organisation')",
                q(&org)
            ))
            .await?;
            expect_code(plan(&db, "organisation", &org, &manager).await, "42501");
            expect_code(plan(&db, "account", &admin, &admin).await, "42501");
            assert_eq!(
                plan(&db, "organisation", &org, &admin).await?["can_confirm"],
                true
            );
            let rows = call(
                &db,
                &admin,
                "deletion_resources",
                "'organisation','Fictional deletion organisation',null,30",
                "aal1",
            )
            .await?;
            assert!(
                rows["items"]
                    .as_array()
                    .expect("items array")
                    .iter()
                    .any(|row| {
                        row["id"].as_str() == Some(&org)
                            && row["label"].as_str() == Some("Fictional deletion organisation")
                    })
            );
            let event = random_uuid();
            db.sql(&format!(
                "insert into public.personal_events(id,user_id,title,starts_at,ends_at) values({},{},'Private event must not leave owner',now()+interval '1 day',now()+interval '2 day')",
                q(&event),
                q(&owner),
            ))
            .await?;
            expect_code(plan(&db, "personal_event", &event, &admin).await, "42501");
            let ops = call(&db, &owner, "deletion_operations", "", "aal1").await?;
            assert!(ops["items"].is_array());

            checks += 1;
            println!(
                "PASS Management cannot purge unrelated business resources; self-deletion is denied"
            );
        }

        // Group 28
        {
            let room = random_uuid();
            let message = random_uuid();
            let mut dm_pair = [owner.as_str(), other.as_str()];
            dm_pair.sort();
            let dm_key = dm_pair.join(":");
            db.sql(&format!(
                "insert into public.chat_rooms(id,kind,dm_key) values({},'dm',{});
      insert into public.chat_members(room_id,user_id) values({},{}),({},{});
      insert into public.messages(id,room_id,sender_id,client_id,request_hash,body) values({},{},{},{},'fixture','Private authored DM must not enter an admin deletion list')",
                q(&room),
                q(&dm_key),
                q(&room),
                q(&owner),
                q(&room),
                q(&other),
                q(&message),
                q(&room),
                q(&owner),
                q(&random_uuid()),
            ))
            .await?;
            expect_code(plan(&db, "message", &message, &admin).await, "42501");
            db.sql(&format!(
                "insert into public.chat_members(room_id,user_id) values({},{})",
                q(&room),
                q(&admin),
            ))
            .await?;
            expect_code(plan(&db, "message", &message, &admin).await, "42501");
            let p = plan(&db, "message", &message, &owner).await?;
            assert_eq!(p["can_confirm"], true);
            let op = confirm(&db, &p, &owner, &random_uuid()).await?;
            let ex = permit(&db, &op, &owner).await?;
            db.sql(&format!(
                "update public.chat_members set removed_at=now() where room_id={} and user_id={}",
                q(&room),
                q(&owner),
            ))
            .await?;
            expect_code(worker(&db, "apply", &key(&op, &ex)).await, "42501");
            db.sql(&format!(
                "update public.chat_members set removed_at=null where room_id={} and user_id={}",
                q(&room),
                q(&owner),
            ))
            .await?;
            worker(&db, "apply", &key(&op, &ex)).await?;
            worker(&db, "complete", &format!("{},true,true", key(&op, &ex))).await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.messages where id={}",
                    q(&message)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.chat_message_revisions where message_id={}",
                    q(&message)
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!(
                "PASS Permanent deletion preserves private DM membership and author boundaries even for administrators"
            );
        }

        // Group 29
        {
            let d = reserve(None, None).await?;
            let d_doc_id = str_field(&d, "document_id");
            let d_ver_id = str_field(&d, "version_id");
            let contract = random_uuid();
            db.sql(&format!(
                "insert into public.contracts(id,user_id,status,effective_from,version,document_version_id,document_sha256) values({},{},'active',now()-interval '1 day',1,{},repeat('a',64))",
                q(&contract),
                q(&owner),
                q(d_ver_id),
            ))
            .await?;
            let p = plan(&db, "document", d_doc_id, &owner).await?;
            assert_eq!(p["can_confirm"], false);
            assert!(has_blocker_kind(&p, "public.contracts"));
            expect_code(confirm(&db, &p, &owner, &random_uuid()).await, "23503");
            assert_eq!(
                db.sql(&format!(
                    "select document_version_id from public.contracts where id={}",
                    q(&contract)
                ))
                .await?,
                d_ver_id
            );

            checks += 1;
            println!(
                "PASS Commercial document references are explicit protected blockers, preserving exact snapshots"
            );
        }

        // Group 30
        {
            // Planner scan choices must not reorder a reviewed graph or its blockers.
            // Otherwise identical data can intermittently produce a stale-plan error
            // instead of the exact protected-dependency refusal asserted below.
            let snapshot_for = |mode: &str, scan: &str| {
                let db = db.clone();
                let owner = owner.clone();
                let mode = mode.to_owned();
                let seq = if scan == "index" { "off" } else { "on" };
                let idx = if scan == "index" { "on" } else { "off" };
                async move {
                    db.sql_json(&format!(
                        "begin;set local plan_cache_mode={};
          set local enable_seqscan={seq};
          set local enable_indexscan={idx};
          set local enable_bitmapscan=off;
          select private.deletion_snapshot('account',{});commit;",
                        q(&mode),
                        q(&owner),
                    ))
                    .await
                }
            };
            assert_eq!(
                snapshot_for("force_custom_plan", "index").await?,
                snapshot_for("force_generic_plan", "sequential").await?,
            );
            let own_plan = plan(&db, "account", &owner, &admin).await?;
            assert_eq!(own_plan["can_confirm"], true);
            assert!(
                own_plan["counts"]["public.contracts"]
                    .as_i64()
                    .unwrap_or(0)
                    > 0
            );
            let shared_job = random_uuid();
            db.sql(&format!(
                "insert into public.jobs(id,created_by,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},{},'Shared external ownership','Fictional organisation','online','draft',10,10,'EUR','fixed_total','Fictional terms')",
                q(&shared_job),
                q(&owner),
            ))
            .await?;
            let p = plan(&db, "account", &owner, &admin).await?;
            assert_eq!(p["can_confirm"], false);
            assert!(!p["blockers"].as_array().expect("blockers").is_empty());
            expect_code(confirm(&db, &p, &admin, &random_uuid()).await, "23503");
            assert_eq!(
                db.sql(&format!(
                    "select active from public.profiles where id={}",
                    q(&owner)
                ))
                .await?,
                "t"
            );
            db.sql(&format!("delete from public.jobs where id={}", q(&shared_job)))
                .await?;
            assert_eq!(
                plan(&db, "account", &owner, &admin).await?["can_confirm"],
                true
            );

            checks += 1;
            println!(
                "PASS Own dependencies are planned while a shared externally owned job remains a protected blocker"
            );
        }

        // Group 31
        {
            let unused = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values({},'permanent-unused@example.invalid');insert into public.user_roles(user_id,role) values({},'lecturer');
      insert into public.invitation_requests(actor_id,idempotency_key,email,status,auth_user_id) values({},{},'permanent-unused@example.invalid','sent',{})",
                q(&unused),
                q(&unused),
                q(&admin),
                q(&random_uuid()),
                q(&unused),
            ))
            .await?;
            call(
                &db,
                &unused,
                "save_account_profile",
                "'{\"display_name\":\"Fictional profile edited before deletion\",\"bio_de\":\"Private authored profile\"}'",
                "aal1",
            )
            .await?;
            let audit = random_uuid();
            db.sql(&format!(
                "insert into public.audit_events(id,actor_id,action,resource_id) values({},{},'qualification.attested',{})",
                q(&audit),
                q(&unused),
                q(&unused),
            ))
            .await?;
            let before_audit = call(
                &db,
                &admin,
                "admin_audit_events",
                &format!("null,null,'qualification.attested',{}", q(&unused)),
                "aal1",
            )
            .await?;
            assert!(before_audit["items"]
                .as_array()
                .expect("items")
                .iter()
                .any(|item| {
                    item["id"].as_str() == Some(&audit)
                        && item["actor_name"].as_str()
                            == Some("Fictional profile edited before deletion")
                }));
            let p = plan(&db, "account", &unused, &admin).await?;
            assert_eq!(p["can_confirm"], true);
            assert_eq!(p["counts"]["audit_attributions"], 1);
            let op = confirm(&db, &p, &admin, &random_uuid()).await?;
            let ex = permit(&db, &op, &admin).await?;
            assert_eq!(
                db.sql(&format!(
                    "select active from public.profiles where id={}",
                    q(&unused)
                ))
                .await?,
                "f"
            );
            expect_code(
                call(&db, &unused, "deletion_access", "", "aal1").await,
                "42501",
            );
            worker(&db, "apply", &key(&op, &ex)).await?;
            expect_code(
                worker(&db, "complete", &format!("{},true,true", key(&op, &ex))).await,
                "55000",
            );
            db.sql(&format!("delete from auth.users where id={}", q(&unused)))
                .await?;
            assert_eq!(
                worker(&db, "complete", &format!("{},true,true", key(&op, &ex))).await?["status"],
                "completed"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.invitation_requests where auth_user_id={}",
                    q(&unused)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select actor_id is null from public.audit_events where id={}",
                    q(&audit)
                ))
                .await?,
                "t"
            );
            let after_audit = call(
                &db,
                &admin,
                "admin_audit_events",
                &format!("null,null,'qualification.attested',{}", q(&unused)),
                "aal1",
            )
            .await?;
            assert!(after_audit["items"]
                .as_array()
                .expect("items")
                .iter()
                .any(|item| item["id"].as_str() == Some(&audit) && item["actor_name"].as_str() == Some("")));
            assert!(!after_audit.to_string().contains("Private authored profile"));
            assert_eq!(
                call(
                    &db,
                    &admin,
                    "deletion_status",
                    &q(str_field(&op, "operation_id")),
                    "aal1"
                )
                .await?["status"],
                "completed"
            );

            checks += 1;
            println!(
                "PASS Unused invited account is fenced immediately, then only completes after native Auth absence"
            );
        }

        // Group 32
        {
            let org = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional revoked deletion')",
                q(&org)
            ))
            .await?;
            let p = plan(&db, "organisation", &org, &admin).await?;
            let op = confirm(&db, &p, &admin, &random_uuid()).await?;
            let ex = permit(&db, &op, &admin).await?;
            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&admin)
            ))
            .await?;
            expect_code(worker(&db, "apply", &key(&op, &ex)).await, "42501");
            db.sql(&format!(
                "update public.profiles set active=true where id={};update private.deletion_permits set expires_at=now()-interval '1 second' where id={}",
                q(&admin),
                q(str_field(&ex, "permit_id")),
            ))
            .await?;
            expect_code(worker(&db, "apply", &key(&op, &ex)).await, "42501");
            let renewed = permit(&db, &op, &admin).await?;
            worker(&db, "apply", &key(&op, &renewed)).await?;
            assert_eq!(
                worker(
                    &db,
                    "complete",
                    &format!("{},true,true", key(&op, &renewed))
                )
                .await?["status"],
                "completed"
            );

            checks += 1;
            println!(
                "PASS Revoked worker authority and expired permits cannot continue a confirmed operation"
            );
        }

        // Group 33
        {
            for manual_owner in [&owner, &admin] {
                let job = random_uuid();
                let claim = random_uuid();
                let other_claim = random_uuid();
                let room = random_uuid();
                let file = random_uuid();
                // Recreate a two-lecturer agreement accepted before the one-lecturer
                // rule. Only the two new-capacity guards are relaxed, and the same
                // isolated transaction restores both before any deletion RPC runs.
                db.sql(&format!(
                    "begin;
          set constraints all immediate;
          alter table public.jobs disable trigger keep_single_lecturer_capacity;
          insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,capacity,capacity_basis) values({},'Fictional historic two-lecturer job','Fictional organisation','online','filled',50,50,'EUR','fixed_total','Accepted terms',2,'per_position');
          alter table public.jobs enable trigger keep_single_lecturer_capacity;
          alter table public.job_claims disable trigger claim_capacity_guard;
          insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version) values
          ({},{},{},{},'confirmed',50,50,'EUR','fixed_total','Accepted first snapshot',1),
          ({},{},{},{},'confirmed',50,50,'EUR','fixed_total','Accepted second snapshot',1);
          alter table public.job_claims enable trigger claim_capacity_guard;
          insert into public.chat_rooms(id,job_id,kind,owner_id) values({},{},'lecturer_course',{});
          insert into public.chat_members(room_id,user_id) values({},{}),({},{}),({},{});
          insert into public.documents(id,owner_id,uploaded_by,scope,kind,room_id,original_name,mime_type,size_bytes,status,client_id) values({},{},{},'room','chat',{},'Fictional restricted room file.txt','text/plain',100,'clean',{});
          commit;",
                    q(&job),
                    q(&claim),
                    q(&job),
                    q(&owner),
                    q(&random_uuid()),
                    q(&other_claim),
                    q(&job),
                    q(&other),
                    q(&random_uuid()),
                    q(&room),
                    q(&job),
                    q(manual_owner),
                    q(&room),
                    q(&owner),
                    q(&room),
                    q(&other),
                    q(&room),
                    q(&admin),
                    q(&file),
                    q(&owner),
                    q(&owner),
                    q(&room),
                    q(&random_uuid()),
                ))
                .await?;
                assert_eq!(
                    db.actor(
                        &owner,
                        &format!("select count(*) from public.documents where id={}", q(&file))
                    )
                    .await?,
                    "1"
                );
                db.sql(&format!(
                    "insert into private.teaching_preparation(claim_id,materials_ready) values({},true)",
                    q(&claim)
                ))
                .await?;
                let assignment_plan = plan(&db, "assignment", &claim, &admin).await?;
                assert_eq!(
                    assignment_plan["counts"]["private.teaching_preparation"],
                    1
                );
                let prior: i64 = db
                    .sql(&format!(
                        "select lifecycle_version from public.jobs where id={}",
                        q(&job)
                    ))
                    .await?
                    .parse()
                    .map_err(|e| QaError::new(format!("parse prior lifecycle_version: {e}")))?;
                let op = confirm(&db, &assignment_plan, &admin, &random_uuid()).await?;
                let ex = permit(&db, &op, &admin).await?;
                worker(&db, "apply", &key(&op, &ex)).await?;
                worker(&db, "complete", &format!("{},true,true", key(&op, &ex))).await?;
                assert_eq!(
                    db.sql(&format!(
                        "select capacity from public.jobs where id={}",
                        q(&job)
                    ))
                    .await?,
                    "1"
                );
                let staffing = call(&db, &admin, "job_lifecycle", &q(&job), "aal1").await?;
                assert_eq!(staffing["confirmed_count"], 1);
                assert_eq!(staffing["open_positions"], 0);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.teaching_preparation where claim_id={}",
                        q(&claim)
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select terms from public.job_claims where id={}",
                        q(&other_claim)
                    ))
                    .await?,
                    "Accepted second snapshot"
                );
                let current: i64 = db
                    .sql(&format!(
                        "select lifecycle_version from public.jobs where id={}",
                        q(&job)
                    ))
                    .await?
                    .parse()
                    .map_err(|e| QaError::new(format!("parse lifecycle_version: {e}")))?;
                assert!(current > prior);
                assert_eq!(
                    db.actor(
                        &owner,
                        &format!(
                            "select count(*) from public.chat_rooms where id={}",
                            q(&room)
                        )
                    )
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.actor(
                        &owner,
                        &format!("select count(*) from public.documents where id={}", q(&file))
                    )
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.actor(
                        &other,
                        &format!(
                            "select count(*) from public.chat_rooms where id={}",
                            q(&room)
                        )
                    )
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.actor(
                        &other,
                        &format!("select count(*) from public.documents where id={}", q(&file))
                    )
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select owner_id from public.chat_rooms where id={}",
                        q(&room)
                    ))
                    .await?,
                    if manual_owner == &owner {
                        other.as_str()
                    } else {
                        admin.as_str()
                    }
                );
            }

            checks += 1;
            println!(
                "PASS Legacy shared-room assignment purge preserves the other accepted deal and removes no unrelated room access"
            );
        }

        // Group 34
        {
            let org = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional concurrent delete')",
                q(&org)
            ))
            .await?;
            let p = plan(&db, "organisation", &org, &admin).await?;
            let other_plan = plan(&db, "organisation", &org, &admin).await?;
            let request = random_uuid();
            let (res0, res1) = tokio::join!(
                confirm(&db, &p, &admin, &request),
                confirm(&db, &p, &admin, &request),
            );
            let r0 = res0?;
            let r1 = res1?;
            assert_eq!(r0["operation_id"], r1["operation_id"]);
            expect_code(confirm(&db, &other_plan, &admin, &random_uuid()).await, "40001");
            let ex = permit(&db, &r0, &admin).await?;
            worker(&db, "apply", &key(&r0, &ex)).await?;
            worker(&db, "complete", &format!("{},true,true", key(&r0, &ex))).await?;

            checks += 1;
            println!(
                "PASS Concurrent exact confirmations share one operation; a different plan cannot take the fenced target"
            );
        }

        // Group 35 (2 sub-checks)
        for kind in ["course_template", "course_run"] {
            let template = random_uuid();
            let run = random_uuid();
            let marker = format!("deletion_fk_{}", random_uuid());
            db.sql(&format!(
                "insert into public.course_templates(id,title) values({},'Fictional concurrent template')",
                q(&template)
            ))
            .await?;
            let target = if kind == "course_template" {
                &template
            } else {
                &run
            };
            let insert_run = format!(
                "insert into public.course_runs(id,template_id) values({},{})",
                q(&run),
                q(&template)
            );
            if kind == "course_run" {
                db.sql(&insert_run).await?;
            }
            let insert_reference = if kind == "course_template" {
                insert_run
            } else {
                format!(
                    "insert into private.support_tickets(requester_id,category,title,description,course_run_id)
                    values({},'scheduling','Independent support case','Fictional issue',{})",
                    q(&admin),
                    q(&run)
                )
            };
            let p = plan(&db, kind, target, &admin).await?;
            assert_eq!(p["can_confirm"], true);
            let writer_db = db.clone();
            let writer_sql = format!(
                "set application_name={};begin;{insert_reference};select pg_sleep(2);commit;",
                q(&marker)
            );
            let writer_handle = tokio::spawn(async move { writer_db.sql(&writer_sql).await });
            let mut waiting = false;
            for _attempt in 0..100 {
                waiting = db
                    .sql(&format!(
                        "select exists(select 1 from pg_stat_activity where application_name={} and wait_event='PgSleep')",
                        q(&marker)
                    ))
                    .await?
                    == "t";
                if waiting {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(
                waiting,
                "Writer must be inside the known uncommitted FK transaction"
            );
            let confirm_req_id = random_uuid();
            let (confirm_res, writer_join_res) =
                tokio::join!(confirm(&db, &p, &admin, &confirm_req_id), writer_handle);
            expect_code(confirm_res, "40001");
            writer_join_res.map_err(|e| QaError::new(format!("writer task failed: {e}")))??;
            let table_name = if kind == "course_template" {
                "public.course_templates"
            } else {
                "public.course_runs"
            };
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from {table_name} where id={}",
                    q(target)
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.deletion_operations where target_id={}",
                    q(target)
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!(
                "PASS An already-started foreign-key writer changes the reviewed {kind} scope before irreversible confirmation"
            );
        }

        // Group 36
        {
            let issuer = random_uuid();
            let rescuer = random_uuid();
            let org = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values({},'permanent-issuer@example.invalid'),({},'permanent-rescuer@example.invalid');
      insert into public.user_roles(user_id,role) values({},'admin'),({},'admin');
      insert into public.organisations(id,name) values({},'Fictional recoverable business target')",
                q(&issuer),
                q(&rescuer),
                q(&issuer),
                q(&rescuer),
                q(&org),
            ))
            .await?;
            let org_plan = plan(&db, "organisation", &org, &issuer).await?;
            let op = confirm(&db, &org_plan, &issuer, &random_uuid()).await?;
            let old_permit = permit(&db, &op, &issuer).await?;
            expect_code(plan(&db, "account", &issuer, &manager).await, "42501");
            let account_plan = plan(&db, "account", &issuer, &rescuer).await?;
            assert_eq!(account_plan["can_confirm"], true);
            let account_op = confirm(&db, &account_plan, &rescuer, &random_uuid()).await?;
            let account_permit = permit(&db, &account_op, &rescuer).await?;
            worker(&db, "apply", &key(&account_op, &account_permit)).await?;
            db.sql(&format!("delete from auth.users where id={}", q(&issuer)))
                .await?;
            worker(
                &db,
                "complete",
                &format!("{},true,true", key(&account_op, &account_permit)),
            )
            .await?;
            expect_code(worker(&db, "apply", &key(&op, &old_permit)).await, "42501");
            expect_code(permit(&db, &op, &manager).await, "42501");
            assert!(
                call(&db, &rescuer, "deletion_operations", "", "aal1").await?["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .any(|item| item["operation_id"] == op["operation_id"])
            );
            let recovery = permit(&db, &op, &rescuer).await?;
            assert_eq!(
                db.sql(&format!(
                    "select actor_id from private.deletion_permits where id={}",
                    q(str_field(&recovery, "permit_id"))
                ))
                .await?,
                rescuer
            );
            worker(&db, "apply", &key(&op, &recovery)).await?;
            worker(
                &db,
                "complete",
                &format!("{},true,true", key(&op, &recovery)),
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select actor_id from public.audit_events where action='resource.deletion.completed' and resource_id={}",
                    q(&org)
                ))
                .await?,
                rescuer
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from auth.users where id={}",
                    q(&issuer)
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!(
                "PASS Qualified business recovery binds a fresh executor after the initiating account is permanently deleted"
            );
        }

        // Group 37
        {
            let personal = random_uuid();
            let event = random_uuid();
            db.sql(&format!(
                "insert into auth.users(id,email) values({},'permanent-private-owner@example.invalid');insert into public.user_roles(user_id,role) values({},'lecturer');
      insert into public.personal_events(id,user_id,title,starts_at,ends_at) values({},{},'Private pending event',now()+interval '10 days',now()+interval '11 days')",
                q(&personal),
                q(&personal),
                q(&event),
                q(&personal),
            ))
            .await?;
            let event_plan = plan(&db, "personal_event", &event, &personal).await?;
            let op = confirm(&db, &event_plan, &personal, &random_uuid()).await?;
            assert!(
                !call(&db, &admin, "deletion_operations", "", "aal1").await?["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .any(|item| item["operation_id"] == op["operation_id"])
            );
            expect_code(permit(&db, &op, &admin).await, "42501");
            let account_plan = plan(&db, "account", &personal, &admin).await?;
            assert_eq!(account_plan["can_confirm"], false);
            assert!(has_blocker_kind(
                &account_plan,
                "pending_personal_deletions"
            ));
            expect_code(
                confirm(&db, &account_plan, &admin, &random_uuid()).await,
                "23503",
            );
            let ex = permit(&db, &op, &personal).await?;
            worker(&db, "apply", &key(&op, &ex)).await?;
            worker(&db, "complete", &format!("{},true,true", key(&op, &ex))).await?;
            assert_eq!(
                plan(&db, "account", &personal, &admin).await?["can_confirm"],
                true
            );

            checks += 1;
            println!(
                "PASS Private owner operations stay private and prevent deleting their actor while unfinished"
            );
        }

        // Group 38
        {
            let target = random_uuid();
            let secret = "Private details are not searchable or projected";
            let business = [
                "account",
                "job",
                "assignment",
                "organisation",
                "organisation_contact",
                "course_template",
                "course_run",
                "course_session",
                "topic",
                "building_block",
                "announcement",
                "global_event",
            ];
            let private_kinds = [
                "document",
                "personal_event",
                "availability",
                "saved_job_view",
                "chat_room",
                "message",
                "contract",
                "invoice",
                "payment",
                "resource_comment",
                "wiki_page",
                "forum_thread",
                "forum_post",
                "course_review",
            ];
            let mut visible = BTreeSet::new();
            let mut hidden = BTreeSet::new();
            for kind in business.iter().chain(private_kinds.iter()) {
                for action in ["resource.deletion.confirmed", "resource.deletion.completed"] {
                    let id = random_uuid();
                    if business.contains(kind) {
                        visible.insert(id.clone());
                    } else {
                        hidden.insert(id.clone());
                    }
                    let details = json!({ "kind": kind, "secret": secret }).to_string();
                    db.sql(&format!(
                        "insert into public.audit_events(id,actor_id,action,resource_id,details) values({},{},{},{},{}::jsonb)",
                        q(&id),
                        q(&owner),
                        q(action),
                        q(&target),
                        q(&details),
                    ))
                    .await?;
                }
            }
            let assignment_audit = random_uuid();
            visible.insert(assignment_audit.clone());
            db.sql(&format!(
                "insert into public.audit_events(id,actor_id,action,resource_id) values({},{},'assignment.deletion.applied',{})",
                q(&assignment_audit),
                q(&admin),
                q(&target),
            ))
            .await?;
            let result = call(
                &db,
                &admin,
                "admin_audit_events",
                &format!("null,null,'',{},null,null,100", q(&target)),
                "aal1",
            )
            .await?;
            let returned_ids: BTreeSet<String> = result["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|item| str_field(item, "id").to_owned())
                .collect();
            assert_eq!(returned_ids, visible);
            assert!(
                !result["items"]
                    .as_array()
                    .expect("items")
                    .iter()
                    .any(|item| hidden.contains(str_field(item, "id")))
            );
            assert!(has_string(
                &result["actions"],
                "resource.deletion.completed"
            ));
            assert!(!result.to_string().contains(secret));
            assert_eq!(
                call(
                    &db,
                    &admin,
                    "admin_audit_events",
                    &format!("null,null,'',{},null,null,100", q(secret)),
                    "aal1",
                )
                .await?["items"]
                    .as_array()
                    .expect("items")
                    .len(),
                0
            );
            expect_code(
                call(&db, &owner, "admin_audit_events", "", "aal1").await,
                "42501",
            );

            checks += 1;
            println!(
                "PASS Curated business deletion audit is visible without leaking private deletion activity or details"
            );
        }

        // Group 39
        {
            let invoice = random_uuid();
            let file = call(
                &db,
                &owner,
                "reserve_document",
                &format!(
                    "'Fictional payment invoice.pdf','application/pdf',100,'personal','invoice',null,null,{},null,null",
                    q(&random_uuid())
                ),
                "aal1",
            )
            .await?;
            let file_ver_id = str_field(&file, "version_id");
            let file_doc_id = str_field(&file, "document_id");
            let invoice_number = format!("Fictional-{invoice}");
            db.sql(&format!(
                "update public.document_versions set status='clean',sha256=repeat('b',64) where id={};update public.documents set status='clean' where id={};
      insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,status,client_id) values({},{},{},current_date,current_date+30,'EUR',100,{},'approved',{})",
                q(file_ver_id),
                q(file_doc_id),
                q(&invoice),
                q(&owner),
                q(&invoice_number),
                q(file_ver_id),
                q(&random_uuid()),
            ))
            .await?;
            let payment = db
                .actor_with_aal(
                    &admin,
                    "aal1",
                    &format!(
                        "select public.record_invoice_payment({},40,now(),'Fictional partial payment',{})",
                        q(&invoice),
                        q(&random_uuid()),
                    ),
                )
                .await?;
            let financial_state = || {
                let db = db.clone();
                let invoice = invoice.clone();
                async move {
                    db.sql_json(&format!(
                        "select jsonb_build_object('paid_amount',coalesce((select sum(amount) from public.payment_records where invoice_id=i.id and voided_at is null),0),'balance',i.total_amount-coalesce((select sum(amount) from public.payment_records where invoice_id=i.id and voided_at is null),0),'status',i.status,'payments',(select jsonb_agg(to_jsonb(p) order by p.id) from public.payment_records p where p.invoice_id=i.id)) from public.invoices i where i.id={}",
                        q(&invoice)
                    ))
                    .await
                }
            };
            let before = financial_state().await?;
            assert_eq!(before["paid_amount"].as_f64(), Some(40.0));
            assert_eq!(before["balance"].as_f64(), Some(60.0));
            let p = plan(&db, "payment", &payment, &admin).await?;
            assert_eq!(p["can_confirm"], false);
            assert!(has_blocker_kind(&p, "protected_payment_history"));
            expect_code(confirm(&db, &p, &admin, &random_uuid()).await, "23503");
            assert_eq!(financial_state().await?, before);
            db.actor_with_aal(
                &admin,
                "aal1",
                &format!(
                    "select public.void_invoice_payment({},'Fictional corrected tracking entry')",
                    q(&payment)
                ),
            )
            .await?;
            let after = financial_state().await?;
            assert_eq!(after["paid_amount"].as_f64(), Some(0.0));
            assert_eq!(after["balance"].as_f64(), Some(100.0));
            let payments = after["payments"].as_array().expect("payments array");
            assert_eq!(payments.len(), 1);
            assert_ne!(payments[0]["voided_at"], Value::Null);
            let voided = plan(&db, "payment", &payment, &admin).await?;
            assert_eq!(voided["can_confirm"], false);
            expect_code(confirm(&db, &voided, &admin, &random_uuid()).await, "23503");
            assert_eq!(financial_state().await?, after);

            checks += 1;
            println!(
                "PASS Booked and voided payments cannot be purged or change invoice balances; audited void remains available"
            );
        }

        // Group 40
        {
            let subject = random_uuid();
            let template = random_uuid();
            let run = random_uuid();
            let org = random_uuid();
            let job = random_uuid();
            let notification = random_uuid();
            let other_notification = random_uuid();
            let subscription = random_uuid();
            let email = random_uuid();
            let push = random_uuid();
            let resource = random_uuid();
            let push_endpoint = format!("https://push.example.invalid/{subscription}");
            db.sql(&format!(
                "insert into auth.users(id,email) values({},'permanent-housekeeping@example.invalid');insert into public.user_roles(user_id,role) values({},'lecturer');
      insert into public.organisations(id,name) values({},'Fictional housekeeping organisation');
      insert into public.course_templates(id,title) values({},'Fictional housekeeping course');
      insert into public.course_runs(id,template_id,organisation_id) values({},{},{});
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},'Fictional unrelated interest','Fictional organisation','online','draft',10,10,'EUR','fixed_total','Fictional terms');
      insert into private.job_waitlist(job_id,user_id) values({},{}),({},{});
      insert into private.dashboard_preferences(user_id) values({});
      insert into private.staff_contact_visibility(user_id) values({});
      insert into private.personal_favourites(user_id,kind,resource_id) values({},'organisation',{});
      insert into private.calendar_subscriptions(user_id,label,token_hash,client_id) values({},'Fictional private subscription',md5({})||md5({}),{});
      insert into private.course_notebooks(run_id,user_id,body) values({},{},'Target private notebook'),({},{},'Other private notebook must remain');
      insert into public.notifications(id,user_id,kind,resource_id) values({},{},'claim_confirmed',{}),({},{},'claim_confirmed',{});
      insert into private.push_subscriptions(id,user_id,endpoint,p256dh,auth_secret,device_token,label) values({},{},{},'fictional-public-key','fictional-private-secret',{},'Fictional device');
      insert into private.notification_email_outbox(id,notification_id,occurrence_at) values({},{},now());
      insert into private.notification_push_outbox(id,notification_id,subscription_id,occurrence_at) values({},{},{},now())",
                q(&subject),
                q(&subject),
                q(&org),
                q(&template),
                q(&run),
                q(&template),
                q(&org),
                q(&job),
                q(&job),
                q(&subject),
                q(&job),
                q(&other),
                q(&subject),
                q(&subject),
                q(&subject),
                q(&org),
                q(&subject),
                q(&random_uuid()),
                q(&random_uuid()),
                q(&random_uuid()),
                q(&run),
                q(&subject),
                q(&run),
                q(&other),
                q(&notification),
                q(&subject),
                q(&random_uuid()),
                q(&other_notification),
                q(&other),
                q(&random_uuid()),
                q(&subscription),
                q(&subject),
                q(&push_endpoint),
                q(&random_uuid()),
                q(&email),
                q(&notification),
                q(&push),
                q(&other_notification),
                q(&subscription),
            ))
            .await?;
            let shared = reserve(Some(&admin), None).await?;
            let shared_ver_id = str_field(&shared, "version_id");
            let shared_doc_id = str_field(&shared, "document_id");
            db.sql(&format!(
                "update public.document_versions set status='clean',sha256=repeat('c',64) where id={};update public.documents set status='clean' where id={};
      insert into private.course_resources(id,run_id,version_id,audience,category,created_by) values({},{},{},'all','material',{});
      insert into private.course_resource_acknowledgements(resource_id,user_id) values({},{}),({},{})",
                q(shared_ver_id),
                q(shared_doc_id),
                q(&resource),
                q(&run),
                q(shared_ver_id),
                q(&admin),
                q(&resource),
                q(&subject),
                q(&resource),
                q(&other),
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.delivery_preferences where user_id={}",
                    q(&subject)
                ))
                .await?,
                "1",
                "Accepted initializer creates preferences for every new profile"
            );
            let p = plan(&db, "account", &subject, &admin).await?;
            assert_eq!(p["can_confirm"], true);
            for table in [
                "delivery_preferences",
                "dashboard_preferences",
                "staff_contact_visibility",
                "calendar_subscriptions",
                "push_subscriptions",
                "personal_favourites",
                "job_waitlist",
                "course_notebooks",
                "course_resource_acknowledgements",
                "notification_email_outbox",
                "notification_push_outbox",
            ] {
                assert_eq!(p["counts"][format!("private.{table}")], 1, "{table}");
            }
            let p_str = p.to_string();
            assert!(!p_str.contains("Target private notebook"));
            assert!(!p_str.contains("fictional-private-secret"));
            let op = confirm(&db, &p, &admin, &random_uuid()).await?;
            let ex = permit(&db, &op, &admin).await?;
            worker(&db, "apply", &key(&op, &ex)).await?;
            db.sql(&format!("delete from auth.users where id={}", q(&subject)))
                .await?;
            worker(&db, "complete", &format!("{},true,true", key(&op, &ex))).await?;
            for table in [
                "delivery_preferences",
                "dashboard_preferences",
                "staff_contact_visibility",
                "calendar_subscriptions",
                "push_subscriptions",
                "personal_favourites",
                "job_waitlist",
                "course_notebooks",
                "course_resource_acknowledgements",
            ] {
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.{table} where user_id={}",
                        q(&subject)
                    ))
                    .await?,
                    "0",
                    "{table}"
                );
            }
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.notification_email_outbox where id={}",
                    q(&email)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.notification_push_outbox where id={}",
                    q(&push)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select body from private.course_notebooks where run_id={} and user_id={}",
                    q(&run),
                    q(&other),
                ))
                .await?,
                "Other private notebook must remain"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.course_resource_acknowledgements where resource_id={} and user_id={}",
                    q(&resource),
                    q(&other),
                ))
                .await?,
                "1"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.notifications where id={}",
                    q(&other_notification)
                ))
                .await?,
                "1"
            );
            let shared_plan = plan(&db, "document", shared_doc_id, &admin).await?;
            assert_eq!(shared_plan["can_confirm"], false);
            assert!(has_blocker_kind(&shared_plan, "private.course_resources"));
            expect_code(
                confirm(&db, &shared_plan, &admin, &random_uuid()).await,
                "23503",
            );

            checks += 1;
            println!(
                "PASS Accepted profile housekeeping and own notebooks purge without touching another user or shared file"
            );
        }

        // Group 41
        {
            let subject = random_uuid();
            let notification = random_uuid();
            let subscription = random_uuid();
            let email = random_uuid();
            let push = random_uuid();
            let push_endpoint = format!("https://push.example.invalid/{subscription}");
            db.sql(&format!(
                "insert into auth.users(id,email) values({},'permanent-delivery-barrier@example.invalid');insert into public.user_roles(user_id,role) values({},'lecturer');
      insert into public.notifications(id,user_id,kind,resource_id) values({},{},'claim_confirmed',{});
      insert into private.push_subscriptions(id,user_id,endpoint,p256dh,auth_secret,device_token,label) values({},{},{},'fictional-public-key','fictional-private-secret',{},'Fictional device');
      insert into private.notification_email_outbox(id,notification_id,occurrence_at) values({},{},now());
      insert into private.notification_push_outbox(id,notification_id,subscription_id,occurrence_at) values({},{},{},now())",
                q(&subject),
                q(&subject),
                q(&notification),
                q(&subject),
                q(&random_uuid()),
                q(&subscription),
                q(&subject),
                q(&push_endpoint),
                q(&random_uuid()),
                q(&email),
                q(&notification),
                q(&push),
                q(&notification),
                q(&subscription),
            ))
            .await?;
            for state in ["leased", "sending", "uncertain"] {
                db.sql(&format!(
                    "update private.notification_email_outbox set state={},lease_until=now()-interval '1 day',lease_token={} where id={};
        update private.notification_push_outbox set state={},lease_until=now()-interval '1 day',lease_token={} where id={}",
                    q(state),
                    q(&random_uuid()),
                    q(&email),
                    q(state),
                    q(&random_uuid()),
                    q(&push),
                ))
                .await?;
                let p = plan(&db, "account", &subject, &admin).await?;
                assert_eq!(p["can_confirm"], false);
                let delivery_blocker = p["blockers"]
                    .as_array()
                    .expect("blockers")
                    .iter()
                    .find(|item| item["kind"].as_str() == Some("pending_external_deliveries"))
                    .expect("pending_external_deliveries blocker");
                assert_eq!(delivery_blocker["count"], 2);
                expect_code(confirm(&db, &p, &admin, &random_uuid()).await, "23503");
                assert_eq!(
                    db.sql(&format!(
                        "select active from public.profiles where id={}",
                        q(&subject)
                    ))
                    .await?,
                    "t"
                );
            }
            db.sql(&format!(
                "update private.notification_email_outbox set state='accepted',lease_until=null where id={};update private.notification_push_outbox set state='pending',lease_until=null where id={}",
                q(&email),
                q(&push),
            ))
            .await?;
            let acct_plan = plan(&db, "account", &subject, &admin).await?;
            let op = confirm(&db, &acct_plan, &admin, &random_uuid()).await?;
            let ex = permit(&db, &op, &admin).await?;
            expect_code(
                db.sql(&format!(
                    "update private.notification_push_outbox set state='leased' where id={}",
                    q(&push)
                ))
                .await,
                "55000",
            );
            worker(&db, "apply", &key(&op, &ex)).await?;
            db.sql(&format!("delete from auth.users where id={}", q(&subject)))
                .await?;
            worker(&db, "complete", &format!("{},true,true", key(&op, &ex))).await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.notification_push_outbox where id={}",
                    q(&push)
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!(
                "PASS Leased, sending and uncertain external deliveries block account purge even after lease expiry"
            );
        }

        // Group 42
        {
            let job = random_uuid();
            let org = random_uuid();
            let request = random_uuid();
            let notification = random_uuid();
            let email = random_uuid();
            db.sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional request deletion organisation');
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},'Fictional unaccepted job','Fictional organisation','online','draft',10,10,'EUR','fixed_total','Fictional terms');
      insert into private.job_waitlist(job_id,user_id) values({},{}),({},{});
      insert into private.client_course_requests(id,organisation_id,requested_by,client_id,payload,job_id,status) values({},{},{},{},'{{}}',{},'published');
      insert into private.client_request_briefs(request_id,content) values({},'{{\"description\":\"Fictional authored brief\"}}');
      insert into public.notifications(id,user_id,kind,resource_id) values({},{},'job_waitlist_available',{});
      insert into private.notification_email_outbox(id,notification_id,occurrence_at,state,lease_until) values({},{},now(),'sending',now()-interval '1 day')",
                q(&org),
                q(&job),
                q(&job),
                q(&owner),
                q(&job),
                q(&other),
                q(&request),
                q(&org),
                q(&owner),
                q(&random_uuid()),
                q(&job),
                q(&request),
                q(&notification),
                q(&other),
                q(&job),
                q(&email),
                q(&notification),
            ))
            .await?;
            let blocked = plan(&db, "job", &job, &admin).await?;
            assert_eq!(blocked["can_confirm"], false);
            assert!(has_blocker_kind(&blocked, "pending_external_deliveries"));
            expect_code(confirm(&db, &blocked, &admin, &random_uuid()).await, "23503");
            db.sql(&format!(
                "update private.notification_email_outbox set state='accepted',lease_until=null where id={}",
                q(&email)
            ))
            .await?;
            let p = plan(&db, "job", &job, &admin).await?;
            assert_eq!(p["can_confirm"], true);
            assert_eq!(p["counts"]["private.job_waitlist"], 2);
            assert_eq!(p["counts"]["private.client_request_briefs"], 1);
            assert!(
                p["counts"]["private.client_request_revisions"]
                    .as_i64()
                    .unwrap_or(0)
                    >= 2
            );
            assert_eq!(p["counts"]["private.notification_email_outbox"], 1);
            let op = confirm(&db, &p, &admin, &random_uuid()).await?;
            let ex = permit(&db, &op, &admin).await?;
            worker(&db, "apply", &key(&op, &ex)).await?;
            worker(&db, "complete", &format!("{},true,true", key(&op, &ex))).await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.job_waitlist where job_id={}",
                    q(&job)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.client_request_briefs where request_id={}",
                    q(&request)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.client_request_revisions where request_id={}",
                    q(&request)
                ))
                .await?,
                "0"
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.notification_email_outbox where id={}",
                    q(&email)
                ))
                .await?,
                "0"
            );

            checks += 1;
            println!(
                "PASS Unaccepted jobs own waitlists, client brief history and exact inbox deliveries; active job delivery blocks confirmation"
            );
        }

        // Group 43
        {
            let job = random_uuid();
            let claim = random_uuid();
            let session = random_uuid();
            let timesheet = random_uuid();
            let creator = random_uuid();
            let task = random_uuid();
            db.sql(&format!(
                "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({},'Fictional evidenced job','Fictional organisation','online','filled',10,10,'EUR','fixed_total','Fictional terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version) values({},{},{},{},'confirmed',10,10,'EUR','fixed_total','Accepted evidenced work',1);
      insert into public.assignment_sessions(id,claim_id,lecturer_id,starts_at,ends_at) values({},{},{},'2020-01-01T10:00:00Z','2020-01-01T11:00:00Z');
      insert into private.teaching_preparation(claim_id) values({});
      insert into private.teaching_timesheets(id,session_id,lecturer_id,starts_at,ends_at,state,note) values({},{},{},'2020-01-01T10:00:00Z','2020-01-01T11:00:00Z','submitted','Fictional retained teaching evidence');
      insert into auth.users(id,email) values({},'permanent-shared-task-creator@example.invalid');insert into public.user_roles(user_id,role) values({},'management');
      insert into private.work_tasks(id,creator_id,assignee_id,scope,title,client_id,request_payload) values({},{},{},'operations','Fictional shared task',{},'{{}}')",
                q(&job),
                q(&claim),
                q(&job),
                q(&owner),
                q(&random_uuid()),
                q(&session),
                q(&claim),
                q(&owner),
                q(&claim),
                q(&timesheet),
                q(&session),
                q(&owner),
                q(&creator),
                q(&creator),
                q(&task),
                q(&creator),
                q(&other),
                q(&random_uuid()),
            ))
            .await?;
            let before = db
                .sql(&format!(
                    "select to_jsonb(t) from private.teaching_timesheets t where id={}",
                    q(&timesheet)
                ))
                .await?;
            let p = plan(&db, "assignment", &claim, &admin).await?;
            assert_eq!(p["can_confirm"], false);
            assert!(has_blocker_kind(&p, "private.teaching_timesheets"));
            expect_code(confirm(&db, &p, &admin, &random_uuid()).await, "23503");
            assert_eq!(
                db.sql(&format!(
                    "select to_jsonb(t) from private.teaching_timesheets t where id={}",
                    q(&timesheet)
                ))
                .await?,
                before
            );
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.teaching_preparation where claim_id={}",
                    q(&claim)
                ))
                .await?,
                "1"
            );
            let account = plan(&db, "account", &creator, &admin).await?;
            assert_eq!(account["can_confirm"], false);
            assert!(has_blocker_kind(&account, "private.work_tasks"));
            expect_code(confirm(&db, &account, &admin, &random_uuid()).await, "23503");
            assert_eq!(
                db.sql(&format!(
                    "select title from private.work_tasks where id={}",
                    q(&task)
                ))
                .await?,
                "Fictional shared task"
            );

            checks += 1;
            println!(
                "PASS Timesheet evidence and shared operations tasks remain explicit blockers rather than cascading through claims or accounts"
            );
        }

        println!("PASS all {checks} permanent-deletion database groups");
        Ok(())
    })
    .await
    .expect("db_permanent_deletion failed");
}

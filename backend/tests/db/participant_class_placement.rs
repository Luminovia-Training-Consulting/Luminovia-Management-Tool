//! Ported from `scripts/participant-class-placement-db-tests.mjs`.
//! Real PostgreSQL proof for delegated company/class placement and consent.

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn test_email(id: &str) -> String {
    format!("{id}@example.invalid")
}

async fn call_rpc(db: &TestDatabase, who: &str, expression: &str) -> Result<Value, QaError> {
    db.actor_json(who, &format!("select {expression}")).await
}

async fn service_sql(db: &TestDatabase, statement: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin;set local role service_role;set local request.jwt.claim.role = 'service_role';{statement};commit;"
    ))
    .await
}

async fn membership(db: &TestDatabase, org: &str, id: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select to_jsonb(m) from private.company_participant_memberships m\n      where user_id={} and organisation_id={}",
        q(id),
        q(org),
    ))
    .await
}

async fn accept_invitation(db: &TestDatabase, org: &str, id: &str) -> Result<(), QaError> {
    let row = membership(db, org, id).await?;
    assert_eq!(row["status"], "pending");
    let version = row["version"].as_i64().expect("membership version");
    let res = call_rpc(
        db,
        id,
        &format!(
            "public.accept_company_participant_invitation({},{version},{})",
            q(org),
            q(&random_uuid()),
        ),
    )
    .await?;
    assert_eq!(res["status"], "accepted");
    Ok(())
}

async fn assign_role(
    db: &TestDatabase,
    org: &str,
    who: &str,
    target: &str,
    class_id: &str,
) -> Result<Value, QaError> {
    call_rpc(
        db,
        who,
        &format!(
            "public.set_roles_with_participant_company({},array['participant'],{},{},null)",
            q(target),
            q(org),
            q(class_id),
        ),
    )
    .await
}

async fn select_class(
    db: &TestDatabase,
    org: &str,
    who: &str,
    target: &str,
    class_id: Option<&str>,
    version: i64,
) -> Result<String, QaError> {
    let class_sql = match class_id {
        Some(id) => q(id),
        None => "null".to_owned(),
    };
    db.actor(
        who,
        &format!(
            "select public.set_company_participant_class({},{},{class_sql},{version})",
            q(org),
            q(target),
        ),
    )
    .await
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected failure matching {pattern}"));
    assert!(
        err.matches(pattern),
        "expected error matching '{pattern}', got: {err}"
    );
}

#[tokio::test]
async fn db_participant_class_placement() {
    if !qa::require_portal_test_mode("db_participant_class_placement") {
        return;
    }

    with_default_test_database("participant_class_placement", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let company = random_uuid();
        let outsider = random_uuid();
        let learner = random_uuid();
        let guest = random_uuid();
        let new_user = random_uuid();
        let org = random_uuid();
        let foreign = random_uuid();
        let first = random_uuid();
        let second = random_uuid();
        let foreign_class = random_uuid();

        let people = [
            (&admin, "admin"),
            (&manager, "management"),
            (&company, "client"),
            (&outsider, "client"),
            (&learner, "participant"),
            (&guest, "guest"),
        ];
        let users_values = people
            .iter()
            .map(|&(id, _)| format!("({},{},now())", q(id), q(&test_email(id))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = people
            .iter()
            .map(|&(id, role)| format!("({},{})", q(id), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at)\n    values {users_values};\n    insert into public.user_roles(user_id,role)\n    values {roles_values};\n    insert into public.organisations(id,name) values\n      ({},'Fictional participant class company'),({},'Fictional other company');\n    insert into public.client_organisation_memberships(user_id,organisation_id)\n      values ({},{}),({},{});\n    insert into private.course_classes(id,organisation_id,name) values\n      ({}, {},'Class A'),({}, {},'Class B'),({}, {},'Foreign class');",
            q(&org),
            q(&foreign),
            q(&company),
            q(&org),
            q(&outsider),
            q(&foreign),
            q(&first),
            q(&org),
            q(&second),
            q(&org),
            q(&foreign_class),
            q(&foreign),
        ))
        .await?;

        call_rpc(
            &db,
            &admin,
            &format!(
                "public.set_company_premium({},true,0,{})",
                q(&org),
                q(&random_uuid()),
            ),
        )
        .await?;

        assert_err_matches(
            assign_role(&db, &org, &manager, &guest, &foreign_class).await,
            "42501",
        );
        assert_eq!(
            db.sql(&format!(
                "select role from public.user_roles where user_id={}",
                q(&guest)
            ))
            .await?,
            "guest"
        );
        assert_err_matches(
            assign_role(&db, &org, &company, &guest, &first).await,
            "42501",
        );
        assign_role(&db, &org, &manager, &guest, &first).await?;
        assert_eq!(
            membership(&db, &org, &guest).await?["class_id"],
            first.as_str()
        );
        accept_invitation(&db, &org, &guest).await?;

        let version = membership(&db, &org, &guest).await?["version"]
            .as_i64()
            .expect("guest membership version");
        assert_err_matches(
            select_class(&db, &org, &company, &guest, Some(&foreign_class), version).await,
            "42501",
        );
        assert_err_matches(
            select_class(&db, &org, &outsider, &guest, Some(&second), version).await,
            "42501",
        );
        assert_err_matches(
            select_class(&db, &org, &company, &learner, Some(&second), version).await,
            "42501",
        );
        select_class(&db, &org, &company, &guest, Some(&second), version).await?;
        assert_err_matches(
            select_class(&db, &org, &company, &guest, Some(&first), version).await,
            "PT409",
        );
        let roster = call_rpc(
            &db,
            &company,
            &format!("public.company_participants({})", q(&org)),
        )
        .await?;
        assert_eq!(roster[0]["class_name"], "Class B");
        assert_eq!(roster[0]["class_id"], second.as_str());
        select_class(&db, &org, &manager, &guest, None, version + 1).await?;
        assert_eq!(
            membership(&db, &org, &guest).await?["class_id"],
            Value::Null
        );

        let registration_key = random_uuid();
        let register = |class_id: &str| {
            let db = db.clone();
            let manager = manager.clone();
            let new_user_email = test_email(&new_user);
            let org = org.clone();
            let class_id = class_id.to_owned();
            let registration_key = registration_key.clone();
            async move {
                call_rpc(
                    &db,
                    &manager,
                    &format!(
                        "public.reserve_participant_account_creation({},'Fictional learner',{},{},{})",
                        q(&new_user_email),
                        q(&org),
                        q(&class_id),
                        q(&registration_key),
                    ),
                )
                .await
            }
        };
        let reserved = register(&first).await?;
        assert_eq!(reserved["status"], "reserved");
        assert_err_matches(register(&second).await, "40001");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({},{},now())",
            q(&new_user),
            q(&test_email(&new_user)),
        ))
        .await?;
        let creation_id = reserved["creation_id"].as_str().expect("creation_id");
        service_sql(
            &db,
            &format!(
                "select public.complete_account_creation({},{},true)",
                q(creation_id),
                q(&new_user),
            ),
        )
        .await?;
        assert_eq!(register(&first).await?["status"], "created");
        assert_eq!(
            membership(&db, &org, &new_user).await?["class_id"],
            first.as_str()
        );
        accept_invitation(&db, &org, &new_user).await?;

        let invited = random_uuid();
        let invitation_key = random_uuid();
        let reserve_invite = |who: &str, class_id: &str| {
            let db = db.clone();
            let who = who.to_owned();
            let org = org.clone();
            let invited_email = test_email(&invited);
            let invitation_key = invitation_key.clone();
            let class_id = class_id.to_owned();
            async move {
                call_rpc(
                    &db,
                    &who,
                    &format!(
                        "public.reserve_class_participant_invitation({},{},'Fictional invitation',{},{})",
                        q(&org),
                        q(&invited_email),
                        q(&invitation_key),
                        q(&class_id),
                    ),
                )
                .await
            }
        };
        assert_err_matches(reserve_invite(&outsider, &second).await, "42501");
        assert_err_matches(reserve_invite(&company, &foreign_class).await, "42501");
        let dispatch = reserve_invite(&company, &second).await?;
        assert_eq!(dispatch["status"], "requested");
        assert_eq!(reserve_invite(&company, &second).await?, dispatch);
        assert_err_matches(reserve_invite(&company, &first).await, "40001");
        let dispatch_request_id = dispatch["request_id"].as_str().expect("request_id");
        let invitation_raw = service_sql(
            &db,
            &format!(
                "select public.claim_company_participant_invitation({})",
                q(dispatch_request_id),
            ),
        )
        .await?;
        let invitation: Value = serde_json::from_str(&invitation_raw)?;
        assert_eq!(invitation["deliver"], true);
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({},{},now())",
            q(&invited),
            q(&test_email(&invited)),
        ))
        .await?;
        let invitation_id = invitation["invitation_id"].as_str().expect("invitation_id");
        service_sql(
            &db,
            &format!(
                "select public.complete_account_invitation({},{},'Fictional learner',true)",
                q(invitation_id),
                q(&invited),
            ),
        )
        .await?;
        assert_eq!(
            membership(&db, &org, &invited).await?["class_id"],
            second.as_str()
        );
        accept_invitation(&db, &org, &invited).await?;
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_enrolments where user_id in({},{},{})",
                q(&guest),
                q(&new_user),
                q(&invited),
            ))
            .await?,
            "0"
        );

        let invited_version = membership(&db, &org, &invited).await?["version"]
            .as_i64()
            .expect("invited membership version");
        call_rpc(
            &db,
            &company,
            &format!(
                "public.remove_company_participant({},{},{invited_version},{})",
                q(&org),
                q(&invited),
                q(&random_uuid()),
            ),
        )
        .await?;
        assert_eq!(
            membership(&db, &org, &invited).await?["class_id"],
            Value::Null
        );
        assert_err_matches(
            select_class(
                &db,
                &org,
                &company,
                &invited,
                Some(&second),
                invited_version + 1,
            )
            .await,
            "42501",
        );

        let reviewed = random_uuid();
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values({},{},now());\n    insert into public.user_roles(user_id,role) values({},'lecturer'),({},'participant');",
            q(&reviewed),
            q(&test_email(&reviewed)),
            q(&reviewed),
            q(&reviewed),
        ))
        .await?;
        let reviewed_placement = |expected: &str| {
            let db = db.clone();
            let manager = manager.clone();
            let reviewed = reviewed.clone();
            let org = org.clone();
            let first = first.clone();
            let expected = expected.to_owned();
            async move {
                call_rpc(
                    &db,
                    &manager,
                    &format!(
                        "public.set_account_roles_checked({},array['participant'],{expected},null,{},{})",
                        q(&reviewed),
                        q(&org),
                        q(&first),
                    ),
                )
                .await
            }
        };
        assert_err_matches(reviewed_placement("array['lecturer']").await, "PT409");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_participant_memberships\n    where user_id={} and organisation_id={}",
                q(&reviewed),
                q(&org),
            ))
            .await?,
            "0"
        );
        assert_eq!(
            reviewed_placement("array['lecturer','participant']").await?["roles"],
            json!(["participant"])
        );
        assert_eq!(
            membership(&db, &org, &reviewed).await?["class_id"],
            first.as_str()
        );
        assert_eq!(
            membership(&db, &org, &reviewed).await?["status"],
            "pending"
        );

        println!(
            "PASS manager placement, company invitation, consent, stale writes, revocation and cross-company class denial."
        );
        Ok(())
    })
    .await
    .expect("db_participant_class_placement failed");
}

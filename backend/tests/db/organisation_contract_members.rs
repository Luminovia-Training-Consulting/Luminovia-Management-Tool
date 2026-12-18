//! Ported from `scripts/organisation-contract-members-db-tests.mjs`.
//! Verify that company contract RPCs grant only the active member's own organisation.

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

fn assert_sql_state(err: &QaError, code: &str) {
    assert!(
        err.sqlstate.as_deref() == Some(code) || err.matches(code),
        "expected SQLSTATE {code}, got: {err}"
    );
}

fn parse_json_or_null(raw: &str) -> Result<Value, QaError> {
    if raw.trim().is_empty() {
        Ok(Value::Null)
    } else {
        Ok(serde_json::from_str(raw.trim())?)
    }
}

async fn read(db: &TestDatabase, who: &str, call: &str) -> Result<Value, QaError> {
    let raw = db.actor(who, &format!("select {call}")).await?;
    parse_json_or_null(&raw)
}

async fn reserve(
    db: &TestDatabase,
    who: &str,
    org: &str,
    client_id: &str,
) -> Result<Value, QaError> {
    read(
        db,
        who,
        &format!(
            "public.reserve_organisation_contract({},'Fictional agreement.pdf',120,{},{})",
            q(org),
            q(client_id),
            q(&"a".repeat(64)),
        ),
    )
    .await
}

fn status_call(org: &str, doc: &str, version: &str) -> String {
    format!(
        "public.organisation_contract_upload_status({},{},{})",
        q(org),
        q(doc),
        q(version)
    )
}

fn listing_call(org: &str) -> String {
    format!("public.organisation_contracts({})", q(org))
}

fn download_call(org: &str, doc: &str) -> String {
    format!(
        "public.organisation_contract_download({},{})",
        q(org),
        q(doc)
    )
}

async fn service(db: &TestDatabase, statement: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "begin; set local role service_role; {statement}; commit;"
    ))
    .await
}

async fn begin_scan(db: &TestDatabase, doc: &str, version: &str) -> Result<String, QaError> {
    let lease = service(
        db,
        &format!(
            "select public.deletion_upload_begin({},{})",
            q(doc),
            q(version)
        ),
    )
    .await?;
    service(
        db,
        &format!(
            "update public.document_versions set status='scanning' where id={};\n      update public.documents set status='scanning' where id={}",
            q(version),
            q(doc)
        ),
    )
    .await?;
    Ok(lease)
}

async fn finish_scan(
    db: &TestDatabase,
    doc: &str,
    version: &str,
    lease: &str,
) -> Result<String, QaError> {
    service(
        db,
        &format!(
            "select public.complete_document_upload({},{},{},{},'Luminovia file format validation v1')",
            q(doc),
            q(version),
            q(lease),
            q(&"a".repeat(64)),
        ),
    )
    .await
}

#[tokio::test]
async fn db_organisation_contract_members() {
    if !qa::require_portal_test_mode("db_organisation_contract_members") {
        return;
    }

    let container = std::env::var("PORTAL_DB_CONTAINER").unwrap_or_default();
    let container_ok = container
        .strip_prefix("supabase_db_luminovia-portal-test-")
        .is_some_and(|hex| {
            (hex.len() == 8 || hex.len() == 32)
                && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        });
    assert!(
        container_ok,
        "Use the canonical runtime or PR SQL test container."
    );

    with_default_test_database("org_contract_members", |db| async move {
        let company = random_uuid();
        let other_company = random_uuid();
        let member = random_uuid();
        let other_member = random_uuid();
        let manager = random_uuid();
        let company_only = random_uuid();
        let contract_only = random_uuid();
        let colleague = random_uuid();

        let actors = [
            (&member, "client"),
            (&other_member, "client"),
            (&colleague, "client"),
            (&manager, "management"),
            (&company_only, "lecturer"),
            (&contract_only, "senior_lecturer"),
        ];
        let users_values = actors
            .iter()
            .map(|(who, _)| format!("({},{},now())", q(who), q(&format!("{who}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let roles_values = actors
            .iter()
            .map(|(who, role)| format!("({},{})", q(who), q(role)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "\n    insert into auth.users(id,email,email_confirmed_at) values\n      {users_values};\n    insert into public.user_roles(user_id,role) values\n      {roles_values};\n    insert into public.organisations(id,name) values\n      ({},'Fictional Member Company'),({},'Fictional Other Company');\n    insert into public.client_organisation_memberships(user_id,organisation_id) values\n      ({},{}),({},{}),({},{});\n    insert into public.role_permissions(role,permission) values\n      ('management','organisations.manage'),('management','contracts.manage'),\n      ('lecturer','organisations.manage'),('senior_lecturer','contracts.manage')\n      on conflict do nothing;\n  ",
            q(&company),
            q(&other_company),
            q(&member),
            q(&company),
            q(&colleague),
            q(&company),
            q(&other_member),
            q(&other_company),
        ))
        .await?;

        let pending = reserve(&db, &member, &company, &random_uuid()).await?;
        let pending_doc = pending["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("pending missing document_id"))?
            .to_owned();
        let pending_ver = pending["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("pending missing version_id"))?
            .to_owned();

        assert_eq!(
            read(&db, &member, &status_call(&company, &pending_doc, &pending_ver)).await?
                ["document"]["id"],
            pending_doc
        );
        assert_eq!(
            read(&db, &member, &listing_call(&company)).await?,
            json!({ "items": [], "has_more": false, "can_review": false })
        );
        assert_eq!(
            read(&db, &other_member, &listing_call(&other_company)).await?,
            json!({ "items": [], "has_more": false, "can_review": false })
        );

        for call in [
            status_call(&company, &pending_doc, &pending_ver),
            listing_call(&company),
            download_call(&company, &pending_doc),
        ] {
            let err = read(&db, &other_member, &call)
                .await
                .expect_err("foreign member must be denied");
            assert_sql_state(&err, "42501");
        }

        let err = reserve(&db, &member, &other_company, &random_uuid())
            .await
            .expect_err("member cannot reserve for foreign company");
        assert_sql_state(&err, "42501");

        for who in [&company_only, &contract_only] {
            let err = reserve(&db, who, &company, &random_uuid())
                .await
                .expect_err("partial-permission staff cannot reserve company contract");
            assert_sql_state(&err, "42501");
        }

        let lease = begin_scan(&db, &pending_doc, &pending_ver).await?;
        finish_scan(&db, &pending_doc, &pending_ver, &lease).await?;

        let review = |who: String, doc: String, approved: bool, until: &'static str, org: String| {
            let db = db.clone();
            async move {
                db.actor(
                    &who,
                    &format!(
                        "select public.review_organisation_contract({},{},{approved},{until})",
                        q(&org),
                        q(&doc)
                    ),
                )
                .await
            }
        };
        let allowed = || {
            let db = db.clone();
            let member = member.clone();
            let company = company.clone();
            async move {
                db.actor(
                    &member,
                    &format!(
                        "select has_framework_contract from public.client_organisations() where id={}",
                        q(&company)
                    ),
                )
                .await
            }
        };
        let save = |id: Option<String>| {
            let db = db.clone();
            let member = member.clone();
            let company = company.clone();
            async move {
                let id_sql = id.map_or_else(|| "null".to_owned(), |v| q(&v));
                db.actor(
                    &member,
                    &format!(
                        "select public.save_course_template({id_sql}, jsonb_build_object('owner_organisation_id',{},'title','Test course'))",
                        q(&company)
                    ),
                )
                .await
            }
        };

        assert_eq!(allowed().await?, "f");
        let err = save(None)
            .await
            .expect_err("saving template without approved contract must fail");
        assert_sql_state(&err, "PT403");

        for who in [&member, &company_only, &contract_only] {
            let err = review(
                who.clone(),
                pending_doc.clone(),
                true,
                "null",
                company.clone(),
            )
            .await
            .expect_err("unauthorised role cannot review contract");
            assert_sql_state(&err, "42501");
        }
        let err = review(
            manager.clone(),
            pending_doc.clone(),
            true,
            "null",
            other_company.clone(),
        )
        .await
        .expect_err("review on wrong company must fail");
        assert_sql_state(&err, "42501");

        assert_eq!(
            read(&db, &manager, &listing_call(&company)).await?["can_review"],
            true
        );
        assert_eq!(
            read(&db, &member, &listing_call(&company)).await?["items"][0]["approved"],
            false
        );

        review(
            manager.clone(),
            pending_doc.clone(),
            true,
            "'2001-01-01'",
            company.clone(),
        )
        .await?;
        assert_eq!(allowed().await?, "f");

        review(
            manager.clone(),
            pending_doc.clone(),
            true,
            "null",
            company.clone(),
        )
        .await?;
        assert_eq!(allowed().await?, "t");
        assert_eq!(
            read(&db, &member, &listing_call(&company)).await?["items"][0]["active"],
            true
        );

        let template = save(None).await?;

        review(
            manager.clone(),
            pending_doc.clone(),
            false,
            "null",
            company.clone(),
        )
        .await?;
        assert_eq!(allowed().await?, "f");
        let err = save(Some(template.clone()))
            .await
            .expect_err("unapproved contract blocks template update");
        assert_sql_state(&err, "PT403");

        let internal = reserve(&db, &manager, &company, &random_uuid()).await?;
        let internal_doc = internal["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("internal missing document_id"))?
            .to_owned();
        let internal_ver = internal["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("internal missing version_id"))?
            .to_owned();
        let internal_lease = begin_scan(&db, &internal_doc, &internal_ver).await?;
        finish_scan(&db, &internal_doc, &internal_ver, &internal_lease).await?;

        assert_eq!(allowed().await?, "t");
        assert_eq!(save(Some(template.clone())).await?, template);

        let ready = read(&db, &member, &listing_call(&company)).await?;
        assert_eq!(
            ready["items"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(ready["items"][0]["id"], pending_doc);
        assert_eq!(read(&db, &colleague, &listing_call(&company)).await?, ready);
        assert_eq!(
            read(&db, &colleague, &download_call(&company, &pending_doc)).await?["document_id"],
            pending_doc
        );
        assert_eq!(
            read(&db, &colleague, &status_call(&company, &pending_doc, &pending_ver)).await?,
            Value::Null
        );
        assert_eq!(
            read(&db, &member, &download_call(&company, &internal_doc)).await?,
            Value::Null
        );
        assert_eq!(
            read(&db, &member, &status_call(&company, &internal_doc, &internal_ver)).await?,
            Value::Null
        );
        assert_eq!(
            read(&db, &other_member, &download_call(&other_company, &pending_doc)).await?,
            Value::Null
        );
        assert_eq!(
            read(&db, &manager, &listing_call(&company)).await?["items"]
                .as_array()
                .map(Vec::len),
            Some(2)
        );
        assert_eq!(
            read(&db, &manager, &download_call(&company, &pending_doc)).await?["document_id"],
            pending_doc
        );
        assert_eq!(
            db.actor(
                &member,
                &format!(
                    "select count(*) from public.documents where id={}",
                    q(&pending_doc)
                ),
            )
            .await?,
            "0"
        );
        assert_eq!(
            db.actor(
                &member,
                &format!("select private.can_access_document({})", q(&pending_doc)),
            )
            .await?,
            "f"
        );
        let err = db
            .actor(
                &member,
                &format!(
                    "select public.rename_document({},'Changed.pdf',true)",
                    q(&pending_doc)
                ),
            )
            .await
            .expect_err("generic rename_document must be denied");
        assert_sql_state(&err, "42501");

        let awaiting_revocation = reserve(&db, &member, &company, &random_uuid()).await?;
        let rev_doc = awaiting_revocation["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("revocation missing document_id"))?
            .to_owned();
        let rev_ver = awaiting_revocation["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("revocation missing version_id"))?
            .to_owned();
        let revocation_lease = begin_scan(&db, &rev_doc, &rev_ver).await?;

        db.sql(&format!(
            "update public.client_organisation_memberships set removed_at=now()\n    where user_id={} and organisation_id={} and removed_at is null",
            q(&member),
            q(&company)
        ))
        .await?;

        for call in [
            status_call(&company, &pending_doc, &pending_ver),
            listing_call(&company),
            download_call(&company, &pending_doc),
        ] {
            let err = read(&db, &member, &call)
                .await
                .expect_err("removed member must be denied");
            assert_sql_state(&err, "42501");
        }
        let err = reserve(&db, &member, &company, &random_uuid())
            .await
            .expect_err("removed member cannot reserve");
        assert_sql_state(&err, "42501");

        let err = finish_scan(&db, &rev_doc, &rev_ver, &revocation_lease)
            .await
            .expect_err("removed member upload cannot finish scan");
        assert_sql_state(&err, "42501");

        assert_eq!(
            read(&db, &manager, &download_call(&company, &pending_doc)).await?["document_id"],
            pending_doc
        );

        println!(
            "PASS active company membership gates upload, scan promotion, list, status and download; foreign tenants and generic file mutation stay denied."
        );
        Ok(())
    })
    .await
    .expect("db_organisation_contract_members failed");
}

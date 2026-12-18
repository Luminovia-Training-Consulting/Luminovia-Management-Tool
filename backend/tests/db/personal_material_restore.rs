//! Ported from `scripts/personal-material-restore-db-tests.mjs`.
//! Real PostgreSQL/RLS tests for owner-scoped archived material recovery; all fixtures are disposable.

use serde_json::{Value, json};

use crate::qa::{
    self, QaError,
    contracts::assert_lms_response,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};

async fn list_archived(db: &TestDatabase, who: &str, aal: &str) -> Result<Value, QaError> {
    let raw = db
        .actor_with_aal(
            who,
            aal,
            "select coalesce(jsonb_agg(x),'[]') from public.archived_personal_materials() x",
        )
        .await?;
    let rows: Value = serde_json::from_str(&raw)?;
    assert_lms_response("archived_personal_materials", &rows)?;
    Ok(rows)
}

async fn restore_material(
    db: &TestDatabase,
    who: &str,
    id: &str,
    aal: &str,
) -> Result<String, QaError> {
    db.actor_with_aal(
        who,
        aal,
        &format!("select public.restore_personal_material({})", q(id)),
    )
    .await
}

fn assert_rejects_any<T: std::fmt::Debug>(res: Result<T, QaError>, patterns: &[&str]) {
    let err = res.expect_err(&format!("expected failure matching {patterns:?}"));
    assert!(
        patterns.iter().any(|pattern| err.matches(pattern)),
        "expected error matching one of {patterns:?}, got: {err}"
    );
}

#[tokio::test]
async fn db_personal_material_restore() {
    if !qa::require_portal_test_mode("db_personal_material_restore") {
        return;
    }

    with_default_test_database("personal_material_restore", |db| async move {
        let owner = random_uuid();
        let peer = random_uuid();
        let admin = random_uuid();
        let material = random_uuid();
        let version = random_uuid();
        let quarantined = random_uuid();
        let quarantine_version = random_uuid();
        let cv = random_uuid();
        let cv_version = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id, email)
               values ({}, 'owner@example.invalid'),
                      ({}, 'peer@example.invalid'),
                      ({}, 'admin@example.invalid');
    insert into public.user_roles(user_id,role) values({},'lecturer'),({},'lecturer'),({},'admin');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id,deleted_at) values
    ({},{},{},'personal','material','Fictional material.txt','text/plain',5,'clean',{},now()),
    ({},{},{},'personal','material','Fictional pending.txt','text/plain',5,'quarantined',{},now()),
    ({},{},{},'personal','cv','Fictional CV.txt','text/plain',5,'clean',{},now());
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values
    ({},{},{},{},1,'fixture/material','Fictional material.txt','text/plain',5,'clean',repeat('a',64)),
    ({},{},{},{},1,'fixture/pending','Fictional pending.txt','text/plain',5,'quarantined',null),
    ({},{},{},{},1,'fixture/cv','Fictional CV.txt','text/plain',5,'clean',repeat('b',64));
    update public.documents set current_version_id=case id when {} then {}::uuid when {} then {}::uuid else {}::uuid end;",
            q(&owner),
            q(&peer),
            q(&admin),
            q(&owner),
            q(&peer),
            q(&admin),
            q(&material),
            q(&owner),
            q(&owner),
            q(&random_uuid()),
            q(&quarantined),
            q(&owner),
            q(&owner),
            q(&random_uuid()),
            q(&cv),
            q(&owner),
            q(&owner),
            q(&random_uuid()),
            q(&version),
            q(&material),
            q(&owner),
            q(&random_uuid()),
            q(&quarantine_version),
            q(&quarantined),
            q(&owner),
            q(&random_uuid()),
            q(&cv_version),
            q(&cv),
            q(&owner),
            q(&random_uuid()),
            q(&material),
            q(&version),
            q(&quarantined),
            q(&quarantine_version),
            q(&cv_version),
        ))
        .await?;

        let dedicated = random_uuid();
        let dedicated_version = random_uuid();
        let ticket = random_uuid();
        // A personal material in a dedicated support registry must not be exposed
        // merely because the archive belongs to its uploader.
        db.sql(&format!(
            "insert into private.support_tickets(id,requester_id,category,title,description) values({},{},'documents','Fictional ticket','Fictional evidence');
    insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
      values({},{},{},'personal','material','Fictional evidence.txt','text/plain',5,'clean',{});
    insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
      values({},{},{},{},1,'fixture/dedicated','Fictional evidence.txt','text/plain',5,'clean',repeat('c',64));
    update public.documents set current_version_id={},deleted_at=now() where id={};
    insert into private.support_attachments(ticket_id,document_id,version_id,attached_by,internal) values({},{},{},{},true);",
            q(&ticket),
            q(&owner),
            q(&dedicated),
            q(&owner),
            q(&owner),
            q(&random_uuid()),
            q(&dedicated_version),
            q(&dedicated),
            q(&owner),
            q(&random_uuid()),
            q(&dedicated_version),
            q(&dedicated),
            q(&ticket),
            q(&dedicated),
            q(&dedicated_version),
            q(&owner),
        ))
        .await?;

        let owner_list = list_archived(&db, &owner, "aal1").await?;
        let owner_ids: Vec<&str> = owner_list
            .as_array()
            .expect("owner archived list")
            .iter()
            .map(|x| x["id"].as_str().expect("id"))
            .collect();
        assert_eq!(owner_ids, vec![material.as_str()]);
        assert_eq!(list_archived(&db, &peer, "aal1").await?, json!([]));
        assert_eq!(list_archived(&db, &admin, "aal2").await?, json!([]));

        assert_rejects_any(
            restore_material(&db, &peer, &material, "aal1").await,
            &["42501", "Material unavailable"],
        );
        assert_rejects_any(
            restore_material(&db, &admin, &material, "aal2").await,
            &["42501", "Material unavailable"],
        );
        assert_rejects_any(
            restore_material(&db, &owner, &quarantined, "aal1").await,
            &["42501", "Material unavailable"],
        );
        assert_rejects_any(
            restore_material(&db, &owner, &cv, "aal1").await,
            &["42501", "Material unavailable"],
        );
        assert_rejects_any(
            restore_material(&db, &owner, &dedicated, "aal1").await,
            &["42501", "Material unavailable"],
        );
        assert_rejects_any(
            db.actor(
                &owner,
                "select public.archived_personal_materials(null,null,51)",
            )
            .await,
            &["22023", "Invalid cursor"],
        );
        println!(
            "PASS own material list; foreign/admin, unclean, dedicated kinds and invalid pagination denied"
        );

        let operation = random_uuid();
        // A real pending fence in the disposable database must hide and block this item.
        db.sql(&format!(
            "insert into private.deletion_operations(id,actor_id,request_id,plan_id,kind,target_id,scope,authority)
    values({},{},{},{},'document',{},
      jsonb_build_array(jsonb_build_object('table','public.documents','predicate',format('x.id=%L::uuid',{}))),'owner')",
            q(&operation),
            q(&owner),
            q(&random_uuid()),
            q(&random_uuid()),
            q(&material),
            q(&material),
        ))
        .await?;
        assert_eq!(list_archived(&db, &owner, "aal1").await?, json!([]));
        assert_rejects_any(
            restore_material(&db, &owner, &material, "aal1").await,
            &["42501", "Material unavailable"],
        );
        db.sql(&format!(
            "delete from private.deletion_operations where id={}",
            q(&operation),
        ))
        .await?;
        println!("PASS pending permanent-deletion fence hides and blocks restoration");

        let (r1, r2) = tokio::join!(
            restore_material(&db, &owner, &material, "aal1"),
            restore_material(&db, &owner, &material, "aal1"),
        );
        r1?;
        r2?;
        assert_eq!(list_archived(&db, &owner, "aal1").await?, json!([]));
        assert_eq!(
            db.actor(
                &owner,
                &format!("select private.can_access_document({})", q(&material)),
            )
            .await?,
            "t"
        );
        assert_eq!(
            db.actor(
                &peer,
                &format!("select private.can_access_document({})", q(&material)),
            )
            .await?,
            "f"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where actor_id={} and resource_id={} and action='document.restored'",
                q(&owner),
                q(&material),
            ))
            .await?,
            "1"
        );
        println!(
            "PASS server-confirmed idempotent restore keeps original version, privacy and one audit event"
        );

        db.sql(&format!(
            "update public.documents set deleted_at=now() where id={};update public.profiles set active=false where id={}",
            q(&material),
            q(&owner),
        ))
        .await?;
        assert_rejects_any(
            list_archived(&db, &owner, "aal1").await,
            &["42501", "Active account required"],
        );
        assert_rejects_any(
            restore_material(&db, &owner, &material, "aal1").await,
            &["42501", "Material unavailable"],
        );
        assert_rejects_any(
            db.sql(&format!(
                "begin;set local role anon;select public.restore_personal_material({});commit",
                q(&material),
            ))
            .await,
            &["42501", "permission denied"],
        );
        println!("PASS suspension and anonymous access fail closed");

        Ok(())
    })
    .await
    .expect("db_personal_material_restore failed");
}

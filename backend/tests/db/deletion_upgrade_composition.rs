//! Ported from `scripts/deletion-upgrade-composition-db-tests.mjs`.
//! Upgrade accepted Main before adding deletion: preserve real helper identities,
//! dedicated evidence and stricter installed rules. Random PostgreSQL only; native
//! Auth/Storage acceptance remains the separate complete pipeline.

use std::future::Future;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{migration_names, random_uuid, read_migration_text};

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    println!("PASS {name}");
    *checks += 1;
    Ok(())
}

async fn metadata(db: &TestDatabase, signature: &str) -> Result<Value, QaError> {
    db.sql_json(&format!(
        "select jsonb_build_object('oid', p.oid, 'source', p.prosrc, 'acl', p.proacl::text, 'owner', p.proowner, 'definer', p.prosecdef, 'config', p.proconfig)
                 from pg_catalog.pg_proc p
                 where p.oid = {}::regprocedure",
        q(signature)
    ))
    .await
}

#[tokio::test]
async fn db_deletion_upgrade_composition() {
    if !qa::require_portal_test_mode("db_deletion_upgrade_composition") {
        return;
    }

    let migrations = migration_names().expect("migration_names must load");
    let suffixes = [
        "permanent_resource_deletion.sql",
        "company_job_deletion_authority.sql",
        "deletion_smart_operations_dependencies.sql",
    ];
    let upgrades: Vec<&'static str> = suffixes
        .iter()
        .map(|suffix| {
            let matches: Vec<&'static str> = migrations
                .iter()
                .copied()
                .filter(|name| &name[15..] == *suffix)
                .collect();
            assert_eq!(
                matches.len(),
                1,
                "One unaccepted deletion migration owns {suffix}"
            );
            matches[0]
        })
        .collect();
    let mut sorted_upgrades = upgrades.clone();
    sorted_upgrades.sort();
    assert_eq!(
        upgrades, sorted_upgrades,
        "Deletion migrations preserve dependency order"
    );
    let first_upgrade = migrations
        .iter()
        .position(|&name| name == upgrades[0])
        .expect("upgrades[0] in migrations");
    assert!(
        first_upgrade > 0,
        "An accepted predecessor must exist before deletion"
    );
    assert_eq!(
        &migrations[first_upgrade..first_upgrade + upgrades.len()],
        upgrades.as_slice(),
        "Deletion migrations remain consecutive and in dependency order; later migrations are tested separately"
    );
    // Later additive migrations are deliberately excluded: this fixture verifies
    // the original predecessor-to-deletion upgrade, not a frozen repository tip.
    let prefix = &migrations[..first_upgrade];
    let has_enquiry = prefix
        .iter()
        .any(|name| name.ends_with("_website_enquiry_intake.sql"));
    let ceiling = prefix.last().expect("prefix non-empty")[..14].to_owned();

    with_test_database(
        "deletion_upgrade_composition",
        TestDatabaseOptions::migrations_through(ceiling),
        |db| async move {
            let mut checks = 0_usize;

            let original_support = metadata(&db, "private.can_access_document(uuid)").await?;
            let original_source = original_support["source"]
                .as_str()
                .ok_or_else(|| QaError::new("original_support.source missing"))?;
            assert!(original_source.contains("private.support_attachments"));
            assert!(original_source.contains("private.can_access_document_before_support"));

            let notification = metadata(&db, "private.notification_target(text,uuid)").await?;
            let enquiry = if has_enquiry {
                Some(metadata(&db, "private.enquiry_notification_target(text,uuid)").await?)
            } else {
                None
            };

            let teacher = random_uuid();
            let former_staff = random_uuid();
            let staff = random_uuid();
            let job = random_uuid();
            let ticket = random_uuid();
            let user_values = [&teacher, &former_staff, &staff]
                .into_iter()
                .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into auth.users(id, email)
                   values {user_values};
      insert into public.user_roles(user_id,role) values({teacher},'lecturer'),({former_staff},'participant'),({staff},'participant');
      insert into public.role_permissions(role,permission) values('participant','support.manage') on conflict do nothing;
      insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({job},'Fictional retained assignment','Fictional organisation','online','archived',50,50,'EUR','fixed_total','Fictional accepted terms');
      insert into public.job_claims(job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version) values({job},{teacher},{claim_key},'confirmed',50,50,'EUR','fixed_total','Fictional accepted terms',1);
      insert into private.support_tickets(id,requester_id,category,title,description) values({ticket},{teacher},'technical','Fictional private evidence','Fictional support description');",
                teacher = q(&teacher),
                former_staff = q(&former_staff),
                staff = q(&staff),
                job = q(&job),
                claim_key = q(&random_uuid()),
                ticket = q(&ticket),
            ))
            .await?;

            let file = |owner: &str, kind: &str, scope: &str| {
                let db = db.clone();
                let owner = owner.to_owned();
                let kind = kind.to_owned();
                let scope = scope.to_owned();
                let job = job.clone();
                async move {
                    let document = random_uuid();
                    let version = random_uuid();
                    let job_expr = if scope == "personal" {
                        "null".to_owned()
                    } else {
                        q(&job)
                    };
                    let obj_path = format!("{owner}/{document}/{version}");
                    db.sql(&format!(
                        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id) values({doc},{own},{own},{sc},{k},{job_expr},'Fictional document.pdf','application/pdf',100,'clean',{c1});
        insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values({ver},{doc},{own},{c2},1,{obj},'Fictional document.pdf','application/pdf',100,'clean',repeat('a',64));
        update public.documents set current_version_id={ver} where id={doc};",
                        doc = q(&document),
                        own = q(&owner),
                        sc = q(&scope),
                        k = q(&kind),
                        c1 = q(&random_uuid()),
                        ver = q(&version),
                        c2 = q(&random_uuid()),
                        obj = q(&obj_path),
                    ))
                    .await?;
                    Ok::<(String, String), QaError>((document, version))
                }
            };

            let own = file(&former_staff, "material", "personal").await?;
            let internal = file(&former_staff, "material", "personal").await?;
            let contract = file(&former_staff, "contract", "personal").await?;
            let job_file = file(&staff, "material", "job_after").await?;
            db.sql(&format!(
                "insert into private.support_attachments(ticket_id,document_id,version_id,attached_by,internal) values({},{},{},{},true);",
                q(&ticket),
                q(&internal.0),
                q(&internal.1),
                q(&former_staff),
            ))
            .await?;

            let allowed = |who: &str, document: &str, aal: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let document = document.to_owned();
                let aal = aal.to_owned();
                async move {
                    db.actor_with_aal(
                        &who,
                        &aal,
                        &format!("select private.can_access_document({})", q(&document)),
                    )
                    .await
                }
            };

            // An independently stricter predecessor is legal installed state. Keep this
            // fixture-only rule through the real upgrade rather than replacing the
            // accepted implementation with a generic reconstructed document policy.
            db.sql(&format!(
                "do $$declare original text;begin
      select prosrc into original from pg_catalog.pg_proc where oid='private.can_access_document_before_support(uuid)'::regprocedure;
      execute format('create function private.fixture_document_predecessor(p_id uuid) returns boolean language plpgsql stable security definer set search_path='''' as %L',original);
      end;$$;
      revoke all on function private.fixture_document_predecessor(uuid) from public,anon,authenticated,service_role;
      create or replace function private.can_access_document_before_support(p_id uuid) returns boolean language plpgsql stable security definer set search_path='' as $$begin
        if p_id={}::uuid then return false;end if;
        return private.fixture_document_predecessor(p_id);
      end;$$;",
                q(&contract.0),
            ))
            .await?;
            let predecessor =
                metadata(&db, "private.can_access_document_before_support(uuid)").await?;

            check(
                "Accepted support evidence and independently stricter contract access establish real pre-upgrade behavior",
                &mut checks,
                || async {
                    assert_eq!(allowed(&former_staff, &own.0, "aal1").await?, "t");
                    assert_eq!(allowed(&former_staff, &contract.0, "aal1").await?, "f");
                    assert_eq!(allowed(&former_staff, &internal.0, "aal2").await?, "t");
                    assert_eq!(allowed(&staff, &internal.0, "aal2").await?, "t");
                    assert_eq!(allowed(&teacher, &internal.0, "aal1").await?, "f");
                    assert_eq!(allowed(&teacher, &job_file.0, "aal1").await?, "t");
                    Ok(())
                },
            )
            .await?;

            for migration in &upgrades {
                db.sql(read_migration_text(migration)?).await?;
            }

            check(
                "Accepted job briefing records enter the reviewed deletion scope",
                &mut checks,
                || async {
                    let briefing_job = random_uuid();
                    let request = random_uuid();
                    db.sql(&format!(
                        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values({bj},'Fictional briefing job','Fictional organisation','online','archived',50,50,'EUR','fixed_total','Fictional terms');
        insert into private.job_briefings(job_id,version,contact_name) values({bj},1,'Fictional contact');
        insert into private.job_briefing_requests(actor_id,request_id,job_id,expected_version,request_payload,saved_version) values({staff},{req},{bj},0,'{{}}'::jsonb,1);",
                        bj = q(&briefing_job),
                        staff = q(&staff),
                        req = q(&request),
                    ))
                    .await?;
                    let snapshot = db
                        .sql_json(&format!(
                            "select private.deletion_snapshot('job',{})",
                            q(&briefing_job)
                        ))
                        .await?;
                    assert_eq!(snapshot["counts"]["private.job_briefings"], 1);
                    assert_eq!(snapshot["counts"]["private.job_briefing_requests"], 1);
                    let has_briefing_blocker = snapshot["blockers"]
                        .as_array()
                        .ok_or_else(|| QaError::new("snapshot.blockers must be array"))?
                        .iter()
                        .any(|entry| {
                            matches!(
                                entry["kind"].as_str(),
                                Some("private.job_briefings" | "private.job_briefing_requests")
                            )
                        });
                    assert!(!has_briefing_blocker);

                    db.sql(&format!(
                        "update private.job_briefings set contact_name='Changed fictional contact' where job_id={}",
                        q(&briefing_job)
                    ))
                    .await?;
                    let changed = db
                        .sql_json(&format!(
                            "select private.deletion_snapshot('job',{})",
                            q(&briefing_job)
                        ))
                        .await?;
                    assert_ne!(
                        snapshot["hashes"]["private.job_briefings"],
                        changed["hashes"]["private.job_briefings"]
                    );
                    Ok(())
                },
            )
            .await?;

            check(
                "Forward upgrade preserves support and notification source/OID/ACL and clones the exact accepted document gate",
                &mut checks,
                || async {
                    assert_eq!(
                        metadata(&db, "private.can_access_document_before_support(uuid)").await?,
                        predecessor
                    );
                    assert_eq!(
                        metadata(&db, "private.notification_target(text,uuid)").await?,
                        notification
                    );
                    if let Some(ref exp_enquiry) = enquiry {
                        assert_eq!(
                            metadata(&db, "private.enquiry_notification_target(text,uuid)").await?,
                            *exp_enquiry
                        );
                    }
                    let upgraded = metadata(&db, "private.can_access_document(uuid)").await?;
                    assert_ne!(upgraded["source"], original_support["source"]);
                    let mut upgraded_same_source = upgraded.clone();
                    upgraded_same_source["source"] = original_support["source"].clone();
                    assert_eq!(upgraded_same_source, original_support);

                    let clone =
                        metadata(&db, "private.can_access_document_before_deletion(uuid)").await?;
                    assert_eq!(clone["source"], original_support["source"]);
                    assert_eq!(clone["definer"], true);
                    assert_eq!(clone["config"], json!([r#"search_path="""#]));
                    for role in ["anon", "authenticated", "service_role"] {
                        assert_eq!(
                            db.sql(&format!(
                                "select has_function_privilege({},'private.can_access_document_before_deletion(uuid)','execute')",
                                q(role)
                            ))
                            .await?,
                            "f"
                        );
                    }
                    let public_execute = db
                        .sql(
                            "select count(*) from pg_catalog.pg_proc p cross join lateral aclexplode(coalesce(p.proacl,acldefault('f',p.proowner))) a where p.oid='private.can_access_document_before_deletion(uuid)'::regprocedure and a.grantee=0 and a.privilege_type='EXECUTE'",
                        )
                        .await?;
                    assert_eq!(public_execute, "0");
                    Ok(())
                },
            )
            .await?;

            check(
                "Dedicated internal evidence cannot fall back to uploader ownership after authority loss; current support and personal material remain intact",
                &mut checks,
                || async {
                    assert_eq!(allowed(&former_staff, &internal.0, "aal2").await?, "t");
                    db.sql(&format!(
                        "delete from public.user_roles where user_id={fs};insert into public.user_roles(user_id,role) values({fs},'lecturer');",
                        fs = q(&former_staff),
                    ))
                    .await?;
                    assert_eq!(allowed(&former_staff, &internal.0, "aal1").await?, "f");
                    assert_eq!(allowed(&staff, &internal.0, "aal2").await?, "t");
                    assert_eq!(allowed(&staff, &internal.0, "aal1").await?, "f");
                    assert_eq!(allowed(&teacher, &internal.0, "aal1").await?, "f");
                    assert_eq!(allowed(&former_staff, &own.0, "aal1").await?, "t");
                    assert_eq!(allowed(&former_staff, &contract.0, "aal1").await?, "f");
                    assert_eq!(allowed(&staff, &own.0, "aal1").await?, "f");
                    Ok(())
                },
            )
            .await?;

            check(
                "Historical lecturer claims cannot grant job attachment access to a current client; current lecturer access returns without rewriting accepted history",
                &mut checks,
                || async {
                    assert_eq!(allowed(&teacher, &job_file.0, "aal1").await?, "t");
                    let claim = db
                        .sql(&format!(
                            "select to_jsonb(c) from public.job_claims c where job_id={}",
                            q(&job)
                        ))
                        .await?;
                    db.sql(&format!(
                        "delete from public.user_roles where user_id={t};insert into public.user_roles(user_id,role) values({t},'client');",
                        t = q(&teacher),
                    ))
                    .await?;
                    assert_eq!(allowed(&teacher, &job_file.0, "aal1").await?, "f");
                    db.sql(&format!(
                        "delete from public.user_roles where user_id={t};insert into public.user_roles(user_id,role) values({t},'lecturer');",
                        t = q(&teacher),
                    ))
                    .await?;
                    assert_eq!(allowed(&teacher, &job_file.0, "aal1").await?, "t");
                    assert_eq!(
                        db.sql(&format!(
                            "select to_jsonb(c) from public.job_claims c where job_id={}",
                            q(&job)
                        ))
                        .await?,
                        claim
                    );
                    Ok(())
                },
            )
            .await?;

            println!("PASS all {checks} deletion upgrade composition groups");
            Ok(())
        },
    )
    .await
    .expect("db_deletion_upgrade_composition failed");
}

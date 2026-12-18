//! Ported from `scripts/owned-cascade-deletion-db-tests.mjs`.
//! Real PostgreSQL impact/worker tests for explicit owned account and organisation cascades.

use crate::qa::contracts::ecma_regex_matches;
use crate::qa::db::with_default_test_database;
use crate::qa::util::random_uuid;

#[tokio::test]
async fn db_owned_cascade_deletion() {
    if !crate::qa::require_portal_test_mode("db_owned_cascade_deletion") {
        return;
    }

    with_default_test_database("owned_cascade", |db| async move {
        let scope_definition = db
            .sql(
                "select pg_catalog.pg_get_functiondef('private.deletion_scope_before_wiki_course_templates(text,uuid)'::regprocedure)",
            )
            .await?;
        assert!(
            ecma_regex_matches(
                r"processed oid\[\]\s*:=\s*array\[\]::oid\[\]",
                &scope_definition,
            )?,
            "expected explicitly typed visited-constraint array in: {scope_definition}"
        );
        println!("PASS owned-cascade visited-constraint array is explicitly typed");

        let private_doc = random_uuid();
        let private_version = random_uuid();
        let admin = random_uuid();
        let teacher = random_uuid();
        let peer = random_uuid();
        let contract = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let other_claim = random_uuid();

        // Seed two historical commitments in one order to verify the targeted purge.
        db.sql(&format!(
            "begin;
        alter table public.jobs disable trigger keep_single_lecturer_capacity;
        alter table public.job_claims disable trigger claim_capacity_guard;
        insert into auth.users(id,email) values('{admin}','cascade-admin@example.invalid'),('{teacher}','cascade-teacher@example.invalid'),('{peer}','cascade-peer@example.invalid');\
insert into public.user_roles(user_id,role) values('{admin}','admin'),('{teacher}','lecturer'),('{peer}','lecturer');\
insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{private_doc}','{teacher}','{teacher}','personal','contract','Fictional private contract.pdf','application/pdf',100,'clean','{}');\
insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values('{private_version}','{private_doc}','{teacher}','{}',1,'fictional-cascade-contract','Fictional private contract.pdf','application/pdf',100,'clean',repeat('a',64));\
update public.documents set current_version_id='{private_version}' where id='{private_doc}';\
insert into public.contracts(id,user_id,status,effective_from,version,document_version_id,document_sha256) values('{contract}','{teacher}','active',now()-interval '1 day',1,'{private_version}',repeat('a',64));\
insert into public.personal_events(user_id,title,starts_at,ends_at) values('{teacher}','Own calendar',now()+interval '2 day',now()+interval '3 day');\
insert into public.jobs(id,title,customer_name,delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,terms,capacity,capacity_basis) values('{job}','Shared job','Fictional company','online','Europe/Berlin','filled',100,100,'EUR','fixed_total','Fictional',2,'per_position');\
insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id) values('{claim}','{job}','{teacher}','{}',100,100,'EUR','fixed_total','Fictional',1,'{contract}'),('{other_claim}','{job}','{peer}','{}',100,100,'EUR','fixed_total','Fictional',1,null);\
insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at) values('{claim}','{teacher}',now()+interval '2 day',now()+interval '3 day'),('{other_claim}','{peer}',now()+interval '2 day',now()+interval '3 day');
        set constraints all immediate;
        alter table public.job_claims enable trigger claim_capacity_guard;
        alter table public.jobs enable trigger keep_single_lecturer_capacity;
        commit;",
            random_uuid(),
            random_uuid(),
            random_uuid(),
            random_uuid(),
        ))
        .await?;

        let room = random_uuid();
        db.sql(&format!(
            "insert into public.chat_rooms(id,job_id,kind,owner_id,title) values('{room}','{job}','lecturer_course','{teacher}','Shared course room');\
insert into public.chat_members(room_id,user_id) values('{room}','{teacher}'),('{room}','{peer}');"
        ))
        .await?;

        let err = db
            .actor(
                &peer,
                &format!("select public.deletion_preview('account','{teacher}')"),
            )
            .await
            .expect_err("expected 42501");
        assert!(err.matches("42501"), "unexpected error: {err}");

        let preview = db
            .actor_json(
                &admin,
                &format!("select public.deletion_preview('account','{teacher}')"),
            )
            .await?;
        println!("ACCOUNT BLOCKERS {}", preview["blockers"]);
        assert_eq!(preview["can_confirm"], true);
        assert_eq!(preview["counts"]["public.contracts"], 1);
        assert_eq!(preview["counts"]["public.job_claims"], 1);

        let plan_id = preview["plan_id"].as_str().unwrap();
        let op = db
            .actor_json(
                &admin,
                &format!(
                    "select public.deletion_confirm('{plan_id}','{}','DELETE')",
                    random_uuid()
                ),
            )
            .await?;
        let operation_id = op["operation_id"].as_str().unwrap();
        let permit = db
            .actor_json(
                &admin,
                &format!("select public.deletion_execution('{operation_id}')"),
            )
            .await?;
        let permit_id = permit["permit_id"].as_str().unwrap();

        db.sql(&format!(
            "begin;set local role service_role;select public._deletion_apply('{operation_id}','{permit_id}');commit;"
        ))
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.documents where id='{private_doc}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.document_versions where id='{private_version}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.contracts where id='{contract}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where lecturer_id='{teacher}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.personal_events where user_id='{teacher}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.job_claims where id='{other_claim}'"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!("select status from public.jobs where id='{job}'"))
                .await?,
            "published"
        );
        assert_eq!(
            db.sql(&format!(
                "select owner_id from public.chat_rooms where id='{room}'"
            ))
            .await?,
            peer
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.chat_members where room_id='{room}' and user_id='{peer}'"
            ))
            .await?,
            "1"
        );
        println!(
            "PASS lecturer contracts/calendar/claims removed and shared job reopened with peer claim retained"
        );

        let org = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let org_job = random_uuid();
        db.sql(&format!(
            "insert into public.organisations(id,name) values('{org}','Fictional cascade organisation');\
insert into public.course_templates(id,title) values('{template}','Reusable template');\
insert into public.course_runs(id,template_id,organisation_id,published) values('{run}','{template}','{org}',false);\
insert into public.course_sessions(course_run_id,starts_at,ends_at) values('{run}',now()+interval '4 day',now()+interval '5 day');\
insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,terms) values('{org_job}','{run}','Organisation job','Fictional company','online','Europe/Berlin','draft',100,100,'EUR','fixed_total','Fictional');"
        ))
        .await?;

        let company_contract_doc = random_uuid();
        let company_contract_version = random_uuid();
        let company_contract = random_uuid();
        let course_class = random_uuid();
        db.sql(&format!(
            "
        insert into private.course_chat_protection_settings(organisation_id,enabled) values('{org}',true);
        insert into private.course_classes(id,organisation_id,name) values('{course_class}','{org}','Fictional class');
        insert into private.course_class_assignments(course_id,organisation_id,class_id,version) values('{run}','{org}','{course_class}',1);"
        ))
        .await?;

        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{company_contract_doc}','{peer}','{peer}','personal','contract','Fictional org-specific contract.pdf','application/pdf',100,'clean','{}');\
insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values('{company_contract_version}','{company_contract_doc}','{peer}','{}',1,'fictional-cascade-org-contract','Fictional org-specific contract.pdf','application/pdf',100,'clean',repeat('c',64));\
update public.documents set current_version_id='{company_contract_version}' where id='{company_contract_doc}';\
insert into public.contracts(id,user_id,status,effective_from,version,document_version_id,document_sha256) values('{company_contract}','{peer}','active',now()-interval '1 day',1,'{company_contract_version}',repeat('c',64));",
            random_uuid(),
            random_uuid(),
        ))
        .await?;

        let company_doc = random_uuid();
        let company_version = random_uuid();
        let company_claim = random_uuid();
        db.sql(&format!(
            "insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id) values('{company_claim}','{org_job}','{peer}','{}',100,100,'EUR','fixed_total','Historic fictional',1,'{company_contract}');\
insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at) values('{company_claim}','{peer}',now()+interval '4 day',now()+interval '5 day');\
insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id) values('{company_doc}','{peer}','{peer}','job_after','material','{org_job}','Fictional company history.txt','text/plain',100,'clean','{}');\
insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256) values('{company_version}','{company_doc}','{peer}','{}',1,'fictional-cascade-company','Fictional company history.txt','text/plain',100,'clean',repeat('b',64));\
update public.documents set current_version_id='{company_version}' where id='{company_doc}';",
            random_uuid(),
            random_uuid(),
            random_uuid(),
        ))
        .await?;

        let org_preview = db
            .actor_json(
                &admin,
                &format!("select public.deletion_preview('organisation','{org}')"),
            )
            .await?;
        println!("ORG BLOCKERS {}", org_preview["blockers"]);
        assert_eq!(org_preview["can_confirm"], true);
        assert_eq!(
            org_preview["counts"]["private.course_chat_protection_settings"],
            1
        );
        assert_eq!(org_preview["counts"]["private.course_classes"], 1);
        assert_eq!(
            org_preview["counts"]["private.course_class_assignments"],
            1
        );

        db.sql(&format!(
            "insert into public.course_sessions(course_run_id,starts_at,ends_at) values('{run}',now()-interval '5 day',now()-interval '4 day')"
        ))
        .await?;

        let org_plan_id = org_preview["plan_id"].as_str().unwrap();
        let err = db
            .actor(
                &admin,
                &format!(
                    "select public.deletion_confirm('{org_plan_id}','{}','DELETE')",
                    random_uuid()
                ),
            )
            .await
            .expect_err("expected 40001");
        assert!(err.matches("40001"), "unexpected error: {err}");

        let refreshed = db
            .actor_json(
                &admin,
                &format!("select public.deletion_preview('organisation','{org}')"),
            )
            .await?;
        let refreshed_plan_id = refreshed["plan_id"].as_str().unwrap();
        let org_op = db
            .actor_json(
                &admin,
                &format!(
                    "select public.deletion_confirm('{refreshed_plan_id}','{}','DELETE')",
                    random_uuid()
                ),
            )
            .await?;
        let org_op_id = org_op["operation_id"].as_str().unwrap();
        let org_permit = db
            .actor_json(
                &admin,
                &format!("select public.deletion_execution('{org_op_id}')"),
            )
            .await?;
        let org_permit_id = org_permit["permit_id"].as_str().unwrap();

        db.sql(&format!(
            "begin;set local role service_role;select public._deletion_apply('{org_op_id}','{org_permit_id}');commit;"
        ))
        .await?;

        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_runs where id='{run}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where id='{org_job}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.organisations where id='{org}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.course_classes where id='{course_class}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(
                "select count(*) from private.course_chat_protection_settings where organisation_id is null"
            )
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.course_templates where id='{template}'"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where id='{job}'"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.documents where id='{company_doc}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id='{company_claim}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.profiles where id='{peer}'"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.documents where id='{company_contract_doc}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.contracts where id='{company_contract}'"
            ))
            .await?,
            "0"
        );
        println!(
            "PASS organisation run/sessions/jobs removed, reusable template and unrelated job retained"
        );
        Ok(())
    })
    .await
    .expect("db_owned_cascade_deletion failed");
}

//! Ported from `scripts/m4-preservation-db-tests.mjs`.
//! Disposable 14->17 review rehearsal. Auth is a four-row id/email stub; this is
//! not a live backup, native password/permission or Storage-binary preservation claim.

use crate::qa::{
    self, QaError,
    db::{TestDatabase, TestDatabaseOptions, q, with_test_database},
    util::{migration_names, read_migration_text, sha256_hex},
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

const M4_BASELINE_PINNED: [(&str, &str); 14] = [
    (
        "20261115111133_portal_foundation.sql",
        "87e1d51438813fb91b0f8741a6ee64922f284d44a5a1361fca5fd47f21b0758b",
    ),
    (
        "20261115112053_lecturer_invitations.sql",
        "04c821240f9e196c965c9874891730632c904638b997f27b20fc8137215a98ff",
    ),
    (
        "20261115113559_lecturer_verification_and_suspension.sql",
        "49a47c1cc9434272d73877545f2bf17a805d4ee30bb5285aa34291fa1be6ccaf",
    ),
    (
        "20261115121732_private_documents.sql",
        "e3cd51d257cca9dff87bcc60a0e615a801e06574e465480c1a220f501403e336",
    ),
    (
        "20261115121922_secure_chat_collaboration.sql",
        "2cdfeb50366edb5b70900a39fdf99aaba18fcd2c5c6e5207454fd221ff572b07",
    ),
    (
        "20261115123659_document_chat_attachment_authorization.sql",
        "38187a64face1393156edab52747113c0a4a7bc5128afdb5039b942858427c31",
    ),
    (
        "20261115123853_wiki_forum_knowledge.sql",
        "5a6c7fa75fb2b752447996df4ad7a73abe7ec8b0d1c91b2281824fc1d4d78891",
    ),
    (
        "20261115125144_customer_course_operations.sql",
        "8b72679c6bd390e7ce41c77609e7e832238cee84dd1c21c157339c19cb9c4c4f",
    ),
    (
        "20261115125912_contracts_finance_tracking.sql",
        "0a6db0d8b056b7c6c89a89de96e832a87dc2d680bbf90f17d92b3806f34ede24",
    ),
    (
        "20261115132410_document_reservation_retry_quota.sql",
        "238466847e37a71c37dfd796295dde75506bad513628a072fae2ab51935bbe08",
    ),
    (
        "20261115141620_client_commission_revenue.sql",
        "a8c21842308c506a5c0efa044f5030a075c925e04e1839edb2a98864a4ec00e2",
    ),
    (
        "20261115141740_profiles_labels_reviews_enrolment.sql",
        "88cbe4029ad6a21192030c22f1c9df4626e3bed5c01d5de0e043dd11fed73e98",
    ),
    (
        "20261115141856_account_roles_and_api.sql",
        "07b7806b854b50d4d00d96a23236c97b42d280025e99cec10c793936084f1e02",
    ),
    (
        "20261115142130_document_storage_capacity.sql",
        "e679b74a32858fb9e6d638e890282cba6c59858098f19f4df90ba8c5c7ef9dbe",
    ),
];

const REVIEWED_M4_PINNED: [(&str, &str); 3] = [
    (
        "20261115154942_profile_avatar_selection.sql",
        "90f09db02e06ce7e2445e63c65130e557f78d4552992afcb7ca9178c0623b197",
    ),
    (
        "20261115155038_resource_comments.sql",
        "476f360ad3bf9c3674bb4daae78766492b626c95f5b1cf161b649f5c1036d9ac",
    ),
    (
        "20261115155208_cbw_building_block_templates.sql",
        "2bede4f4375b2c0d3a5840e462ad159a143757d041d229d6521f3ffc8305c3f1",
    ),
];

struct MigrationEntry {
    file: &'static str,
    version: &'static str,
    source: &'static str,
}

struct M4ReviewContext {
    baseline: Vec<MigrationEntry>,
    pending: Vec<MigrationEntry>,
}

fn load_m4_review_context() -> Result<M4ReviewContext, QaError> {
    let last_m4_version = &REVIEWED_M4_PINNED[REVIEWED_M4_PINNED.len() - 1].0[..14];
    let mut actual_files: Vec<&str> = migration_names()?
        .into_iter()
        .filter(|name| &name[..14] <= last_m4_version)
        .collect();
    actual_files.sort_unstable();

    let mut expected_files: Vec<&str> = M4_BASELINE_PINNED
        .iter()
        .chain(REVIEWED_M4_PINNED.iter())
        .map(|(file, _)| *file)
        .collect();
    expected_files.sort_unstable();

    assert_eq!(
        actual_files, expected_files,
        "M4 review requires exactly the pinned 14+3 source files."
    );

    let mut baseline = Vec::with_capacity(M4_BASELINE_PINNED.len());
    for &(file, expected_sha256) in &M4_BASELINE_PINNED {
        let source = read_migration_text(file)?;
        assert_eq!(
            sha256_hex(source.as_bytes()),
            expected_sha256,
            "Pinned migration source hash differs: {file}"
        );
        baseline.push(MigrationEntry {
            file,
            version: &file[..14],
            source,
        });
    }

    let mut pending = Vec::with_capacity(REVIEWED_M4_PINNED.len());
    for &(file, expected_sha256) in &REVIEWED_M4_PINNED {
        let source = read_migration_text(file)?;
        assert_eq!(
            sha256_hex(source.as_bytes()),
            expected_sha256,
            "Pinned migration source hash differs: {file}"
        );
        pending.push(MigrationEntry {
            file,
            version: &file[..14],
            source,
        });
    }

    Ok(M4ReviewContext { baseline, pending })
}

fn validate_m4_history(history: &Value, context: &M4ReviewContext) -> bool {
    let arr = history
        .as_array()
        .expect("Expected exported migration history array.");
    assert!(
        arr.len() == 14 || arr.len() == 17,
        "Only the complete 14-entry baseline or exact 17-entry completed M4 history is reviewable; partial/extra history is refused."
    );

    let mut by_version: HashMap<&str, &str> = HashMap::with_capacity(arr.len());
    for entry in arr {
        let obj = entry.as_object().expect("Malformed history row.");
        assert!(
            obj.keys().all(|key| key == "version" || key == "source"),
            "Malformed history row."
        );
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .expect("Malformed history row.");
        let source = obj
            .get("source")
            .and_then(Value::as_str)
            .expect("Malformed history row.");
        assert!(
            !by_version.contains_key(version),
            "Duplicate migration history."
        );
        by_version.insert(version, source);
    }

    let expected_iter: Box<dyn Iterator<Item = &MigrationEntry>> = if arr.len() == 14 {
        Box::new(context.baseline.iter())
    } else {
        Box::new(context.baseline.iter().chain(context.pending.iter()))
    };
    for entry in expected_iter {
        assert_eq!(
            by_version.get(entry.version).copied(),
            Some(entry.source),
            "History is missing or differs from exact reviewed source: {}",
            entry.version
        );
    }

    let last_baseline = context
        .baseline
        .last()
        .expect("baseline must be non-empty")
        .version;
    assert!(
        context
            .pending
            .iter()
            .all(|entry| entry.version > last_baseline),
        "M4 must be a strictly forward transition."
    );

    arr.len() == 17
}

const HISTORY_QUERY: &str = "select coalesce(json_agg(json_build_object('version',version,'source',statements[1]) order by version),'[]'::json)::text from supabase_migrations.schema_migrations";

/// Renders the rehearsal fixture's actual migration history without rewriting existing source files.
fn history_insert(entry: &MigrationEntry) -> String {
    let name = &entry.file[15..entry.file.len() - 4];
    format!(
        "insert into supabase_migrations.schema_migrations(version,name,statements) values({},{},array[{}]);",
        q(entry.version),
        q(name),
        q(entry.source),
    )
}

/// Creates reproducible fictional UUIDs for deliberately prepared historical data.
fn id(n: u64) -> String {
    format!("f4000000-0000-4000-8000-{n:012}")
}

const ROLE_COLUMNS: &str = "oid,rolname,rolsuper,rolinherit,rolcreaterole,rolcreatedb,rolcanlogin,rolreplication,rolconnlimit,rolvaliduntil,rolbypassrls,rolconfig";
const MEMBER_COLUMNS: &str = "roleid,member,grantor,admin_option,inherit_option,set_option";

fn snapshot_sql() -> String {
    format!(
        "
create temporary table m4_old_rows(schema_name text,table_name text,column_names text,before_rows jsonb);
create temporary table m4_old_roles as select {ROLE_COLUMNS} from pg_roles;
create temporary table m4_old_memberships as select {MEMBER_COLUMNS} from pg_auth_members;
do $snapshot$ declare r record; cols text; rows jsonb; begin
 for r in select n.nspname,c.relname,c.oid from pg_class c join pg_namespace n on n.oid=c.relnamespace where c.relkind='r' and n.nspname in('public','private','auth') loop
  select string_agg(format('%I',attname),',' order by attnum) into cols from pg_attribute where attrelid=r.oid and attnum>0 and not attisdropped;
  execute format('select coalesce(jsonb_agg(to_jsonb(old_columns)),''[]''::jsonb) from (select %s from %I.%I) old_columns',cols,r.nspname,r.relname) into rows;
  insert into m4_old_rows values(r.nspname,r.relname,cols,rows);
 end loop;
end;$snapshot$;
"
    )
}

fn preservation_sql() -> String {
    format!(
        "
do $preserved$ declare r record; missing bigint; after_count bigint; expected_new integer; begin
 for r in select * from m4_old_rows loop
  execute format('select count(*) from (select value from jsonb_array_elements($1) except all select to_jsonb(old_columns) from (select %s from %I.%I) old_columns) missing',r.column_names,r.schema_name,r.table_name) into missing using r.before_rows;
  if missing<>0 then raise exception 'M4 old row changed in %.%',r.schema_name,r.table_name; end if;
  execute format('select count(*) from %I.%I',r.schema_name,r.table_name) into after_count;
  expected_new=case when r.schema_name='public' and r.table_name='course_templates' then 22 else 0 end;
  if after_count<>jsonb_array_length(r.before_rows)+expected_new then raise exception 'Unexpected M4 additions in %.%',r.schema_name,r.table_name; end if;
 end loop;
 if exists((select {ROLE_COLUMNS} from pg_roles except all select * from m4_old_roles) union all (select * from m4_old_roles except all select {ROLE_COLUMNS} from pg_roles)) then raise exception 'Native role attributes changed'; end if;
 if exists((select {MEMBER_COLUMNS} from pg_auth_members except all select * from m4_old_memberships) union all (select * from m4_old_memberships except all select {MEMBER_COLUMNS} from pg_auth_members)) then raise exception 'Native role membership changed'; end if;
end;$preserved$;
"
    )
}

fn strip_begin_commit(source: &str) -> &str {
    let trimmed_start = source.trim_start();
    let without_begin =
        if trimmed_start.len() >= 6 && trimmed_start[..6].eq_ignore_ascii_case("begin;") {
            trimmed_start[6..].trim_start()
        } else {
            source
        };
    let trimmed_end = without_begin.trim_end();
    if trimmed_end.len() >= 7
        && trimmed_end[trimmed_end.len() - 7..].eq_ignore_ascii_case("commit;")
    {
        trimmed_end[..trimmed_end.len() - 7].trim_end()
    } else {
        without_begin
    }
}

/// Only these three source-hash-verified bodies are joined inside this temporary
/// database test. The production review-plan tool exposes no apply operation.
fn atomic_rehearsal(context: &M4ReviewContext, poison: &str) -> String {
    let pending_sql = context
        .pending
        .iter()
        .map(|entry| {
            format!(
                "{}\n{}",
                strip_begin_commit(entry.source),
                history_insert(entry)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "begin;\n{}{}\n{}\n{}\ncommit;",
        snapshot_sql(),
        pending_sql,
        poison,
        preservation_sql()
    )
}

#[tokio::test]
async fn db_m4_preservation() {
    if !qa::require_portal_test_mode("db_m4_preservation") {
        return;
    }

    with_test_database(
        "review_preservation",
        TestDatabaseOptions::migrations_through("20261115142130"),
        |db: Arc<TestDatabase>| async move {
            let context = load_m4_review_context()?;
            let baseline_inserts = context
                .baseline
                .iter()
                .map(history_insert)
                .collect::<Vec<_>>()
                .join("\n");

            db.sql(&format!(
                "
 create schema supabase_migrations;create table supabase_migrations.schema_migrations(version text primary key,name text,statements text[]);
 {baseline_inserts}
 insert into auth.users(id,email) values
 ('{}','preservation-admin@example.invalid'),('{}','preservation-teacher@example.invalid'),
 ('{}','preservation-client@example.invalid'),('{}','preservation-learner@example.invalid');
 update public.profiles set display_name=case id when '{}' then 'Preserved teacher' else 'Prior fictional profile' end,bio_de='Unveränderte Biografie',phone='+49 000 000',time_zone='Australia/Brisbane';
 insert into public.user_roles(user_id,role) values('{}','admin'),('{}','lecturer'),('{}','client'),('{}','participant');
 insert into public.profile_details(user_id,country,languages,labels,teaching_experience) values('{}','DE',array['Deutsch','English'],array['Prior label'],'Prior teaching history');
 insert into public.organisations(id,name,country,time_zone) values('{}','Prior fictional organisation','DE','Europe/Berlin');
 insert into public.client_organisation_memberships(user_id,organisation_id) values('{}','{}');
 insert into public.organisation_private_details(organisation_id,private_notes) values('{}','Prior private note');
 insert into public.organisation_contacts(organisation_id,name,email,notes) values('{}','Prior fictional contact','contact@example.invalid','Prior contact note');
 insert into public.course_templates(id,title,description,syllabus,prerequisites) values('{}','Edited prior template','Prior description','User-edited prior syllabus','Prior prerequisites');
 insert into public.course_runs(id,template_id,organisation_id,time_zone) values('{}','{}','{}','Europe/Berlin');
 insert into public.course_sessions(id,course_run_id,starts_at,ends_at) values('{}','{}','2026-01-02T08:00:00Z','2026-01-02T12:00:00Z');
 insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms) values('{}','{}','Prior accepted work','Prior fictional organisation','online','filled',2250,2250,'EUR','fixed_total','Prior accepted terms');
 insert into public.job_sessions(id,job_id,course_session_id,starts_at,ends_at) values('{}','{}','{}','2026-01-02T08:00:00Z','2026-01-02T12:00:00Z');
 insert into public.contracts(id,user_id,status,effective_from,expires_at,version,title) values('{}','{}','active','2025-01-01','2040-01-01',1,'Prior executed contract metadata');
 insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,rate_unit,terms,terms_version,contract_id) values('{}','{}','{}','{}',2250,2250,'EUR','fixed_total','Prior accepted terms',1,'{}');
 insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at) values('{}','{}','2026-01-02T08:00:00Z','2026-01-02T12:00:00Z');
 insert into public.personal_events(user_id,title,starts_at,ends_at,time_zone) values('{}','Prior private event','2038-09-01T01:00Z','2038-09-01T02:00Z','Australia/Brisbane');
 insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by) values('{}','{}','completed','{}');
 insert into public.course_reviews(course_run_id,lecturer_id,reviewer_id,rating,comment) values('{}','{}','{}',4,'Prior enrolled feedback');
 insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{}','{}','{}','personal','invoice','Prior invoice.pdf','application/pdf',224,'clean','{}');
 insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,scanner_version,status) values('{}','{}','{}','{}',1,'prior/private/object.pdf','Prior invoice.pdf','application/pdf',224,repeat('a',64),'Prior scanner metadata','clean');
 update public.documents set current_version_id='{}' where id='{}';
 insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,status,client_id,labels) values('{}','{}','PRESERVED-1','2026-01-03','2026-02-03','EUR',2250,'{}','paid','{}',array['Prior invoice label']);
 insert into public.invoice_items(invoice_id,claim_id) values('{}','{}');
 insert into public.payment_records(invoice_id,amount,currency,paid_at,reference,recorded_by,client_id) values('{}',2250,'EUR','2026-01-04','Prior tracked payment','{}','{}');
 update private.document_storage_limits set total_quota_bytes=11811160064,owner_quota_bytes=2147483648 where singleton;
 ",
                id(1), id(2),
                id(3), id(4),
                id(2),
                id(1), id(2), id(3), id(4),
                id(2),
                id(10),
                id(3), id(10),
                id(10),
                id(10),
                id(11),
                id(12), id(11), id(10),
                id(13), id(12),
                id(14), id(12),
                id(15), id(14), id(13),
                id(16), id(2),
                id(17), id(14), id(2), id(18), id(16),
                id(17), id(2),
                id(2),
                id(12), id(4), id(1),
                id(12), id(2), id(4),
                id(20), id(2), id(2), id(21),
                id(22), id(20), id(2), id(23),
                id(22), id(20),
                id(24), id(2), id(22), id(25),
                id(24), id(17),
                id(24), id(1), id(26),
            ))
            .await?;

            let before = db.sql_json(HISTORY_QUERY).await?;
            assert!(!validate_m4_history(&before, &context));
            println!(
                "PASS Exact 14 baseline with fictional profiles/roles, edited course, accepted fees, invoice/payment/file metadata, private event and custom quotas is loaded"
            );

            let poison_err = db
                .sql(&atomic_rehearsal(
                    &context,
                    &format!(
                        "update public.profiles set display_name='Deliberate preservation failure' where id='{}';",
                        id(2)
                    ),
                ))
                .await
                .expect_err("expected M4 old row changed error");
            assert!(
                poison_err.matches("M4 old row changed"),
                "expected 'M4 old row changed', got: {poison_err}"
            );

            assert_eq!(
                db.sql("select count(*) from supabase_migrations.schema_migrations")
                    .await?,
                "14"
            );
            assert_eq!(
                db.sql("select coalesce(to_regclass('public.profile_avatars')::text,'')")
                    .await?,
                ""
            );
            assert_eq!(
                db.sql(&format!(
                    "select display_name from public.profiles where id='{}'",
                    id(2)
                ))
                .await?,
                "Preserved teacher"
            );
            println!(
                "PASS Deliberate old-row mutation aborts all 3 migrations atomically, retaining 14 history entries and old data"
            );

            db.sql(&atomic_rehearsal(&context, "")).await?;
            let after = db.sql_json(HISTORY_QUERY).await?;
            assert!(validate_m4_history(&after, &context));
            assert_eq!(
                db.sql("select count(*) from public.building_blocks").await?,
                "22"
            );
            assert_eq!(
                db.sql("select count(*) from public.building_block_sources")
                    .await?,
                "24"
            );
            assert_eq!(
                db.sql("select count(*) from public.course_templates").await?,
                "23"
            );
            assert_eq!(
                db.sql(
                    "select total_quota_bytes||'/'||owner_quota_bytes from private.document_storage_limits"
                )
                .await?,
                "11811160064/2147483648"
            );
            println!(
                "PASS Exact reviewed 14->17 rehearsal preserves every old column/row/ID, role flags/memberships and custom quotas while adding only 22 templates/24 sources"
            );

            assert!(validate_m4_history(&after, &context));
            println!(
                "PASS Completed 17 history validates without offering another application; native Auth passwords/permission and Storage bytes are outside this stub rehearsal"
            );
            println!("\n4 M4 preservation PostgreSQL checks passed (temporary database only).");
            Ok(())
        },
    )
    .await
    .expect("db_m4_preservation failed");
}

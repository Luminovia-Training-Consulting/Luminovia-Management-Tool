//! Ported from `scripts/reviewed-upgrade-retention-db-tests.mjs`.
//! Replays a historical installation and verifies retained data through the real updater SQL.

use crate::qa::{
    self, QaError,
    db::{TestDatabase, TestDatabaseOptions, q, replay_fixture_history, with_test_database},
    util::{migration_names, random_uuid, read_migration_text, sha256_hex},
};
use luminovia_backend::hex::encode_lower;
use sea_query::{ColumnDef, ColumnType, Expr, Func, Order, PostgresQueryBuilder, Query, Table};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

const UNWRAPPED: [(&str, &str); 5] = [
    (
        "20261123021230_job_material_archiving.sql",
        "6f818242ba0b1da6f4e001f1ca1b374940cc329c36be49564a6c0e9fe59fafd2",
    ),
    (
        "20261126205000_lms_portfolio_lifecycle.sql",
        "51ea63a26ae826ca177ed5a5c300730d11339ba8df7facf1be86429a9f7d8da5",
    ),
    (
        "20261202120839_delivery_details_for_standard_learners.sql",
        "1af2468506fe28aa26ad29b4dbac6f871fcfec71800fa01377e6201cf13be8a4",
    ),
    (
        "20261203143000_english_default_profile_locale.sql",
        "a95b69fbca6231edc433a727a25988a81d9e9e2728c22ef7b01ca041a0cef76d",
    ),
    (
        "20261203143100_exact_company_request_read.sql",
        "e7f7c2952b40bc2f9416aef07f60f4c75e24e427398a5798f5d477c4ac1e094b",
    ),
];

fn journal_bootstrap_sql() -> String {
    let table = Table::create()
        .table(("supabase_migrations", "schema_migrations"))
        .if_not_exists()
        .col(ColumnDef::new("version").text().primary_key())
        .col(ColumnDef::new("statements").array(ColumnType::Text))
        .col(ColumnDef::new("name").text())
        .to_string(PostgresQueryBuilder);
    format!("CREATE SCHEMA IF NOT EXISTS supabase_migrations;\n{table};")
}

fn journal_lock_sql() -> String {
    let key = Func::cust("pg_catalog.hashtext").arg("luminovia.schema_migrations");
    let mut query = Query::select()
        .expr(Func::cust("pg_catalog.pg_advisory_xact_lock").arg(key))
        .to_string(PostgresQueryBuilder);
    query.push(';');
    query
}

fn journal_insert_sql(version: &str, name: &str, source: &str) -> String {
    let bytes = Func::cust("pg_catalog.decode")
        .arg(encode_lower(source.as_bytes()))
        .arg("hex");
    let text = Func::cust("pg_catalog.convert_from").arg(bytes).arg("UTF8");
    let statements = Func::cust("pg_catalog.string_to_array").arg(text).arg("");
    let mut query = Query::insert()
        .into_table(("supabase_migrations", "schema_migrations"))
        .columns(["version", "name", "statements"])
        .values_panic([Expr::val(version), Expr::val(name), statements.into()])
        .to_string(PostgresQueryBuilder);
    query.push(';');
    query
}

fn updater_history_query() -> String {
    let rows = Query::select()
        .columns(["version", "statements"])
        .from(("supabase_migrations", "schema_migrations"))
        .order_by("version", Order::Asc)
        .limit(4097)
        .take();
    Query::select()
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("history_row")))
        .from_subquery(rows, "history_row")
        .order_by(("history_row", "version"), Order::Asc)
        .to_string(PostgresQueryBuilder)
}

fn keyword<'a>(input: &'a str, expected: &str) -> Option<&'a str> {
    let (word, rest) = input.split_at_checked(expected.len())?;
    word.eq_ignore_ascii_case(expected).then_some(rest)
}

fn envelope(source: &str) -> Option<(&str, &str)> {
    let mut input = source.trim_start();
    while input.starts_with("--") {
        input = input.split_once('\n')?.1.trim_start();
    }
    let rest = keyword(input, "BEGIN")?;
    let mut tail = rest.trim_start();
    if tail.len() < rest.len()
        && let Some(after) = keyword(tail, "TRANSACTION")
    {
        tail = after.trim_start();
    }
    let body = tail.strip_prefix(';')?;
    let opening = &source[..source.len() - body.len()];
    let trimmed = body.trim_end();
    let (inner, closing) = trimmed.split_at_checked(trimmed.len().checked_sub("COMMIT;".len())?)?;
    if !closing.eq_ignore_ascii_case("COMMIT;")
        || inner
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace() && c != ';')
        || inner.rsplit('\n').next()?.contains("--")
    {
        return None;
    }
    Some((opening, inner))
}

fn maintenance_replay(filename: &str, source: &str, timeout: u64) -> Result<String, QaError> {
    if !(1..=240_000).contains(&timeout) {
        return Err(QaError::new("Invalid migration transaction budget."));
    }
    let version = &filename[..14];
    let name = &filename[15..filename.len() - 4];
    if source.len() > (32 << 20)
        || source.contains('\0')
        || source.contains(&format!("$candidate_history_{version}$"))
    {
        return Err(QaError::new("Invalid migration source."));
    }
    let (opening, body, padding) = match UNWRAPPED.iter().find(|(path, _)| *path == filename) {
        Some((_, digest)) if sha256_hex(source.as_bytes()) == *digest => ("BEGIN;", source, "\n"),
        Some(_) => {
            return Err(QaError::new(format!(
                "Migration requires a transaction envelope: {filename}"
            )));
        }
        None => {
            let (opening, inner) = envelope(source).ok_or_else(|| {
                QaError::new(format!(
                    "Migration requires a transaction envelope: {filename}"
                ))
            })?;
            (opening, inner, "")
        }
    };
    let statement = timeout.min(180_000);
    let lock = journal_lock_sql();
    let record = journal_insert_sql(version, name, source);
    Ok(format!(
        "{opening}\nSET LOCAL lock_timeout = 5000;\n\
         SET LOCAL statement_timeout = {statement};\n\
         SET LOCAL transaction_timeout = {timeout};\n\
         {lock}\n{padding}{body}{padding}{record}\nCOMMIT;\n"
    ))
}

fn is_migration_filename(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".sql") else {
        return false;
    };
    let Some((version, label)) = stem.split_once('_') else {
        return false;
    };
    version.len() == 14
        && version.bytes().all(|b| b.is_ascii_digit())
        && !label.is_empty()
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn pending_commands(
    names: &[&str],
    history_output: &str,
) -> Result<BTreeMap<String, String>, QaError> {
    let mut applied = HashSet::new();
    for line in history_output.lines().filter(|l| !l.trim().is_empty()) {
        let row: Value = serde_json::from_str(line)?;
        if let Some(version) = row.get("version").and_then(Value::as_str) {
            applied.insert(version.to_owned());
        }
    }
    let mut sources = BTreeMap::new();
    for &name in names {
        if applied.contains(&name[..14]) {
            continue;
        }
        let source = read_migration_text(name)?;
        let wrapped = maintenance_replay(name, source, 240_000)?;
        sources.insert(name.to_owned(), wrapped);
    }
    Ok(sources)
}

async fn apply_migrations(
    db: &TestDatabase,
    names: &[&str],
    history_query: &str,
) -> Result<usize, QaError> {
    let history_output = db.sql(history_query).await?;
    let sources = pending_commands(names, &history_output)?;
    let count = sources.len();
    if !sources.is_empty() {
        replay_fixture_history(db.container(), db.database(), Some(&sources), None, None).await?;
    }
    Ok(count)
}

fn verify_baseline_migrations() -> Result<(Vec<&'static str>, Vec<&'static str>), QaError> {
    let files: Vec<&'static str> = migration_names()?
        .into_iter()
        .filter(|name| is_migration_filename(name))
        .collect();
    let baseline: Vec<&'static str> = files
        .iter()
        .copied()
        .filter(|file| &file[..file.len() - 4] <= "20261115180559_finite_schedule_intervals")
        .collect();
    let mut source_hashes = Vec::with_capacity(baseline.len());
    for &file in &baseline {
        source_hashes.push(sha256_hex(read_migration_text(file)?.as_bytes()));
    }
    // Exact ordered source hashes of the 18 migrations in release bb322746.
    assert_eq!(baseline.len(), 18);
    let combined = format!("{}\n", source_hashes.join("\n"));
    assert_eq!(
        sha256_hex(combined.as_bytes()),
        "7621e2d1dd4a530a6a9e0628701ae23b0ae4a8856272a1ea35d17c54433e4afb"
    );
    Ok((files, baseline))
}

#[tokio::test]
async fn db_reviewed_upgrade_retention() {
    if !qa::require_portal_test_mode("db_reviewed_upgrade_retention") {
        return;
    }

    with_test_database(
        "reviewed_upgrade_retention",
        TestDatabaseOptions::migrations_through("00000000000000"),
        |db: Arc<TestDatabase>| async move {
            let (files, baseline) = verify_baseline_migrations()?;
            let bootstrap = journal_bootstrap_sql();
            let history_query = updater_history_query();

            db.sql(&bootstrap).await?;
            assert_eq!(apply_migrations(&db, &baseline, &history_query).await?, 18);

            let teacher = random_uuid();
            let learner = random_uuid();
            let peer = random_uuid();
            let administrator = random_uuid();
            let organisation = random_uuid();
            let template = random_uuid();
            let course = random_uuid();
            let job = random_uuid();
            let claim = random_uuid();
            let contract = random_uuid();
            let invoice = random_uuid();
            let contract_file = random_uuid();
            let invoice_file = random_uuid();

            db.sql(&format!(
                "
            insert into auth.users(id,email,email_confirmed_at) values
              ({t},'teacher@example.invalid',now()), ({l},'learner@example.invalid',now()),
              ({p},'peer@example.invalid',now()), ({a},'admin@example.invalid',now());
            insert into public.user_roles(user_id,role) values
              ({t},'lecturer'),({l},'participant'),({p},'lecturer'),({a},'admin');
            insert into public.organisations(id,name) values ({org},'Fictional Academy');
            insert into public.course_templates(id,title) values ({tpl},'Fictional course');
            insert into public.course_runs(id,template_id,organisation_id,time_zone,published)
              values ({crs},{tpl},{org},'Australia/Brisbane',true);
            insert into public.course_sessions(course_run_id,starts_at,ends_at)
              values ({crs},'2026-01-08T00:00:00Z','2026-01-08T05:00:00Z');
            insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by)
              values ({crs},{l},'completed',{t});
            insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
              values ({job},{crs},'Fictional course','Fictional Academy','online','filled',620,'AUD','fixed_total',620,'Retained conditions');
            with documents as (
              insert into public.documents(owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
              select {t},{t},'personal',kind,kind||'.pdf','application/pdf',180,'clean',gen_random_uuid()
              from (values ('contract'),('invoice')) fixture(kind) returning id,kind,original_name
            )
            insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status)
              select case kind when 'contract' then {cf}::uuid else {inf}::uuid end,id,{t},gen_random_uuid(),1,
                'fictional/'||original_name,original_name,'application/pdf',180,repeat(case kind when 'contract' then 'c' else 'b' end,64),'clean'
              from documents;
            insert into public.contracts(id,user_id,status,effective_from,version,document_version_id,document_sha256)
              values ({con},{t},'active','2026-01-01T00:00:00Z',1,{cf},repeat('c',64));
            insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version,contract_id)
              values ({clm},{job},{t},gen_random_uuid(),620,'AUD','fixed_total',620,'Retained conditions',1,{con});
            insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
              values ({clm},{t},'2026-01-08T00:00:00Z','2026-01-08T05:00:00Z');
            insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,status,client_id)
              values ({inv},{t},'FIX-2026-01','2026-01-09','2026-02-09','AUD',620,{inf},'approved',gen_random_uuid());
            insert into public.invoice_items(invoice_id,claim_id) values ({inv},{clm});
            insert into public.payment_records(invoice_id,amount,currency,paid_at,recorded_by,client_id)
              values ({inv},200,'AUD','2026-01-15T00:00:00Z',{t},gen_random_uuid());
            update private.document_storage_limits set total_quota_bytes=8589934592, owner_quota_bytes=536870912 where singleton;
        ",
                t = q(&teacher),
                l = q(&learner),
                p = q(&peer),
                a = q(&administrator),
                org = q(&organisation),
                tpl = q(&template),
                crs = q(&course),
                job = q(&job),
                clm = q(&claim),
                con = q(&contract),
                inv = q(&invoice),
                cf = q(&contract_file),
                inf = q(&invoice_file),
            ))
            .await?;

            let room = db
                .actor(&teacher, &format!("select public.create_dm({})", q(&peer)))
                .await?;
            let sent = db
                .actor(
                    &teacher,
                    &format!(
                        "select public.send_message({},'Fictional original chat message',{})",
                        q(&room),
                        q(&random_uuid()),
                    ),
                )
                .await?;
            db.actor(
                &teacher,
                &format!(
                    "select public.edit_message({},'Fictional corrected chat message')",
                    q(&sent),
                ),
            )
            .await?;
            db.actor(
                &peer,
                &format!("select public.mark_chat_read({},{})", q(&room), q(&sent)),
            )
            .await?;

            let snapshot = |encrypted: bool| {
                let db = Arc::clone(&db);
                let course = course.clone();
                let claim = claim.clone();
                let contract = contract.clone();
                let invoice = invoice.clone();
                let contract_file = contract_file.clone();
                let invoice_file = invoice_file.clone();
                let sent = sent.clone();
                let room = room.clone();
                async move {
                    let chat_body_expr = if encrypted {
                        "private.chat_decrypt_text('message:'||id||':'||room_id||':body',body)"
                    } else {
                        "body"
                    };
                    let revision_body_expr = if encrypted {
                        "private.chat_decrypt_text('revision:'||id||':'||message_id||':previous_body',previous_body)"
                    } else {
                        "previous_body"
                    };
                    db.sql_json(&format!(
                        "select jsonb_build_object(
          'accounts', (select jsonb_agg(row(id,email,email_confirmed_at) order by id) from auth.users),
          'roles', (select jsonb_agg(row(user_id,role) order by user_id,role) from public.user_roles),
          'course', (select row(id,organisation_id,time_zone,published) from public.course_runs where id={crs}),
          'enrolment', (select row(user_id,status,enrolled_by) from public.course_enrolments where course_run_id={crs}),
          'claim', (select row(lecturer_id,status,amount,total_amount,currency,terms,contract_id) from public.job_claims where id={clm}),
          'sessions', (select row(starts_at,ends_at,lecturer_id) from public.assignment_sessions where claim_id={clm}),
          'contract', (select row(status,document_version_id,document_sha256) from public.contracts where id={con}),
          'invoice', (select row(number,currency,total_amount,status,document_version_id,due_on) from public.invoices where id={inv}),
          'invoice_item', (select row(claim_id,active) from public.invoice_items where invoice_id={inv}),
          'payment', (select row(amount,currency,paid_at) from public.payment_records where invoice_id={inv}),
          'file_metadata', (select jsonb_agg(row(id,object_path,size_bytes,sha256) order by id)
            from public.document_versions where id in ({cf},{inf})),
          'chat', (select row(room_id,sender_id,client_id,{chat_body_expr},created_at,edited_at)
            from public.messages where id={snt}),
          'chat_revision', (select row(actor_id,action,{revision_body_expr},created_at)
            from public.chat_message_revisions where message_id={snt}),
          'chat_members', (select jsonb_agg(row(user_id,last_read_message_id,last_read_at) order by user_id)
            from public.chat_members where room_id={rm}),
          'quota', (select row(total_quota_bytes, owner_quota_bytes) from private.document_storage_limits where singleton)
        )",
                        crs = q(&course),
                        clm = q(&claim),
                        con = q(&contract),
                        inv = q(&invoice),
                        cf = q(&contract_file),
                        inf = q(&invoice_file),
                        snt = q(&sent),
                        rm = q(&room),
                    ))
                    .await
                }
            };

            let before = snapshot(false).await?;
            assert!(
                before
                    .as_object()
                    .expect("snapshot object")
                    .values()
                    .all(|value| !value.is_null())
            );
            assert_eq!(
                apply_migrations(&db, &files, &history_query).await?,
                files.len() - 18
            );

            let stored_chat = || {
                let db = Arc::clone(&db);
                let sent = sent.clone();
                async move {
                    db.sql_json(&format!(
                        "select jsonb_build_array(
      (select body from public.messages where id={snt}),
      (select previous_body from public.chat_message_revisions where message_id={snt})
    )",
                        snt = q(&sent),
                    ))
                    .await
                }
            };

            let ciphertext = stored_chat().await?;
            for body in ciphertext.as_array().expect("ciphertext array") {
                let s = body.as_str().expect("ciphertext string");
                assert!(s.starts_with("chat-v1:"), "expected chat-v1:, got {s}");
            }
            assert_eq!(snapshot(true).await?, before);
            assert_eq!(apply_migrations(&db, &files, &history_query).await?, 0);
            assert_eq!(stored_chat().await?, ciphertext);
            assert_eq!(snapshot(true).await?, before);

            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select count(*) from public.invoices where id={}", q(&invoice)),
                )
                .await?,
                "1"
            );
            assert_eq!(
                db.actor(
                    &learner,
                    &format!("select count(*) from public.invoices where id={}", q(&invoice)),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    &peer,
                    &format!(
                        "select body from public.chat_messages({}) where id={}",
                        q(&room),
                        q(&sent),
                    ),
                )
                .await?,
                "Fictional corrected chat message"
            );
            let err = db
                .actor(
                    &administrator,
                    &format!("select body from public.chat_messages({})", q(&room)),
                )
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            println!(
                "PASS release bb322746 to {} migrations: retained accounts, courses, contracts, invoice and payment, private chat with revisions and read state, file metadata and selected quotas",
                files.len()
            );
            Ok(())
        },
    )
    .await
    .expect("db_reviewed_upgrade_retention failed");
}

#[tokio::test]
async fn db_reviewed_upgrade_retention_fresh() {
    if !qa::require_portal_test_mode("db_reviewed_upgrade_retention_fresh") {
        return;
    }

    with_test_database(
        "reviewed_upgrade_retention",
        TestDatabaseOptions::migrations_through("00000000000000"),
        |db: Arc<TestDatabase>| async move {
            let (files, _) = verify_baseline_migrations()?;
            let bootstrap = journal_bootstrap_sql();
            let history_query = updater_history_query();

            db.sql(&bootstrap).await?;
            assert_eq!(
                apply_migrations(&db, &files, &history_query).await?,
                files.len()
            );
            assert_eq!(apply_migrations(&db, &files, &history_query).await?, 0);
            println!(
                "PASS fresh database with {} byte-exact migrations and no pending replays",
                files.len()
            );
            Ok(())
        },
    )
    .await
    .expect("db_reviewed_upgrade_retention_fresh failed");
}

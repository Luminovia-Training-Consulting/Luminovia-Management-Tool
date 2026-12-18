//! Ported from `scripts/reviewed-updater-db-tests.mjs`.
//! Prove reviewed updater SQL/history atomicity in an owned disposable database.
//! No live deployment, SMTP, Docker service lifecycle or physical restore is
//! simulated as acceptance here; controller/lock/recovery policy has unit tests.

use luminovia_backend::hex::encode_lower;
use sea_query::{Expr, Func, PostgresQueryBuilder, Query};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};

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

/// Wrap reviewed SQL in the migration planner's transaction and history envelope.
fn migration_command(source: &str, version: &str) -> Result<String, QaError> {
    let filename = format!("{version}_reviewed_fixture.sql");
    let timeout: u64 = 240_000;
    let name = "reviewed_fixture";
    if source.len() > (32 << 20)
        || source.contains('\0')
        || source.contains(&format!("$candidate_history_{version}$"))
    {
        return Err(QaError::new("Invalid migration source."));
    }
    let (opening, inner) = envelope(source).ok_or_else(|| {
        QaError::new(format!(
            "Migration requires a transaction envelope: {filename}"
        ))
    })?;
    let statement = timeout.min(180_000);
    let lock = journal_lock_sql();
    let record = journal_insert_sql(version, name, source);
    Ok(format!(
        "{opening}\nSET LOCAL lock_timeout = 5000;\n\
         SET LOCAL statement_timeout = {statement};\n\
         SET LOCAL transaction_timeout = {timeout};\n\
         {lock}\n{inner}{record}\nCOMMIT;\n"
    ))
}

async fn counter(db: &TestDatabase) -> Result<i64, QaError> {
    let raw = db
        .sql("select value from public.reviewed_fixture where id=1")
        .await?;
    raw.parse::<i64>()
        .map_err(|err| QaError::new(format!("invalid counter '{raw}': {err}")))
}

async fn history(db: &TestDatabase, version: &str) -> Result<i64, QaError> {
    let raw = db
        .sql(&format!(
            "select count(*)\n                     from supabase_migrations.schema_migrations\n                     where version = {}",
            q(version)
        ))
        .await?;
    raw.parse::<i64>()
        .map_err(|err| QaError::new(format!("invalid history count '{raw}': {err}")))
}

#[tokio::test]
async fn db_reviewed_updater() {
    if !qa::require_portal_test_mode("db_reviewed_updater") {
        return;
    }

    with_test_database(
        "reviewed_updater",
        TestDatabaseOptions::migrations_through("00000000000000"),
        |db| async move {
            // Skip application schema replay: these fixtures exercise the actual PG
            // transaction/history boundary independently of current product features.
            db.sql(
                "create schema supabase_migrations;\n\
                 create table supabase_migrations.schema_migrations(version text primary key,name text,statements text[]);\n\
                 create table public.reviewed_fixture(id integer primary key,value integer not null);\n\
                 insert into public.reviewed_fixture values(1,0);",
            )
            .await?;

            let mut checks: usize = 0;

            // Unattended compatible_migration policy is enforced and unit-tested in
            // backend/src/bin/updater/migration.rs; these checks verify PostgreSQL
            // transaction and history atomicity for the wrapped replay envelope.
            let crlf_source = "-- Fictional state rewrite in Köln; 'COMMIT;' remains authored text.\r\nBEGIN;\r\nUPDATE public.reviewed_fixture SET value=value+1;\r\nDO $$ BEGIN PERFORM 'ROLLBACK;'; END $$;\r\nCOMMIT;\r\n";
            db.sql(&migration_command(crlf_source, "20261116120000")?)
                .await?;
            assert_eq!(counter(&db).await?, 1);
            assert_eq!(
                db.sql(&format!(
                    "select statements[1]={} from supabase_migrations.schema_migrations where version='20261116120000'",
                    q(crlf_source),
                ))
                .await?,
                "t"
            );
            checks += 1;
            println!("PASS Reviewed SQL and byte-exact CRLF history commit together");

            let div_zero_source =
                "BEGIN;\nUPDATE public.reviewed_fixture SET value=999;\nSELECT 1/0;\nCOMMIT;\n";
            let err = db
                .sql(&migration_command(div_zero_source, "20261116120100")?)
                .await
                .expect_err("expected division by zero");
            assert!(
                err.matches("22012") || err.matches("division by zero"),
                "expected 22012|division by zero, got {err}"
            );
            assert_eq!(counter(&db).await?, 1);
            assert_eq!(history(&db, "20261116120100").await?, 0);
            checks += 1;
            println!("PASS A later SQL failure rolls back data and exact source history");

            let commit_escape_source =
                "BEGIN;\nUPDATE public.reviewed_fixture SET value=999;\nDO $$ BEGIN COMMIT; END $$;\nCOMMIT;\n";
            let err = db
                .sql(&migration_command(commit_escape_source, "20261116120200")?)
                .await
                .expect_err("expected invalid transaction termination");
            assert!(
                err.matches("2D000") || err.matches("invalid transaction termination"),
                "expected 2D000|invalid transaction termination, got {err}"
            );
            assert_eq!(counter(&db).await?, 1);
            assert_eq!(history(&db, "20261116120200").await?, 0);
            checks += 1;
            println!("PASS A concealed transaction command inside DO cannot escape the envelope");

            let concurrent_source =
                "BEGIN;\nUPDATE public.reviewed_fixture SET value=value+1;\nSELECT pg_sleep(0.05);\nCOMMIT;\n";
            let command = migration_command(concurrent_source, "20261116120300")?;
            let (first, second) = tokio::join!(db.sql(&command), db.sql(&command));
            let loser = match (first, second) {
                (Ok(_), Err(err)) | (Err(err), Ok(_)) => err,
                (Ok(_), Ok(_)) => return Err(QaError::new("expected one concurrent replay to fail")),
                (Err(e1), Err(e2)) => {
                    return Err(QaError::new(format!(
                        "expected one concurrent replay to succeed, got errors: {e1}; {e2}"
                    )));
                }
            };
            assert!(
                loser.matches("23505") || loser.matches("duplicate key"),
                "expected 23505|duplicate key, got {loser}"
            );
            assert_eq!(counter(&db).await?, 2);
            assert_eq!(history(&db, "20261116120300").await?, 1);
            checks += 1;
            println!("PASS Concurrent duplicate history rolls back the losing rewrite");

            println!("{checks} reviewed updater PostgreSQL groups passed.");
            Ok(())
        },
    )
    .await
    .expect("db_reviewed_updater failed");
}

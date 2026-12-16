//! Fixed Academy upgrade guard probes. Rust decides which observations permit replay.
use crate::summary::array;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};

pub(crate) const PROTECTED: [&str; 10] = [
    "auth.users",
    "storage.objects",
    "public.profiles",
    "public.organisations",
    "public.course_runs",
    "public.jobs",
    "public.contracts",
    "public.invoices",
    "public.documents",
    "public.messages",
];

fn scalar(value: Expr) -> String {
    let mut sql = Query::select().expr(value).to_string(PostgresQueryBuilder);
    sql.push(';');
    sql
}

// Session scope is intentional: separate migration transactions commit while
// this same psql session owns the original Academy advisory lock.
pub(crate) fn lock() -> String {
    let key = Func::cust("pg_catalog.hashtextextended")
        .arg("luminovia-academy-migrations")
        .arg(0);
    scalar(Func::cust("pg_catalog.pg_advisory_lock").arg(key).into())
}

pub(crate) fn relations() -> String {
    let mut status = Func::cust("pg_catalog.json_build_object");
    for name in PROTECTED
        .into_iter()
        .chain(["storage.buckets", "private.installation_identity"])
    {
        let present = Expr::from(Func::cust("pg_catalog.to_regclass").arg(name)).is_not_null();
        status = status.arg(name).arg(present);
    }
    let realtime = Query::select()
        .expr(Expr::val(1))
        .from(("pg_catalog", "pg_publication"))
        .and_where(Expr::col("pubname").eq("supabase_realtime"))
        .take();
    scalar(Expr::from(status.arg("realtime").arg(Expr::exists(realtime))).cast_as("text"))
}

pub(crate) fn identity() -> String {
    // All singleton matches must reach the guard so it can reject missing or
    // ambiguous identities instead of quietly choosing one.
    let rows = Query::select()
        .columns(["installation_id", "edition"])
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .take();
    scalar(array(rows).cast_as("text"))
}

pub(crate) fn populated(relation: &str) -> Option<String> {
    // Resolve only the static identifier pair, never caller-provided SQL.
    let (schema, table) = PROTECTED
        .into_iter()
        .find(|name| *name == relation)?
        .split_once('.')?;
    let any_row = Query::select()
        .expr(Expr::val(1))
        .from((schema, table))
        .take();
    Some(scalar(Expr::exists(any_row).cast_as("text")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_survives_individual_commits() {
        assert_eq!(
            lock(),
            "SELECT pg_catalog.pg_advisory_lock(pg_catalog.hashtextextended('luminovia-academy-migrations', 0));"
        );
    }

    #[test]
    fn readiness_observes_every_relation_and_publication() {
        let sql = relations();
        assert_eq!(sql.matches("pg_catalog.to_regclass(").count(), 12);
        for name in PROTECTED
            .into_iter()
            .chain(["storage.buckets", "private.installation_identity"])
        {
            assert!(
                sql.contains(&format!(
                    "'{name}', pg_catalog.to_regclass('{name}') IS NOT NULL"
                )),
                "{sql}"
            );
        }
        assert!(sql.contains("'realtime'"));
        assert!(sql.contains(r#""pg_catalog"."pg_publication""#));
        assert!(sql.contains(r#""pubname" = 'supabase_realtime'"#));
        assert_eq!(sql.matches(';').count(), 1);
    }

    #[test]
    fn identity_keeps_every_matching_row() {
        let sql = identity();
        assert!(sql.contains(r#""installation_id", "edition" FROM "private"."installation_identity" WHERE "singleton""#));
        assert!(sql.contains("pg_catalog.json_agg"));
        assert!(!sql.contains("LIMIT"));
    }

    #[test]
    fn population_checks_accept_only_protected_identifiers() {
        for name in PROTECTED {
            let sql = populated(name).unwrap();
            let (schema, table) = name.split_once('.').unwrap();
            assert!(sql.contains(&format!(r#"FROM "{schema}"."{table}""#)));
            assert!(sql.contains("EXISTS") && sql.contains(" AS text"));
        }
        for unknown in [
            "",
            "storage.buckets",
            "private.installation_identity",
            "users",
            "auth.users;",
            "auth.users ",
        ] {
            assert!(populated(unknown).is_none());
        }
    }
}

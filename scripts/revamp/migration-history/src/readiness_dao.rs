//! Input-free probes for the isolated Supabase upgrade rehearsal.
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};

fn scalar(value: Expr) -> String {
    let mut statement = Query::select().expr(value).to_string(PostgresQueryBuilder);
    statement.push_str(";\n");
    statement
}

pub(crate) fn ready() -> String {
    let present = |name: &'static str| {
        Expr::from(Func::cust("pg_catalog.to_regclass").arg(name)).is_not_null()
    };
    let realtime = Query::select()
        .expr(Expr::val(1))
        .from(("pg_catalog", "pg_publication"))
        .and_where(Expr::col("pubname").eq("supabase_realtime"))
        .take();
    // The psql caller compares the full word "true", not the boolean display "t".
    scalar(
        present("auth.users")
            .and(present("storage.buckets"))
            .and(Expr::exists(realtime))
            .cast_as("text"),
    )
}

pub(crate) fn size() -> String {
    scalar(
        Func::cust("pg_catalog.pg_database_size")
            .arg(Func::cust("pg_catalog.current_database"))
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_requires_auth_storage_and_realtime_as_text() {
        let sql = ready();
        for name in ["auth.users", "storage.buckets"] {
            assert!(sql.contains(&format!("pg_catalog.to_regclass('{name}') IS NOT NULL")));
        }
        assert_eq!(sql.matches(" AND ").count(), 2);
        assert!(sql.contains("EXISTS"));
        assert!(sql.contains(r#""pg_catalog"."pg_publication""#));
        assert!(sql.contains(r#""pubname" = 'supabase_realtime'"#));
        assert!(sql.contains(" AS text"));
        assert!(sql.ends_with(";\n"));
    }

    #[test]
    fn size_only_reads_the_connected_database() {
        assert_eq!(
            size(),
            "SELECT pg_catalog.pg_database_size(pg_catalog.current_database());\n"
        );
    }
}

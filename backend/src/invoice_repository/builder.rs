//! Single SQLx trust boundary for SeaQuery statements. Identifiers, functions
//! and cast names must be fixed in the DAO. Input values go through the binder.
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder};
use sea_query_sqlx::{SqlxBinder, SqlxValues};
use sqlx::AssertSqlSafe;

pub fn statement(query: &impl SqlxBinder) -> (AssertSqlSafe<String>, SqlxValues) {
    let (sql, args) = query.build_sqlx(PostgresQueryBuilder);
    (rendered(sql), args)
}

// Only this module may vouch for output from the typed builders.
fn rendered(sql: String) -> AssertSqlSafe<String> {
    AssertSqlSafe(sql)
}

#[cfg(test)]
pub(super) fn fixture_table(table: &sea_query::TableCreateStatement) -> AssertSqlSafe<String> {
    rendered(table.build(PostgresQueryBuilder))
}

pub fn text(column: &'static str) -> Expr {
    Expr::col(column).cast_as("text")
}

pub fn uuid(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as("uuid")
}

/// Bind one array even for large batches. Keep the indexed UUID column uncast.
pub fn uuid_set(column: &'static str, keys: &[impl AsRef<str>]) -> Expr {
    let ids: Vec<String> = keys.iter().map(|s| s.as_ref().to_owned()).collect();
    Expr::col(column).eq(sea_query::extension::postgres::PgFunc::any(
        Expr::val(ids).cast_as("text[]").cast_as("uuid[]"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::Query;
    #[test]
    fn text_values_are_bound_separately() {
        let value = "O'Brien – Köln";
        let (sql, _) = statement(
            Query::select()
                .expr(text("id"))
                .from(("private", "market_views"))
                .and_where(Expr::col("name").eq(value)),
        );
        assert!(!sql.0.contains(value));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains(r#""private"."market_views""#));
    }
}

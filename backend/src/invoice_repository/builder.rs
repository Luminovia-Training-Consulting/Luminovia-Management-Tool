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

/// Escape PostgreSQL `LIKE`/`ILIKE` metacharacters (`\`, `%`, `_`) and wrap in `%...%`.
pub fn literal_pattern(term: &str) -> String {
    let mut pattern = String::with_capacity(term.len() + 2);
    pattern.push('%');
    for ch in term.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern.push('%');
    pattern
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

/// Scalar subquery `(SELECT auth.uid())` so PostgreSQL evaluates it once as an InitPlan per query.
pub fn auth_uid() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            sea_query::Query::select()
                .expr(sea_query::Func::cust("auth.uid"))
                .take()
                .into(),
        ),
    )
}

pub trait SelectFromChecked {
    /// Attach a statically matched `SELECT` projection to an `INSERT` builder.
    /// Every call site pairs a fixed column slice with a fixed `SELECT` list,
    /// verified by the DAO signature and live DB suites.
    fn select_from_checked(&mut self, select: impl Into<sea_query::SelectStatement>) -> &mut Self;
}

impl SelectFromChecked for sea_query::InsertStatement {
    fn select_from_checked(&mut self, select: impl Into<sea_query::SelectStatement>) -> &mut Self {
        match self.select_from(select) {
            Ok(statement) => statement,
            Err(err) => panic!("static INSERT...SELECT column mismatch: {err}"),
        }
    }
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

    #[test]
    fn literal_pattern_escapes_like_metacharacters() {
        assert_eq!(literal_pattern("50%_done\\"), r"%50\%\_done\\%");
        assert_eq!(literal_pattern("plain"), "%plain%");
        assert_eq!(literal_pattern(""), "%%");
    }
}

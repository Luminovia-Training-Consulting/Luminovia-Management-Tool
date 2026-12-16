//! Read the complete installed migration statements for the storage history check.
use sea_query::{Expr, Func, Order, PostgresQueryBuilder, Query};

pub(super) fn render() -> String {
    // One extra row lets the consumer detect an oversized baseline.
    let rows = Query::select()
        .columns(["version", "statements"])
        .from(("supabase_migrations", "schema_migrations"))
        .order_by("version", Order::Asc)
        .limit(785)
        .take();

    Query::select()
        .expr(Func::cust("pg_catalog.row_to_json").arg(Expr::col("history_row")))
        .from_subquery(rows, "history_row")
        .order_by(("history_row", "version"), Order::Asc)
        .to_string(PostgresQueryBuilder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn history_read_matches_the_controllers_exact_grant() {
        let controller = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../deploy/hostinger/updates/updater.py");
        let text = std::fs::read_to_string(controller).unwrap();
        let digest = format!("{:x}", Sha256::digest(render()));
        let grant = format!("STORAGE_HISTORY_QUERY_SHA256 = \"{digest}\"");
        assert_eq!(text.lines().filter(|line| *line == grant).count(), 1);
    }
}

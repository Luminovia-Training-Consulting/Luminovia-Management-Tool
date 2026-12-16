use crate::invoice_repository::builder;
use sea_query::{Condition, Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn projection(table: &'static str, columns: &[&'static str]) -> SelectStatement {
    let mut query = Query::select();
    for column in columns {
        query.column(*column);
    }
    query.from(("private", table));
    query.to_owned()
}

fn candidates(key: &str, version: i32) -> SelectStatement {
    projection("creator_edit_drafts", &[])
        .expr_as(builder::text("id"), "id")
        .expr_as(builder::text("updated_at"), "updated_at")
        .cond_where(
            Condition::all()
                .add(Expr::col("enquiry_id").eq(builder::uuid(key)))
                .add(Expr::col("enquiry_version").eq(version))
                .add(Expr::col("state").eq(Expr::Constant("editing".into()))),
        )
        .to_owned()
}

fn discarded(key: &str) -> SelectStatement {
    projection("creator_edit_drafts", &["revision"])
        .expr_as(builder::text("updated_at"), "updated_at")
        .expr_as(builder::text("enquiry_id"), "enquiry_id")
        .cond_where(
            Condition::all()
                .add(Expr::col("id").eq(builder::uuid(key)))
                .add(Expr::col("state").eq(Expr::Constant("discarded".into()))),
        )
        .to_owned()
}

pub(super) async fn read_candidates(
    db: &mut PgConnection,
    key: &str,
    version: i32,
    mut visit: impl FnMut(PgRow) -> super::super::Result<()>,
) -> super::super::Result<()> {
    let (sql, args) = builder::statement(&candidates(key, version));
    let mut rows = sqlx::query_with(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        visit(row?)?;
    }
    Ok(())
}
pub(super) async fn read_discarded(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = builder::statement(&discarded(key));
    sqlx::query_with(sql, args).fetch_optional(db).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn candidate_values_are_bound() {
        let (sql, _) = builder::statement(&candidates("untrusted-key", 123));
        assert!(!sql.0.contains("untrusted-key"));
        assert!(!sql.0.contains("123"));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains("$2"));
        assert!(sql.0.contains("'editing'"));
    }
}

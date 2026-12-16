use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Condition, Expr, ExprTrait, Order, Query, SelectStatement};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) struct Rows(SelectStatement);

impl Rows {
    pub(super) async fn all(self, db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_all(db).await
    }

    pub(super) async fn optional(self, db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
        let (sql, args) = statement(&self.0);
        sqlx::query_with(sql, args).fetch_optional(db).await
    }
}

pub(super) fn premium() -> Rows {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["enabled", "version"])
        .expr_as(text("updated_at"), "updated_at")
        .from(("private", "class_premium"))
        .order_by("name", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(50001);
    Rows(q)
}

pub(super) fn organisation_access(key: &str) -> Rows {
    let mut q = Query::select();
    q.column("id")
        .from(("private", "class_organisations"))
        .and_where(Expr::col("id").eq(uuid(key)))
        .cond_where(
            Condition::any().add(Expr::col("courses").eq(true)).add(
                Condition::all()
                    .add(Expr::col("edition").eq(Expr::Constant("internal".into())))
                    .add(Expr::col("member").eq(true)),
            ),
        );
    Rows(q)
}

fn directory_rows(table: &'static str, key: &str, columns: &[&'static str]) -> Rows {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(columns.iter().copied())
        .from(("private", table))
        .and_where(Expr::col("organisation_id").eq(uuid(key)))
        .limit(50001);
    Rows(q)
}

pub(super) fn series(key: &str) -> Rows {
    directory_rows("class_series", key, &["name"])
}

pub(super) fn entries(key: &str) -> Rows {
    directory_rows("class_entries", key, &["name", "meeting_url"])
}

pub(super) fn contacts(key: &str) -> Rows {
    directory_rows("class_contacts", key, &["name", "email", "phone"])
}

pub(super) fn selected_contact(key: &str) -> Rows {
    let mut q = Query::select();
    q.expr_as(Expr::col(("s", "contact_id")).cast_as("text"), "contact_id")
        .from_as(("private", "class_defaults"), "s")
        .and_where(Expr::col(("s", "organisation_id")).eq(uuid(key)));
    Rows(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn organisation_access_binds_key_and_preserves_grouping() {
        let value = "untrusted-key";
        let (sql, _) = statement(&organisation_access(value).0);
        assert!(!sql.0.contains(value));
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains(" OR "));
        assert!(sql.0.contains(" AND "));
    }
}

pub(super) async fn lock_company(
    db: &mut PgConnection,
    shared: bool,
) -> Result<Option<PgRow>, Error> {
    let mut q = Query::select();
    q.column("id").from(("private", "class_write_company"));
    if shared {
        q.lock_shared();
    } else {
        q.lock_exclusive();
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn at_capacity(
    db: &mut sqlx::PgConnection,
    limit: u64,
) -> Result<bool, sqlx::Error> {
    let Some(last) = limit.checked_sub(1) else {
        return Ok(true);
    };
    let (sql, args) = crate::invoice_repository::builder::statement(
        sea_query::Query::select()
            .expr(sea_query::Expr::Constant(1.into()))
            .from(("private", "class_write_classes"))
            .limit(1)
            .offset(last),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

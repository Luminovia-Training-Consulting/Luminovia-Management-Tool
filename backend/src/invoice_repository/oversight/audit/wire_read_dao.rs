use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Condition, Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn clear_actor(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("can_clear")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<(bool, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["legacy", "can_clear"])
            .from(("private", "oversight_actor"))
            .cond_where(
                Condition::any()
                    .add(Expr::col("legacy"))
                    .add(Expr::col("activity")),
            ),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn clear_activity(
    db: &mut PgConnection,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "oversight_write_activity"))
            .and_where(Expr::col("id").is_not_null()),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn payments(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("amount"))
            .expr(text("currency"))
            .from(("private", "oversight_payments"))
            .and_where(uuid_set("id", ids))
            .and_where(Expr::col("amount").is_not_null())
            .and_where(Expr::col("currency").is_not_null()),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

/// PostgreSQL's table-wide SHARE ROW EXCLUSIVE mode has no SeaQuery
/// equivalent. Serialize journal clearing against concurrent relay writes.
pub(super) async fn lock_journal(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("lock table private.oversight_write_activity in share row exclusive mode")
        .execute(db)
        .await?;
    Ok(())
}

fn clear_receipts() -> sea_query::WithQuery {
    let pending = Query::select()
        .column("id")
        .from(("private", "auth_clear_pending"))
        .take();
    let mut consumed = sea_query::CommonTableExpression::new();
    consumed.table_name("consumed").query(
        Query::insert()
            .into_table(("private", "auth_clear_receipts"))
            .columns(["id"])
            .select_from(pending)
            .expect("one receipt id")
            .take(),
    );
    let gate = Query::select()
        .expr(Expr::val(1))
        .from(("private", "auth_clear_gate"))
        .take();
    let mut query = sea_query::WithQuery::new();
    query
        .cte(consumed)
        .query(Query::select().expr(Expr::exists(gate)).take());
    query
}
pub fn auth_clear_signature() -> String {
    statement(&clear_receipts()).0.0
}

pub(super) async fn consume(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select().expr(
            Expr::from(
                sea_query::Func::cust("pg_catalog.to_regclass").arg("private.auth_clear_receipts"),
            )
            .is_not_null(),
        ),
    );
    let installed: bool = sqlx::query_scalar_with(sql, args)
        .fetch_one(&mut *db)
        .await?;
    if !installed {
        return Ok(true);
    }
    let (sql, args) = statement(&clear_receipts());
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) struct Journal<'a> {
    pub actions: &'a [String],
    pub from: String,
    pub to: String,
    pub action: String,
    pub search: String,
    pub cursor: Option<(String, String)>,
    pub limit: u64,
}
impl Journal<'_> {
    fn projection(self) -> sea_query::SelectStatement {
        use sea_query::{Func, Order, extension::postgres::PgFunc};
        let time = |stamp: String| Expr::val(stamp).cast_as("text").cast_as("timestamptz");
        let mut query = Query::select();
        for field in ["id", "resource_id", "created_at", "resource_kind"] {
            query.expr_as(text(field), field);
        }
        query
            .columns(["display_name", "action", "changed_fields"])
            .from_as(("private", "oversight_activity"), "e")
            .and_where(Expr::col("action").eq(PgFunc::any(
                Expr::val(self.actions.to_vec()).cast_as("text[]"),
            )))
            .and_where(Expr::col("created_at").gte(time(self.from)))
            .and_where(Expr::col("created_at").lt(time(self.to)));
        if !self.action.is_empty() {
            query.and_where(Expr::col("action").eq(self.action));
        }
        if !self.search.is_empty() {
            let includes = |value: Expr| {
                Func::cust("pg_catalog.strpos")
                    .arg(value)
                    .arg(self.search.clone())
                    .gt(0)
            };
            query.and_where(
                includes(Func::lower(Expr::col("action")).into())
                    .or(includes(Func::lower(Expr::col("display_name")).into()))
                    .or(includes(text("resource_id"))),
            );
        }
        if let Some((at, key)) = self.cursor {
            query.and_where(Expr::tuple([Expr::col("created_at"), Expr::col("id")]).lt(
                Expr::tuple([time(at), crate::invoice_repository::builder::uuid(&key)]),
            ));
        }
        query
            .order_by(("e", "created_at"), Order::Desc)
            .order_by(("e", "id"), Order::Desc)
            .limit(self.limit)
            .take()
    }
    pub(super) async fn read_page(self, db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
        let (sql, args) = statement(&self.projection());
        sqlx::query_with(sql, args).fetch_all(db).await
    }
}
#[test]
fn journal_cursor_and_search_are_bound() {
    let page = Journal {
        actions: &["permitted".into()],
        from: "start".into(),
        to: "stop".into(),
        action: "permitted".into(),
        search: "needle".into(),
        cursor: Some(("time".into(), "cursor".into())),
        limit: 41,
    };
    let (sql, _) = statement(&page.projection());
    assert!(sql.0.contains(r#"("created_at", "id") <"#));
    assert!(
        sql.0
            .contains(r#"ORDER BY "e"."created_at" DESC, "e"."id" DESC"#)
    );
    assert!(!sql.0.contains("needle"));
    assert!(!sql.0.contains("permitted"));
    assert!(auth_clear_signature().contains("auth_clear_gate"));
}

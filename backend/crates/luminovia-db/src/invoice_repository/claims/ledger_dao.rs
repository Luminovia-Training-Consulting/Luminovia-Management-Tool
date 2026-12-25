//! Invoice candidate projections. Keep the financial directory separate from
//! company searches, which must exclude reserved claims.
use super::{Cursor, LIMIT};
use crate::invoice_repository::builder::{literal_pattern, statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Func, LikeExpr, Order, Query, SelectStatement};
use sqlx::{Error, PgConnection, postgres::PgRow};
pub(super) async fn number_exists(db: &mut PgConnection, number: &str) -> Result<bool, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "receivable_numbers"))
            .and_where(Expr::col("number").eq(number.to_owned()))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
pub(super) enum Scope<'a> {
    Finance,
    Selection(&'a [String]),
    Page {
        search: &'a str,
        cursor: &'a Cursor,
        batch: u64,
    },
}
impl Scope<'_> {
    fn projection(self) -> SelectStatement {
        let mut q = Query::select();
        q.expr_as(text("claim_id"), "claim_id")
            .expr_as(text("job_id"), "job_id")
            .column("title")
            .column("currency")
            .expr_as(text("gross_total_amount"), "gross_total_amount")
            .expr_as(text("accepted_at"), "accepted_at")
            .from_as(("private", "receivable_ledger"), "l")
            .and_where(Expr::col("billed").not());
        if !matches!(self, Self::Finance) {
            q.and_where(Expr::col("reserved").is_null());
        }
        let limit = match self {
            Self::Finance => {
                q.expr_as(text("organisation_id"), "organisation_id")
                    .column("organisation_name");
                LIMIT as u64
            }
            Self::Selection(ids) => {
                q.and_where(uuid_set("claim_id", ids));
                50
            }
            Self::Page {
                search,
                cursor,
                batch,
            } => {
                if !search.is_empty() {
                    q.and_where(
                        Expr::from(Func::lower(Expr::col("title")))
                            .like(LikeExpr::new(literal_pattern(search)).escape('\\')),
                    );
                }
                if let (Some(at), Some(key)) = (&cursor.at, &cursor.key) {
                    let stamp = Expr::val(at.clone()).cast_as("text").cast_as("timestamptz");
                    q.and_where(
                        Expr::col("accepted_at")
                            .lt(stamp.clone())
                            .or(Expr::col("accepted_at")
                                .eq(stamp)
                                .and(Expr::col("claim_id").gt(uuid(key)))),
                    );
                }
                batch
            }
        };
        q.order_by(("l", "accepted_at"), Order::Desc)
            .order_by(("l", "claim_id"), Order::Asc)
            .limit(limit)
            .take()
    }
    pub(super) async fn load(self, db: &mut PgConnection) -> Result<Vec<PgRow>, Error> {
        let (sql, args) = statement(&self.projection());
        sqlx::query_with(sql, args).fetch_all(db).await
    }
}
pub(super) async fn invoice_items(
    db: &mut PgConnection,
    invoice: &str,
    ids: &[String],
) -> Result<u64, Error> {
    if ids.is_empty() {
        return Ok(0);
    }
    let mut q = Query::insert();
    q.into_table(("private", "receivable_items"))
        .columns(["claim_id", "invoice_id"]);
    for claim in ids {
        q.values_panic([uuid(claim), uuid(invoice)]);
    }
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
#[test]
fn company_page_hides_reserved_and_walks_mixed_order() {
    let cursor = Cursor {
        at: Some("cursor-time".into()),
        key: Some("claim-key".into()),
        limit: 25,
    };
    let (sql, _) = statement(
        &Scope::Page {
            search: "needle",
            cursor: &cursor,
            batch: 100,
        }
        .projection(),
    );
    assert!(sql.0.contains(r#""reserved" IS NULL"#));
    assert!(sql.0.contains(r#""accepted_at" <"#));
    assert!(sql.0.contains(r#""claim_id" >"#));
    assert!(sql.0.contains("LOWER(") && sql.0.contains("LIKE") && sql.0.contains("ESCAPE"));
    assert!(!sql.0.contains("strpos"));
    assert!(!sql.0.contains("needle"));
    assert!(!sql.0.contains("cursor-time"));
    let (empty, _) = statement(
        &Scope::Page {
            search: "",
            cursor: &cursor,
            batch: 100,
        }
        .projection(),
    );
    assert!(!empty.0.contains("LIKE"));
    let (sql, _) = statement(&Scope::Finance.projection());
    assert!(!sql.0.contains("reserved"));
    assert!(sql.0.contains("organisation_name"));
}

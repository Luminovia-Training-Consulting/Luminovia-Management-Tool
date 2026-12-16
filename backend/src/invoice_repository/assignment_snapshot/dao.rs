//! Storage access for a single locked claim. The only command allowed to
//! see the sealed source is a blind insert, with no output projection.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, InsertStatement, JoinType, Order, Query,
    SelectStatement, WithQuery, extension::postgres::PgExpr,
};
use sqlx::{PgConnection, postgres::PgRow};
use std::sync::LazyLock;

fn check() -> SelectStatement {
    Query::select()
        .exprs(
            [
                "position_id",
                "session_id",
                "starts_at",
                "ends_at",
                "base_mode",
                "slot_mode",
                "base_platform",
                "slot_platform",
                "meeting_url",
            ]
            .map(text),
        )
        .columns([
            "base_venue",
            "slot_venue",
            "company_platform",
            "base_keys",
            "slot_keys",
        ])
        .from(("private", "assignment_snapshot_facts"))
        .limit(50001)
        .take()
}
pub(super) async fn facts(db: &mut PgConnection) -> sqlx::Result<Vec<PgRow>> {
    let (sql, args) = statement(&check());
    sqlx::query_with(sql, args).fetch_all(db).await
}
fn payload(data: String) -> Expr {
    Expr::val(data).cast_as("text").cast_as("jsonb")
}
fn target() -> InsertStatement {
    Query::insert()
        .into_table(("private", "assignment_snapshot_write"))
        .columns(["claim_id", "sessions"])
        .take()
}
fn save(claim: &str, data: String) -> InsertStatement {
    target().values_panic([uuid(claim), payload(data)]).take()
}

fn literal(key: &'static str) -> Expr {
    Expr::Constant(key.into())
}
fn item() -> Expr {
    Expr::col(("e", "item"))
}
// Both omission lists are nonempty and computed in Rust. Extract their keys
// without exposing the source values or serializing them through the app.
fn fragment(column: &'static str, mask: &'static str) -> Expr {
    let keys = Query::select()
        .expr(Func::cust("array_agg").arg(Expr::col("key")))
        .from_function(
            Func::cust("jsonb_array_elements_text").arg(item().get_json_field(literal(mask))),
            "key",
        )
        .take();
    Expr::col(("s", column)).sub(Expr::SubQuery(None, Box::new(keys.into())))
}
fn copy(claim: &str, data: String) -> WithQuery {
    let input = Query::select()
        .expr_as(
            Func::cust("jsonb_array_elements").arg(payload(data)),
            "item",
        )
        .take();
    let slot = item().get_json_field(literal("slot"));
    let matched = Query::select()
        .expr_as(
            item().cast_json_field(literal("index")).cast_as("integer"),
            "n",
        )
        .expr_as(slot.clone(), "slot")
        .column(("s", "position_id"))
        .expr_as(fragment("base", "omit_base"), "base")
        .expr_as(fragment("delta", "omit_delta"), "delta")
        .from_subquery(input, "e")
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_snapshot_sealed"),
            "s",
            Expr::col(("s", "claim_id"))
                .eq(uuid(claim))
                .and(
                    Expr::col(("s", "position_id"))
                        .eq(item().cast_json_field(literal("position")).cast_as("uuid")),
                )
                .and(
                    Expr::col(("s", "session_id"))
                        .eq(slot.cast_json_field(literal("id")).cast_as("uuid")),
                ),
        )
        .take();
    let mut slots = CommonTableExpression::new();
    slots.table_name("slots").materialized(true).query(matched);

    let config = Expr::col("slot")
        .get_json_field(literal("config"))
        .concat(Expr::col("base"))
        .concat(Func::coalesce([
            Expr::col("delta"),
            literal("{}").cast_as("jsonb"),
        ]));
    // No join or intervening operator between this sorted projection and
    // aggregation. Rust supplies the original chronological order explicitly.
    let ordered = Query::select()
        .expr_as(
            Func::cust("jsonb_set")
                .arg(Expr::col("slot"))
                .arg(literal("{config}").cast_as("text[]"))
                .arg(config),
            "entry",
        )
        .from("slots")
        .order_by("n", Order::Asc)
        .take();
    let sessions = Query::select()
        .expr(Func::cust("jsonb_agg").arg(Expr::col("entry")))
        .from_subquery(ordered, "ordered")
        .take();
    let missing = Query::select()
        .column("position_id")
        .from("slots")
        .and_where(Expr::col("position_id").is_null())
        .take();
    let row = Query::select()
        .expr(uuid(claim))
        .expr(Expr::SubQuery(None, Box::new(sessions.into())))
        .and_where(Expr::exists(missing).not())
        .take();
    let mut command = WithQuery::new();
    command.cte(slots).query(
        target()
            .select_from(row)
            .expect("fixed claim and session projection")
            .take(),
    );
    command
}
pub(super) async fn persist(
    db: &mut PgConnection,
    claim: &str,
    data: String,
    sealed: bool,
) -> sqlx::Result<bool> {
    let (sql, args) = if sealed {
        statement(&copy(claim, data))
    } else {
        statement(&save(claim, data))
    };
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub fn assignment_snapshot_signatures() -> [&'static str; 3] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            statement(&check()).0.0,
            statement(&save("", String::new())).0.0,
            statement(&copy("", String::new())).0.0,
        ]
    });
    SQL.each_ref().map(String::as_str)
}

#[test]
fn sealed_data_stays_inside_guarded_blind_write() {
    let [facts, public, sealed] = assignment_snapshot_signatures();
    assert!(!facts.contains("assignment_snapshot_sealed"));
    assert!(!public.contains("assignment_snapshot_sealed"));
    assert!(sealed.contains("assignment_snapshot_sealed"));
    assert!(sealed.contains("ORDER BY"));
    assert!(sealed.contains("EXISTS"));
    assert!(!sealed.contains("RETURNING"));
    let (sql, args) = statement(&copy("other", "secret payload".into()));
    assert_eq!(sql.0, sealed);
    assert_eq!(args.0.0.len(), 3);
    assert!(!sealed.contains("secret payload"));
}

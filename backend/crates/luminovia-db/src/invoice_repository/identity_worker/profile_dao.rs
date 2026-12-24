//! Profile and both sets of preferences are installed atomically. Only a
//! reference collision may be retried, never a conflicting provider ID.
use super::PgConnection;
use crate::invoice_repository::builder::SelectFromChecked as _;
use crate::invoice_repository::{
    activity_dao::wire,
    builder::{statement, uuid},
};
use sea_query::{CommonTableExpression, Expr, InsertStatement, OnConflict, Query, WithQuery};
use std::sync::LazyLock;
fn cte(name: &'static str, write: InsertStatement) -> CommonTableExpression {
    let mut cte = CommonTableExpression::new();
    cte.table_name(name).query(write);
    cte
}
fn initialize(user: &str, reference: String) -> WithQuery {
    let created = Query::insert()
        .into_table(("private", "identity_initial_profile"))
        .columns(["id", "luminovia_user_id"])
        .values_panic([uuid(user), Expr::val(reference)])
        .on_conflict(
            OnConflict::column("luminovia_user_id")
                .do_nothing()
                .to_owned(),
        )
        .returning(Query::returning().columns(["id", "time_zone", "active"]))
        .take();
    let delivery = Query::insert()
        .into_table(("private", "identity_initial_delivery"))
        .columns(["user_id", "time_zone"])
        .select_from_checked(
            Query::select()
                .columns(["id", "time_zone"])
                .from("created")
                .take(),
        )
        .returning_col("user_id")
        .take();
    let inbox = Query::insert()
        .into_table(("private", "identity_initial_inbox"))
        .columns(["user_id"])
        .select_from_checked(Query::select().column("id").from("created").take())
        .on_conflict(OnConflict::column("user_id").do_nothing().to_owned())
        .returning_col("user_id")
        .take();
    let active = Query::select().column("active").from("created").take();
    let exists =
        |name: &'static str| Expr::exists(Query::select().column("user_id").from(name).take());
    let result = Query::select()
        .expr(Expr::SubQuery(None, Box::new(active.into())))
        .expr(exists("delivery"))
        .expr(exists("inbox"))
        .take();
    let mut q = WithQuery::new();
    q.cte(cte("created", created))
        .cte(cte("delivery", delivery))
        .cte(cte("inbox", inbox))
        .query(result);
    q
}
pub(super) async fn create(
    db: &mut PgConnection,
    user: &str,
    reference: String,
) -> sqlx::Result<(Option<bool>, bool, bool)> {
    let (s, a) = statement(&initialize(user, reference));
    sqlx::query_as_with(s, a).fetch_one(db).await
}
pub fn identity_profile_signature() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(initialize("", String::new())));
    &SQL
}
#[test]
fn profile_reference_conflicts_are_distinct_from_provider_id_conflicts() {
    let sql = wire(initialize("provider_id", "reference".into()));
    assert_eq!(sql, identity_profile_signature());
    assert_eq!(sql.matches("ON CONFLICT").count(), 2);
    assert!(!sql.contains("provider_id"));
    assert!(
        sql.contains("luminovia_user_id")
            && sql.contains("identity_initial_delivery")
            && sql.contains("identity_initial_inbox")
    );
}

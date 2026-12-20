use super::{DENIED, Result, package::TopicScope};
use crate::invoice_repository::{
    activity_dao::{revised_by, wire},
    builder::{statement, uuid},
};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockType, Order, Query, SelectStatement, WithQuery,
};
use sqlx::PgConnection;
use std::sync::LazyLock;
pub(super) async fn lock_scope(db: &mut PgConnection) -> Result<()> {
    for (view, key) in [
        ("order_import_account", "id"),
        ("order_import_role", "user_id"),
        ("order_import_membership", "organisation_id"),
        ("order_import_company", "id"),
    ] {
        let (s, a) = statement(
            Query::select()
                .column(key)
                .from(("private", view))
                .lock(LockType::Share),
        );
        sqlx::query_with(s, a)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(())
}
fn offer_query(extras: String, request: &str) -> WithQuery {
    let table = "order_import_offer";
    let write = Query::update()
        .table(("private", table))
        .value(
            "portable_offer",
            Expr::val(extras).cast_as("text").cast_as("jsonb"),
        )
        .and_where(Expr::col("id").eq(uuid(request)))
        .take();
    revised_by(
        write,
        "client_course_requests",
        table,
        "id",
        Expr::col("id"),
    )
}
pub(super) async fn offer(db: &mut PgConnection, extras: String, request: &str) -> Result<()> {
    let (s, a) = statement(&offer_query(extras, request));
    sqlx::query_with(s, a)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub fn import_offer_statement() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(offer_query(String::new(), "")));
    &SQL
}
type Label<'a> = (&'a str, &'a str, &'a str);
fn topic_query(scope: TopicScope, labels: &[Label<'_>]) -> SelectStatement {
    let view = match scope {
        TopicScope::Company => "order_import_topics",
        TopicScope::Catalogue => "plan_cat_topics",
        TopicScope::Priced => "import_topics",
    };
    let mut keys = Query::select();
    for (name, field) in [("kind", 0), ("de", 1), ("en", 2)] {
        let values = labels
            .iter()
            .map(|&(k, d, e)| [k, d, e][field].to_owned())
            .collect::<Vec<_>>();
        keys.expr_as(
            Func::cust("unnest").arg(Expr::val(values).cast_as("text[]")),
            name,
        );
    }
    keys.expr_as(
        Func::cust("generate_series")
            .arg(1_i64)
            .arg(labels.len() as i64),
        "ord",
    );
    // Match bytes even on databases with a non-deterministic default collation.
    let bytes = |a: &'static str, b: &'static str| {
        let column = Expr::col((a, b));
        let key = if b == "kind" || matches!(scope, TopicScope::Company) {
            column
        } else {
            Expr::from(Func::lower(Func::cust("btrim").arg(column)))
        };
        Expr::from(
            Func::cust("convert_to")
                .arg(key)
                .arg(Expr::Constant("UTF8".into())),
        )
    };
    let mut query = Query::select();
    query
        .column(("i", "ord"))
        .expr(Expr::col(("t", "id")).cast_as("text"))
        .from_as(("private", view), "t")
        .join_subquery(
            JoinType::InnerJoin,
            keys.take(),
            "i",
            bytes("t", "kind")
                .eq(bytes("i", "kind"))
                .and(bytes("t", "label_de").eq(bytes("i", "de")))
                .and(bytes("t", "label_en").eq(bytes("i", "en"))),
        )
        .order_by(("i", "ord"), Order::Asc)
        .order_by(("t", "id"), Order::Asc)
        .limit(51);
    // The priced intake projection is SELECT-only under serializable isolation.
    if !matches!(scope, TopicScope::Priced) {
        query.lock_with_tables(LockType::Share, ["t"]);
    }
    query
}
pub(super) async fn topics(
    db: &mut PgConnection,
    scope: TopicScope,
    labels: &[Label<'_>],
) -> sqlx::Result<Vec<(i64, String)>> {
    let (s, a) = statement(&topic_query(scope, labels));
    sqlx::query_as_with(s, a).fetch_all(db).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_keep_exact_topic_keys_and_offer_signature() {
        for scope in [
            TopicScope::Company,
            TopicScope::Catalogue,
            TopicScope::Priced,
        ] {
            let sql = statement(&topic_query(
                scope,
                &[("distinct_kind", "Deutsch", "English")],
            ))
            .0
            .0;
            assert!(sql.contains("generate_series"));
            assert_eq!(
                sql.contains("FOR SHARE OF"),
                !matches!(scope, TopicScope::Priced)
            );
            assert_eq!(sql.contains("btrim"), !matches!(scope, TopicScope::Company));
            assert!(!sql.contains("distinct_kind"));
        }
        assert_eq!(
            wire(offer_query("private".into(), "new")),
            import_offer_statement()
        );
    }
}

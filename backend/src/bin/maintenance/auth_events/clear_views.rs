use super::event_views::{source_entry, source_has_receipt};
use sea_query::{
    BinOper, Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement,
    extension::postgres::PgBinOper,
};

use crate::maintenance::scheduler::setting;
pub(super) fn clear_gate(clear: Expr) -> SelectStatement {
    let source = Func::cust("pg_catalog.to_regclass").arg("private.journal_event");
    let comment = Expr::from(
        Func::cust("pg_catalog.obj_description")
            .arg(source)
            .arg("pg_class"),
    )
    .binary(BinOper::Custom("COLLATE"), Expr::col("C"));
    let expected = Expr::val("Luminovia Rust audit producer v1 ").binary(
        PgBinOper::Concatenate,
        Expr::custom_keyword("SESSION_USER").cast_as("text"),
    );
    let oversight = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("can_clear"))
            .take(),
    );
    Query::select()
        .column(("s", "enabled"))
        .from_as(("portal_auth_events", "schedule"), "s")
        .join_as(
            InnerJoin,
            ("private", "installation_identity"),
            "i",
            Expr::col(("i", "installation_id"))
                .equals(("s", "installation_id"))
                .and(Expr::col(("i", "singleton"))),
        )
        .and_where(Expr::col(("s", "singleton")))
        .and_where(clear)
        .and_where(
            Expr::custom_keyword("CURRENT_USER").eq(Expr::val("authenticated").cast_as("name")),
        )
        .and_where(setting("request.method").eq("POST"))
        .and_where(setting("request.path").eq("/rpc/clear_administration_activity"))
        .and_where(comment.eq(expected))
        .and_where(oversight)
        .take()
}

fn enabled() -> Expr {
    Expr::from(
        Query::select()
            .column("enabled")
            .from(("private", "auth_clear_gate"))
            .take(),
    )
}

pub(super) fn clear_pending() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .from_as(("auth", "audit_log_entries"), "a")
        .and_where(enabled())
        .and_where(source_has_receipt().not())
        .take()
}

pub(super) fn clear_receipts() -> SelectStatement {
    Query::select()
        .column(("s", "id"))
        .from_as(("portal_auth_events", "receipts"), "s")
        .and_where(enabled())
        .and_where(source_entry())
        .take()
}

#[test]
fn clear_requires_producer_seal_and_current_oversight_permission() {
    let sql = clear_gate(Expr::val(true)).to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#"COLLATE "C""#));
    assert!(sql.contains(" || CAST(SESSION_USER AS text)"));
    assert!(sql.contains("can_clear"));
    assert!(sql.contains("/rpc/clear_administration_activity"));
}

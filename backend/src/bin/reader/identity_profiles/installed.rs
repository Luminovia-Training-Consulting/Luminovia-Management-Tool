//! Typed verification that profile provisioning is still installed safely.
use sea_query::BinOper;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn trigger_signature(signature: &str) -> Expr {
    Func::cust("pg_catalog.strpos")
        .arg(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid"))))
        .arg(signature)
        .gt(0)
}

fn view_signature(signature: &str) -> Expr {
    Func::cust("pg_catalog.strpos")
        .arg(
            Func::cust("pg_catalog.pg_get_viewdef")
                .arg(Expr::val("private.identity_initial_target").cast_as("regclass"))
                .arg(false),
        )
        .arg(signature)
        .gt(0)
}

fn privilege(login: &str, relation: &'static str, column: &'static str) -> Expr {
    Func::cust("pg_catalog.has_column_privilege")
        .arg(login)
        .arg(relation)
        .arg(column)
        .arg("INSERT")
        .into()
}

pub(super) fn statement(login: &str, signatures: [&str; 2]) -> SelectStatement {
    let enabled_triggers = Query::select()
        .expr(Func::cust("count").arg(Expr::col(("t", "oid"))))
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val("public.profiles").cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).is_in([
            "initialize_delivery_preferences",
            "initialize_notification_preferences",
        ]))
        .and_where(Expr::col(("t", "tgisinternal")).eq(false))
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(trigger_signature(signatures[0]))
        .and_where(trigger_signature(signatures[1]))
        .take();
    let installed = view_signature(signatures[0])
        .and(view_signature(signatures[1]))
        .and(privilege(login, "private.identity_initial_profile", "id"))
        .and(privilege(
            login,
            "private.identity_initial_profile",
            "luminovia_user_id",
        ))
        .and(privilege(
            login,
            "private.identity_initial_delivery",
            "user_id",
        ))
        .and(privilege(
            login,
            "private.identity_initial_delivery",
            "time_zone",
        ))
        .and(privilege(
            login,
            "private.identity_initial_inbox",
            "user_id",
        ))
        .and(Expr::SubQuery(None, Box::new(enabled_triggers.into())).eq(2));
    let failed: Expr = Expr::case(installed, 1).finally(0).into();
    Query::select()
        .expr(Expr::val(1).binary(BinOper::Div, failed))
        .take()
}

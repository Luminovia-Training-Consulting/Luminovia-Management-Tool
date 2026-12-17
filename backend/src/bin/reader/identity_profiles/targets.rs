use sea_query::{Expr, ExprTrait, Query, SelectStatement};

fn target() -> Expr {
    Expr::col("id").in_subquery(
        Query::select()
            .column("id")
            .from(("private", "identity_initial_target"))
            .take(),
    )
}

pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let profile = Query::select()
        .columns(["id", "luminovia_user_id", "time_zone", "active"])
        .from(("public", "profiles"))
        .and_where(target())
        .take();
    let delivery = Query::select()
        .columns(["user_id", "time_zone"])
        .from(("private", "delivery_preferences"))
        .and_where(
            Expr::col("user_id").in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "identity_initial_target"))
                    .take(),
            ),
        )
        .take();
    let inbox = Query::select()
        .column("user_id")
        .from(("private", "notification_preferences"))
        .and_where(
            Expr::col("user_id").in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "identity_initial_target"))
                    .take(),
            ),
        )
        .take();
    vec![
        ("profile", profile, "select,insert(id,luminovia_user_id)"),
        (
            "delivery",
            delivery,
            "select(user_id),insert(user_id,time_zone)",
        ),
        ("inbox", inbox, "select(user_id),insert(user_id)"),
    ]
}

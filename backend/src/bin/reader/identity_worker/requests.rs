//! Typed request and lock projections for the identity worker.
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

fn lock_column(query: SelectStatement, grant: &'static str) -> SelectStatement {
    if grant.contains("lock_only") {
        let mut query = query;
        query.expr_as(Expr::val(true), "lock_only");
        query.take()
    } else {
        query
    }
}

pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let pin_grant = "select,update(lock_only)";
    let pin = lock_column(
        Query::select()
            .column("installation_id")
            .from(("private", "installation_identity"))
            .and_where(Expr::col("singleton"))
            .and_where(
                Expr::col("installation_id").in_subquery(
                    Query::select()
                        .column("installation_id")
                        .from(("private", "identity_scope"))
                        .take(),
                ),
            )
            .take(),
        pin_grant,
    );

    let semaphore = Query::select()
        .column("revision")
        .from(("private", "academy_seat_revision"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "identity_scope"))
                .and_where(Expr::col("op").is_in(["reserve", "academy"]))
                .take(),
        ))
        .take();

    let platform_grant = "select,update(lock_only)";
    let platform = lock_column(
        Query::select()
            .column("enabled")
            .from(("private", "platform_lms_settings"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "identity_scope"))
                    .and_where(Expr::col("op").is_in(["invitation", "creation"]))
                    .take(),
            ))
            .take(),
        platform_grant,
    );

    let creation = Query::select()
        .columns([
            "id",
            "actor_id",
            "email",
            "display_name",
            "requested_role",
            "organisation_id",
            "status",
            "auth_user_id",
            "participant_organisation_id",
            "participant_class_id",
        ])
        .from(("private", "account_creation_requests"))
        .and_where(
            Expr::col("id").in_subquery(
                Query::select()
                    .column("request_id")
                    .from(("private", "identity_scope"))
                    .and_where(Expr::col("op").eq("creation"))
                    .take(),
            ),
        )
        .take();

    let invitation = Query::select()
        .columns([
            "id",
            "actor_id",
            "email",
            "display_name",
            "requested_role",
            "organisation_id",
            "idempotency_key",
            "status",
            "auth_user_id",
            "completed_at",
            "delivery_rejected",
        ])
        .from(("public", "invitation_requests"))
        .and_where(
            Expr::col("id").in_subquery(
                Query::select()
                    .column("invitation")
                    .from(("private", "identity_scope"))
                    .and_where(Expr::col("op").is_in(["invitation", "claim"]))
                    .take(),
            ),
        )
        .take();

    let dispatch = Query::select()
        .columns([
            "id",
            "invitation_id",
            "organisation_id",
            "class_id",
            "delivery_class_bound",
            "status",
        ])
        .from(("private", "company_participant_invitation_dispatches"))
        .and_where(
            Expr::col("id")
                .in_subquery(
                    Query::select()
                        .column("request_id")
                        .from(("private", "identity_scope"))
                        .and_where(Expr::col("op").is_in(["claim", "dispatch"]))
                        .take(),
                )
                .or(Expr::col("invitation_id").in_subquery(
                    Query::select()
                        .column("invitation")
                        .from(("private", "identity_scope"))
                        .and_where(Expr::col("op").eq("invitation"))
                        .take(),
                )),
        )
        .take();

    let academy = Query::select()
        .columns([
            ("a", "id"),
            ("a", "installation_id"),
            ("a", "actor_id"),
            ("a", "request_id"),
            ("a", "email"),
            ("a", "display_name"),
            ("a", "role"),
            ("a", "organisation_id"),
            ("a", "mode"),
            ("a", "company_invitation"),
            ("a", "status"),
            ("a", "delivery_course_bound"),
            ("a", "delivery_course_id"),
            ("a", "delivery_rejected"),
            ("a", "user_id"),
            ("a", "created_at"),
        ])
        .from_as(("private", "academy_account_requests"), "a")
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "identity_scope"), "s")
                .and_where(Expr::col(("s", "installation_id")).equals(("a", "installation_id")))
                .and_where(
                    Expr::col(("s", "op"))
                        .is_in(["academy", "reject"])
                        .and(Expr::col(("s", "request_id")).equals(("a", "id")))
                        .or(Expr::col(("s", "op"))
                            .eq("reserve")
                            .and(Expr::col(("s", "actor")).equals(("a", "actor_id")))
                            .and(Expr::col(("s", "request_id")).equals(("a", "request_id")))),
                )
                .take(),
        ))
        .take();

    vec![
        ("pin", pin, pin_grant),
        ("semaphore", semaphore, "select,update(revision)"),
        ("platform", platform, platform_grant),
        ("creation", creation, "select,update(status,auth_user_id)"),
        (
            "invitation",
            invitation,
            "select,update(status,auth_user_id,completed_at,delivery_rejected)",
        ),
        ("dispatch", dispatch, "select,update(status)"),
        (
            "academy",
            academy,
            "select,update(status,user_id,delivery_rejected)",
        ),
    ]
}

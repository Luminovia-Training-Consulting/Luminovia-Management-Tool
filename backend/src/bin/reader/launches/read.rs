use super::*;
use crate::commands::uid;
use sea_query::{
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
};

pub(super) fn matching() -> SelectStatement {
    Query::select()
        .columns([
            ("h", "registration_id"),
            ("h", "registration_version"),
            ("h", "resource_link_id"),
            ("h", "portal_origin"),
        ])
        .from_as(("private", "lti_launch_hints"), "h")
        .join_as(
            InnerJoin,
            ("private", "placement_session"),
            "s",
            Expr::col(("s", "id")).equals(("h", "session_id")),
        )
        .and_where(Expr::col(("h", "actor")).eq(uid()))
        .and_where(Expr::col(("h", "expires_at")).gt(now()))
        .and_where(path().eq(CONSUME))
        .and_where(proofs(|field| Expr::col(("h", field))))
        .take()
}

pub(super) fn scope() -> SelectStatement {
    let route = || Expr::col(("k", "path"));
    let premium = || Expr::col(("c", "premium"));
    let registration_gate = route()
        .eq(CONSUME)
        .and(Expr::col(("r", "id")).equals(("h", "registration_id")))
        .and(Expr::col(("r", "version")).equals(("h", "registration_version")))
        .or(preparing(route())
            .and(Expr::col(("r", "id")).eq(setting_uuid("luminovia.launch_registration"))));
    let absent_registration = |table| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", table))
                .and_where(Expr::col("registration_id").equals(("r", "id")))
                .take(),
        )
        .not()
    };
    let basic_tool = Expr::col(("r", "ags_enabled"))
        .not()
        .and(Expr::col(("r", "nrps_enabled")).not())
        .and(Expr::col(("r", "deep_link_uri")).is_null())
        .and(Expr::col(("r", "tool_public_key")).is_null())
        .and(absent_registration("lti_ags_lineitems"))
        .and(absent_registration("lti_resource_links"));
    let eligible = route()
        .eq(BEGIN)
        .and(Expr::col(("c", "manager")))
        .and(premium())
        .and(Expr::col(("c", "id")).eq(setting_uuid("luminovia.launch_run")))
        .or(Expr::col(("r", "id"))
            .is_not_null()
            .and(
                Expr::col(("c", "manager"))
                    .or(Expr::col(("c", "teacher")))
                    .or(Expr::col(("c", "learner"))),
            )
            .and(premium().or(basic_tool)));
    let route_query = Query::select().expr_as(path(), "path").take();
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "edition"),
            ("c", "manager"),
            ("c", "teacher"),
            ("c", "learner"),
            ("c", "premium"),
        ])
        .expr_as(Expr::col(("s", "id")), "session_id")
        .column(("k", "path"))
        .expr_as(Expr::col(("r", "id")), "registration")
        .columns([
            ("r", "version"),
            ("h", "resource_link_id"),
            ("h", "portal_origin"),
        ])
        .from_as(("private", "learning_file_context"), "c")
        .join_as(
            CrossJoin,
            ("private", "placement_session"),
            "s",
            Expr::val(true),
        )
        .join_subquery(InnerJoin, route_query, "k", Expr::val(true))
        .join_as(
            LeftJoin,
            ("private", "launch_match"),
            "h",
            route().eq(CONSUME),
        )
        .join_as(
            LeftJoin,
            ("private", "lti_course_registrations"),
            "r",
            Expr::col(("r", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("r", "active")))
                .and(registration_gate),
        )
        .and_where(Expr::col(("c", "writable")))
        .and_where(eligible)
        .take()
}

pub(super) fn registration() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "version"),
            ("r", "client_id"),
            ("r", "login_uri"),
            ("r", "target_uri"),
            ("r", "redirect_uri"),
            ("r", "context_id"),
            ("r", "deep_link_uri"),
        ])
        .expr_as(Expr::col(("r", "tool_public_key")).is_not_null(), "pinned")
        .columns([
            ("r", "ags_enabled"),
            ("r", "nrps_enabled"),
            ("r", "registration_scopes"),
            ("c", "premium"),
            ("c", "manager"),
            ("c", "teacher"),
            ("c", "learner"),
            ("c", "portal_origin"),
            ("c", "resource_link_id"),
        ])
        .from_as(("private", "launch_scope"), "c")
        .join_as(
            InnerJoin,
            ("private", "lti_course_registrations"),
            "r",
            Expr::col(("r", "id"))
                .equals(("c", "registration"))
                .and(Expr::col(("r", "version")).equals(("c", "version")))
                .and(Expr::col(("r", "active"))),
        )
        .take()
}

pub(super) fn columns() -> SelectStatement {
    Query::select()
        .column(("m", "id"))
        .from_as(("private", "launch_scope"), "c")
        .join_as(
            InnerJoin,
            ("private", "lti_ags_lineitems"),
            "m",
            Expr::col(("m", "registration_id")).equals(("c", "registration")),
        )
        .and_where(Expr::col(("c", "path")).eq(CONSUME))
        .and_where(Expr::col(("c", "premium")))
        .and_where(Expr::col(("m", "archived_at")).is_null())
        .and_where(Expr::col(("m", "resource_link_id")).eq(Func::coalesce([
            Expr::col(("c", "resource_link_id")),
            Expr::col(("c", "registration")),
        ])))
        .take()
}

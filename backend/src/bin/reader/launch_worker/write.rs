use sea_query::{Asterisk, Expr, ExprTrait, JoinType, Query, SelectStatement};

fn authorized_issue() -> Expr {
    Expr::col("registration_id").in_subquery(
        Query::select()
            .column("deployment")
            .from(("private", "lw_authorized"))
            .and_where(Expr::col("op").eq("issue"))
            .take(),
    )
}

pub(super) fn before_roster() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let assertions = Query::select()
        .column(Asterisk)
        .from(("private", "lti_tool_assertions"))
        .and_where(authorized_issue())
        .take();
    let tokens = Query::select()
        .columns([
            "token_hash",
            "registration_id",
            "registration_version",
            "scopes",
            "expires_at",
        ])
        .from(("private", "lti_service_tokens"))
        .and_where(authorized_issue())
        .take();
    let stage_auth = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "lw_authorized"), "a")
        .and_where(Expr::col(("a", "op")).eq("receive"))
        .and_where(Expr::col(("a", "deployment")).equals(("s", "registration_id")))
        .and_where(Expr::col(("a", "version")).equals(("s", "registration_version")))
        .and_where(Expr::col(("a", "proof")).equals(("s", "data_hash")))
        .and_where(Expr::col(("s", "expires_at")).gt(sea_query::Func::cust("clock_timestamp")))
        .take();
    let stage = Query::select()
        .columns(["id", "responded", "selection", "portal_origin"])
        .from_as(("private", "lti_deep_link_selections"), "s")
        .and_where(Expr::exists(stage_auth))
        .take();
    let links = Query::select()
        .columns(["id", "target_uri", "custom"])
        .from(("private", "lti_resource_links"))
        .and_where(Expr::col("active"))
        .and_where(
            Expr::col("registration_id").in_subquery(
                Query::select()
                    .column("deployment")
                    .from(("private", "lw_authorized"))
                    .and_where(Expr::col("op").is_in(["roster", "create", "update"]))
                    .take(),
            ),
        )
        .take();
    let item_auth = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "lw_authorized"), "a")
        .and_where(Expr::col(("a", "deployment")).equals(("m", "registration_id")))
        .and_where(
            Expr::col(("a", "op"))
                .is_in(["list", "create"])
                .or(Expr::col(("a", "op"))
                    .is_in(["update", "delete", "read", "score", "results"])
                    .and(Expr::col(("m", "id")).equals(("a", "item")))),
        )
        .take();
    let items = Query::select()
        .columns([
            "id",
            "registration_id",
            "resource_link_id",
            "label",
            "score_maximum",
            "resource_id",
            "tag",
            "starts_at",
            "ends_at",
            "archived_at",
        ])
        .from_as(("private", "lti_ags_lineitems"), "m")
        .and_where(Expr::exists(item_auth))
        .take();
    let result_auth = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "lw_authorized"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "lti_ags_lineitems"),
            "m",
            Expr::col(("m", "registration_id"))
                .equals(("a", "deployment"))
                .and(Expr::col(("m", "id")).equals(("a", "item")))
                .and(Expr::col(("m", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("g", "registration_id")).equals(("a", "deployment")))
        .and_where(Expr::col(("g", "line_item_id")).equals(("a", "item")))
        .and_where(
            Expr::col(("a", "op"))
                .eq("results")
                .or(Expr::col(("a", "op"))
                    .eq("score")
                    .and(Expr::col(("a", "subject")).equals(("g", "subject_id")))),
        )
        .take();
    let results = Query::select()
        .columns([
            "registration_id",
            "line_item_id",
            "subject_id",
            "source_at",
            "score_ratio",
            "activity_progress",
            "grading_progress",
            "comment",
        ])
        .from_as(("private", "lti_ags_results"), "g")
        .and_where(Expr::exists(result_auth))
        .take();
    let subject_auth = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "lw_authorized"), "a")
        .and_where(Expr::col(("s", "registration_id")).equals(("a", "deployment")))
        .and_where(
            Expr::col(("a", "op"))
                .is_in(["roster", "results"])
                .or(Expr::col(("a", "op"))
                    .eq("score")
                    .and(Expr::col(("a", "subject")).equals(("s", "subject_id")))),
        )
        .take();
    let subjects = Query::select()
        .columns(["registration_id", "user_id", "subject_id"])
        .from_as(("private", "lti_subjects"), "s")
        .and_where(Expr::exists(subject_auth))
        .take();
    vec![
        ("assertions", assertions, "select,insert,delete"),
        ("tokens", tokens, "select,insert,delete"),
        ("stage", stage, "select,update(responded,selection)"),
        ("links", links, "select,update(id)"),
        ("items", items, "select,update(registration_id)"),
        ("results", results, "select"),
        ("subjects", subjects, "select,update(registration_id)"),
    ]
}

pub(super) fn after_roster() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let operation = || crate::commands::setting("luminovia.lti_operation");
    let new_subjects = Query::select()
        .columns(["registration_id", "user_id"])
        .from(("private", "lw_subjects"))
        .and_where(operation().eq("roster"))
        .and_where(
            Expr::col("user_id")
                .in_subquery(
                    Query::select()
                        .column("user_id")
                        .from(("private", "lw_learners"))
                        .take(),
                )
                .or(Expr::col("user_id").in_subquery(
                    Query::select()
                        .column("user_id")
                        .from(("private", "lw_teachers"))
                        .take(),
                )),
        )
        .take();
    let new_items = Query::select()
        .column(Asterisk)
        .from(("private", "lw_items"))
        .and_where(operation().eq("create"))
        .and_where(Expr::col("archived_at").is_null())
        .take();
    let edit_items = Query::select()
        .column(Asterisk)
        .from(("private", "lw_items"))
        .and_where(operation().eq("update"))
        .and_where(Expr::col("archived_at").is_null())
        .take();
    let retire_items = Query::select()
        .column("archived_at")
        .from(("private", "lw_items"))
        .and_where(operation().eq("delete"))
        .take();
    let scores = Query::select()
        .column(Asterisk)
        .from(("private", "lw_results"))
        .and_where(operation().eq("score"))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "lw_learner_profile"))
                .take(),
        ))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "lw_learner_role"))
                .take(),
        ))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "lw_membership"))
                .take(),
        ))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "lw_enrolment"))
                .take(),
        ))
        .take();
    vec![
        ("new_subjects", new_subjects, "select,insert"),
        (
            "new_items",
            new_items,
            "select,insert(label,score_maximum,resource_id,tag,starts_at,ends_at,registration_id,resource_link_id)",
        ),
        (
            "edit_items",
            edit_items,
            "select,update(label,score_maximum,resource_id,tag,starts_at,ends_at)",
        ),
        ("retire_items", retire_items, "select,update(archived_at)"),
        (
            "scores",
            scores,
            "select,insert,update(source_at,score_ratio,activity_progress,grading_progress,comment)",
        ),
    ]
}

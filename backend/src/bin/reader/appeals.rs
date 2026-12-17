use super::{
    Projection,
    commands::{Commands, filtered_member, member, path, scalar_field, setting_uuid, uid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("appeal_policy", policy()),
    built_view!("appeal_history", history()),
    built_view!("appeal_subject", subject()),
    built_view!("appeal_managers", managers()),
    built_view!("appeal_events", events()),
];

fn manager() -> Expr {
    scalar_field("market_actor", "manager")
}
fn policy() -> SelectStatement {
    Query::select()
        .columns(["mode", "lead_hours", "revision"])
        .from(("private", "assignment_customer_policy"))
        .and_where(manager())
        .take()
}
fn reason() -> Expr {
    Expr::col(("e", "details")).binary(PgBinOper::CastJsonField, "reason")
}
fn history() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "claim_id"),
            ("c", "job_id"),
            ("c", "title"),
            ("p", "display_name"),
        ])
        .expr_as(reason(), "removal_reason")
        .columns([
            ("a", "reason"),
            ("a", "created_at"),
            ("a", "decision"),
            ("a", "decision_reason"),
        ])
        .from_as(("private", "assignment_removal_appeals"), "a")
        .join_as(
            InnerJoin,
            ("private", "release_claims_v2"),
            "c",
            Expr::col(("c", "id")).equals(("a", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "audit_events"),
            "e",
            Expr::col(("e", "id")).equals(("a", "removal_event_id")),
        )
        .and_where(manager())
        .take()
}
fn subject() -> SelectStatement {
    let own = Expr::col(("c", "own"));
    let submit = path()
        .eq("/rpc/submit_assignment_removal_appeal")
        .and(Expr::col(("a", "teacher")))
        .and(own.clone())
        .and(Expr::col(("c", "status")).eq("cancelled"));
    let review = path()
        .eq("/rpc/review_assignment_removal_appeal")
        .and(Expr::col(("a", "manager")))
        .and(own.not());
    Query::select()
        .columns([("c", "id"), ("c", "lecturer_id"), ("c", "own")])
        .from_as(("private", "release_claims_v2"), "c")
        .join_as(CrossJoin, ("private", "market_actor"), "a", Expr::val(true))
        .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.appeal_id")))
        .and_where(submit.or(review))
        .take()
}
fn managers() -> SelectStatement {
    let own = Query::select()
        .expr(Expr::val(1))
        .from(("private", "appeal_subject"))
        .and_where(Expr::col("own"))
        .take();
    crate::reader_scope::job_managers(own)
        .and_where(Expr::col(("p", "id")).ne(uid()))
        .take()
}
fn events() -> SelectStatement {
    Query::select()
        .columns([("e", "id"), ("e", "actor_id")])
        .expr_as(reason(), "reason")
        .column(("e", "created_at"))
        .from_as(("public", "audit_events"), "e")
        .join_as(
            InnerJoin,
            ("private", "appeal_subject"),
            "s",
            Expr::col(("s", "id")).equals(("e", "resource_id")),
        )
        .and_where(Expr::col(("e", "action")).eq("claim.cancelled"))
        .and_where(Expr::col(("s", "own")))
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let settings = path()
        .eq("/rpc/save_assignment_customer_settings")
        .and(manager());
    c.install_built(
        "appeal_write_",
        settings,
        &[(
            "policy",
            "mode,lead_hours,revision",
            "private.assignment_customer_policy",
            Expr::val(true),
            "select,update(mode,lead_hours,revision)",
        )],
    )?;
    let access = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "appeal_subject"))
            .take(),
    );
    let subject_id = |column: &'static str| member(column, "appeal_subject", "id");
    let other = |column: &'static str, field: &'static str| {
        filtered_member(column, "appeal_subject", field, Expr::col("own").not())
    };
    let notify_management = Expr::col("kind")
        .eq("course_assignment_removal_appeal")
        .and(member("user_id", "appeal_managers", "id"));
    let notify_teacher = Expr::col("kind")
        .eq("claim_cancelled")
        .and(other("user_id", "lecturer_id"));
    let notice = subject_id("resource_id").and(notify_management.or(notify_teacher));
    let audit = Expr::col("actor_id")
        .eq(uid())
        .and(other("resource_id", "id"))
        .and(Expr::col("action").eq("assignment.removal_appeal_reviewed"));
    c.install_built(
        "appeal_write_",
        access,
        &[
            (
                "claims",
                "id,lecturer_id",
                "public.job_claims",
                subject_id("id"),
                "select,update(id)",
            ),
            (
                "own",
                "claim_id,removal_event_id,reason",
                "private.assignment_removal_appeals",
                filtered_member("claim_id", "appeal_subject", "id", Expr::col("own")),
                "select,insert",
            ),
            (
                "review",
                "claim_id,decision,decision_reason,reviewed_by,reviewed_at",
                "private.assignment_removal_appeals",
                other("claim_id", "id"),
                "select,update(decision,decision_reason,reviewed_by,reviewed_at)",
            ),
            (
                "notifications",
                "user_id,kind,resource_id,created_at,read_at,id",
                "public.notifications",
                notice,
                "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit,
                "insert",
            ),
        ],
    )
}

#[test]
fn appeals_distinguish_own_submissions_from_independent_reviews() {
    let sql = subject().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        "'luminovia.appeal_id'",
        r#""a"."teacher" AND "c"."own""#,
        r#""c"."status" = 'cancelled'"#,
        r#""a"."manager" AND (NOT "c"."own")"#,
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}

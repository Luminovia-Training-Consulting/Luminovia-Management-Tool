//! Marketplace administration, personal saved searches and lecturer preferences.
use super::{
    Projection,
    commands::{Commands, scalar_field, uid},
    reader_scope::{any_role, grant, teaching_role},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("market_actor", actor()),
    built_view!("market_views", views()),
    built_view!("market_preferences", preferences()),
    built_view!("market_requirements", requirements()),
    built_view!("market_topics", topics()),
    built_view!("market_plans", plans()),
    built_view!("market_invitations", invitations()),
];

fn actor() -> SelectStatement {
    let internal = Query::select()
        .expr(Expr::val(1))
        .from(("private", "reader_installation"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    Query::select()
        .column("id")
        .expr_as(teaching_role(), "teacher")
        .expr_as(grant("jobs.manage"), "manager")
        .from(("private", "reader_identity"))
        .and_where(Expr::col("operational"))
        .and_where(Expr::exists(internal))
        .take()
}
fn participant() -> Expr {
    Expr::col("teacher").or(Expr::col("manager"))
}
fn manager() -> Expr {
    scalar_field("market_actor", "manager")
}
fn own_rows(scope: Expr) -> Expr {
    let actor = Query::select()
        .column("id")
        .from(("private", "market_actor"))
        .and_where(scope)
        .take();
    Expr::col("user_id").eq(Expr::SubQuery(None, Box::new(actor.into())))
}
fn views() -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "name",
            "filters",
            "version",
            "created_at",
            "updated_at",
        ])
        .from(("private", "saved_job_views"))
        .and_where(own_rows(participant()))
        .take()
}
fn preferences() -> SelectStatement {
    Query::select()
        .columns([
            "version",
            "delivery_formats",
            "teaching_languages",
            "teaching_days",
            "teaching_start",
            "teaching_end",
            "urgent_cover",
        ])
        .from(("private", "lecturer_matching_preferences"))
        .and_where(own_rows(Expr::col("teacher")))
        .take()
}
fn requirements() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "status"),
            ("j", "lifecycle_version"),
            ("r", "qualification_topics"),
            ("r", "teaching_languages"),
            ("r", "document_evidence_required"),
        ])
        .from_as(("public", "jobs"), "j")
        .join_as(
            LeftJoin,
            ("private", "job_matching_requirements"),
            "r",
            Expr::col(("r", "job_id")).equals(("j", "id")),
        )
        .and_where(manager())
        .take()
}
fn topics() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("public", "topics"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(manager())
        .take()
}
fn plans() -> SelectStatement {
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "status"),
            ("j", "time_zone"),
            ("j", "lifecycle_version"),
            ("j", "claim_deadline"),
            ("p", "state"),
            ("p", "audience"),
            ("p", "opens_at"),
            ("p", "selection_ends_at"),
            ("p", "job_version"),
        ])
        .from_as(("public", "jobs"), "j")
        .join_as(
            LeftJoin,
            ("private", "job_publication_plans"),
            "p",
            Expr::col(("p", "job_id")).equals(("j", "id")),
        )
        .and_where(manager())
        .take()
}
fn invitations() -> SelectStatement {
    let confirmed = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).equals(("i", "job_id")))
        .and_where(Expr::col(("c", "lecturer_id")).equals(("i", "lecturer_id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    Query::select()
        .columns([
            ("i", "job_id"),
            ("i", "lecturer_id"),
            ("p", "display_name"),
            ("i", "cancelled_at"),
        ])
        .expr_as(Expr::exists(confirmed), "accepted")
        .from_as(("private", "job_publication_invitees"), "i")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("i", "lecturer_id")),
        )
        .and_where(manager())
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let access = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "market_actor"))
            .and_where(participant())
            .take(),
    );
    let own = || Expr::col("user_id").eq(uid());
    let active = Expr::col("id").eq(uid()).and(Expr::col("active"));
    c.install_built(
        "market_",
        access,
        &[
            (
                "lock_profile",
                "id",
                "public.profiles",
                active,
                "select,update(id)",
            ),
            (
                "write_views",
                "id,user_id,name,filters,version,created_at,updated_at",
                "private.saved_job_views",
                own(),
                "select,insert(id,user_id,name,filters),update(name,filters,\
                version,updated_at),delete",
            ),
        ],
    )?;
    c.install_built(
        "market_write_",
        scalar_field("market_actor", "teacher"),
        &[(
            "preferences",
            "user_id,version,delivery_formats,teaching_languages,\
                teaching_days,teaching_start,teaching_end,urgent_cover",
            "private.lecturer_matching_preferences",
            own(),
            "select,insert,update(version,delivery_formats,\
                teaching_languages,teaching_days,teaching_start,teaching_end,\
                urgent_cover)",
        )],
    )?;
    let actor = || Expr::col("actor_id").eq(uid());
    let matching_editable = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("job_matching_requirements", "job_id")))
            .and_where(
                Expr::col(("j", "status"))
                    .eq("draft")
                    .or(Expr::col(("j", "status"))
                        .is_in(["published", "filled"])
                        .and(any_role(&["admin", "owner"]))),
            )
            .take(),
    );
    let audit = actor().and(Expr::col("action").is_in([
        "job.matching_requirements_changed",
        "job.publication.schedule",
        "job.publication.cancel",
        "job.publication.cancel_invitation",
        "job.lifecycle.published",
        "job.lifecycle.edit_metadata",
        "job.lifecycle.archived",
        "job.lifecycle.draft",
    ]));
    c.install_built(
        "market_write_",
        manager(),
        &[
            (
                "offers",
                "id,status,lifecycle_version,claim_deadline,capacity,\
                company_internal,course_run_id,title,description",
                "public.jobs",
                Expr::val(true),
                "select,update(capacity,lifecycle_version,status,title,\
                description)",
            ),
            (
                "plans",
                "job_id,reviewed_by,job_version,state,audience,opens_at,\
                selection_ends_at,worker_request_id",
                "private.job_publication_plans",
                Expr::val(true),
                "select,insert,update(reviewed_by,job_version,state,audience,\
                opens_at,selection_ends_at,worker_request_id)",
            ),
            (
                "guests",
                "job_id,lecturer_id,cancelled_at",
                "private.job_publication_invitees",
                Expr::val(true),
                "select,insert(job_id,lecturer_id),update(cancelled_at),delete",
            ),
            (
                "requests",
                "actor_id,request_id,job_id,input,receipt",
                "private.job_publication_requests",
                actor(),
                "select,insert",
            ),
            (
                "actions",
                "actor_id,request_id,payload,result",
                "private.job_lifecycle_requests",
                actor(),
                "select,insert",
            ),
            (
                "jobs",
                "id,lifecycle_version,capacity",
                "public.jobs",
                Expr::col("status").eq("draft").or(Expr::col("status")
                    .is_in(["published", "filled"])
                    .and(any_role(&["admin", "owner"]))),
                "select,update(capacity,lifecycle_version)",
            ),
            (
                "requirements",
                "job_id,qualification_topics,teaching_languages,\
                document_evidence_required",
                "private.job_matching_requirements",
                matching_editable,
                "select,insert,update(qualification_topics,teaching_languages,\
                document_evidence_required)",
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
fn invitation_acceptance_is_specific_to_both_lecturer_and_job() {
    let sql = invitations().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#""c"."job_id" = "i"."job_id""#));
    assert!(sql.contains(r#""c"."lecturer_id" = "i"."lecturer_id""#));
    assert!(sql.contains(r#""c"."status" = 'confirmed'"#));
}

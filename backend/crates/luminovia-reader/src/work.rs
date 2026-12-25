//! Tasks and closeout share a single visibility boundary, including the source room.
use super::{
    Projection,
    commands::uid,
    reader_scope::{grant, operational},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("work_actor", actor()),
    built_view!("work_visible", visible()),
    built_view!("work_assignees", assignees()),
    built_view!("work_templates", templates()),
    built_view!("work_escalations", escalations()),
    built_view!("work_closeout", closeout()),
    built_view!("work_clients", clients()),
    built_view!("work_venues", venues()),
    built_view!("work_presets", presets()),
    built_view!("work_drafts", drafts()),
];

fn staff_profile() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "admin",
                "owner",
                "management",
                "senior_lecturer",
                "lecturer",
            ]))
            .take(),
    )
}

fn actor() -> SelectStatement {
    let internal = Query::select()
        .expr(Expr::val(1))
        .from(("private", "installation_identity"))
        .and_where(Expr::col("singleton"))
        .and_where(Expr::col("edition").eq("internal"))
        .take();
    Query::select()
        .column(("p", "id"))
        .expr_as(grant("jobs.manage"), "jobs")
        .expr_as(grant("courses.manage"), "courses")
        .expr_as(Expr::exists(internal), "internal")
        .expr_as(staff_profile(), "staff")
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(operational())
        .take()
}

fn actor_matches(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "work_actor"))
            .and_where(predicate)
            .take(),
    )
}

fn visible() -> SelectStatement {
    let own = Expr::col(("t", "creator_id")).equals(("a", "id"));
    let private = Expr::col(("t", "scope")).eq("private").and(own.clone());
    let operations = Expr::col(("t", "scope"))
        .eq("operations")
        .and(Expr::col(("a", "staff")))
        .and(
            Expr::col(("a", "jobs"))
                .or(own)
                .or(Expr::col(("t", "assignee_id")).equals(("a", "id"))),
        );
    let room = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "reader_task_rooms"), "room")
        .and_where(Expr::col(("room", "id")).equals(("m", "room_id")))
        .take();
    let source = Expr::col(("m", "id"))
        .is_not_null()
        .and(Expr::col(("m", "deleted_at")).is_null())
        .and(Expr::exists(room));
    Query::select()
        .columns(
            [
                "id",
                "creator_id",
                "assignee_id",
                "scope",
                "title",
                "description",
                "state",
                "due_at",
                "time_zone",
                "source_message_id",
                "version",
                "created_at",
                "updated_at",
            ]
            .map(|c| ("t", c)),
        )
        .columns([("p", "display_name"), ("m", "room_id")])
        .from_as(("private", "work_tasks"), "t")
        .join_as(CrossJoin, ("private", "work_actor"), "a", Expr::val(true))
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("t", "assignee_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "id")).equals(("t", "source_message_id")),
        )
        .and_where(private.or(operations))
        .and_where(Expr::col(("t", "source_message_id")).is_null().or(source))
        .take()
}

fn assignees() -> SelectStatement {
    Query::select()
        .columns([("p", "id"), ("p", "display_name")])
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")))
        .and_where(actor_matches(Expr::col("jobs")))
        .and_where(staff_profile())
        .take()
}

fn templates() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "title",
                "shared",
                "items",
                "version",
                "archived",
                "created_at",
                "creator_id",
            ]
            .map(|c| ("w", c)),
        )
        .from_as(("private", "work_task_templates"), "w")
        .join_as(CrossJoin, ("private", "work_actor"), "a", Expr::val(true))
        .and_where(
            Expr::col(("w", "creator_id"))
                .equals(("a", "id"))
                .or(Expr::col(("w", "shared")).and(Expr::col(("a", "staff")))),
        )
        .take()
}

fn escalations() -> SelectStatement {
    Query::select()
        .columns([("e", "run_id"), ("t", "id")])
        .from_as(("private", "training_control_escalations"), "e")
        .join_as(
            InnerJoin,
            ("private", "work_visible"),
            "t",
            Expr::col(("t", "id"))
                .equals(("e", "task_id"))
                .and(Expr::col(("t", "scope")).eq("operations")),
        )
        .and_where(actor_matches(Expr::col("internal")))
        .take()
}

fn closeout() -> SelectStatement {
    let followups = ["attendance", "grade", "submission"]
        .map(|field| Expr::col(("v", "followups")).binary(PgBinOper::CastJsonField, field));
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .column(("t", "id"))
        .from_as(("private", "course_closeout_reviews"), "v")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .equals(("v", "course_run_id"))
                .and(Expr::col(("r", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "work_visible"),
            "t",
            Expr::col(("t", "id")).cast_as("text").is_in(followups),
        )
        .and_where(actor_matches(
            Expr::col("internal").and(Expr::col("courses")),
        ))
        .take()
}

fn clients() -> SelectStatement {
    Query::select()
        .column("id")
        .from(("public", "organisations"))
        .and_where(Expr::col("archived_at").is_null())
        .and_where(actor_matches(Expr::col("courses")))
        .take()
}

fn venues() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "organisation_id",
                "revision",
                "details",
                "is_default",
                "archived_at",
            ]
            .map(|c| ("v", c)),
        )
        .from_as(("private", "training_venues"), "v")
        .join_as(
            InnerJoin,
            ("private", "work_clients"),
            "c",
            Expr::col(("c", "id")).equals(("v", "organisation_id")),
        )
        .take()
}

fn presets() -> SelectStatement {
    Query::select()
        .columns(["id", "organisation_id", "name", "revision", "config"].map(|c| ("p", c)))
        .from_as(("private", "training_operational_presets"), "p")
        .join_as(
            InnerJoin,
            ("private", "work_clients"),
            "c",
            Expr::col(("c", "id")).equals(("p", "organisation_id")),
        )
        .and_where(Expr::col(("p", "archived_at")).is_null())
        .and_where(actor_matches(Expr::col("internal")))
        .take()
}

fn drafts() -> SelectStatement {
    let created = Expr::col(("d", "state"))
        .eq("created")
        .and(Expr::col(("d", "job_id")).is_not_null());
    Query::select()
        .columns(
            [
                "id",
                "course_run_id",
                "job_id",
                "state",
                "revision",
                "updated_at",
                "payload",
            ]
            .map(|c| ("d", c)),
        )
        .from_as(("private", "training_offer_creator_drafts"), "d")
        .join_as(
            InnerJoin,
            ("private", "work_actor"),
            "a",
            Expr::col(("a", "id")).equals(("d", "owner_id")),
        )
        .and_where(Expr::col(("a", "jobs")))
        .and_where(Expr::col(("a", "internal")))
        .and_where(
            Expr::col(("d", "course_run_id"))
                .is_null()
                .or(Expr::col(("a", "courses"))),
        )
        .and_where(Expr::col(("d", "state")).eq("editing").or(created))
        .take()
}

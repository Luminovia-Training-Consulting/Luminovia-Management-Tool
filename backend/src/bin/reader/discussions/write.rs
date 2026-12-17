use crate::commands::{Commands, uid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let inspection = Query::select()
        .expr(Expr::col("id"))
        .from(("private", "discussion_inspection"))
        .take();
    let managed = Query::select()
        .expr(Expr::col("id"))
        .from(("private", "discussion_managed"))
        .take();
    let protection = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "discussion_protection"), "p")
        .and_where(Expr::col(("p", "route")).eq("/rpc/set_course_chat_protection"))
        .and_where(
            Expr::col(("p", "global_write"))
                .and(Expr::col("resource_id").is_null())
                .or(Expr::col(("p", "global_write"))
                    .not()
                    .and(Expr::col("resource_id").equals(("p", "organisation_id")))),
        )
        .take();
    let audit = Expr::col("actor_id").eq(uid()).and(
        (Expr::col("action")
            .eq("course.chat_inspected")
            .and(Expr::col("resource_id").in_subquery(inspection)))
        .or(Expr::col("action")
            .eq("chat.membership_origin_resolved")
            .and(Expr::col("resource_id").in_subquery(managed)))
        .or(Expr::col("action")
            .eq("course_chat.protection_changed")
            .and(Expr::exists(protection))),
    );
    let writable = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "discussion_actor"))
            .and_where(Expr::col("writable"))
            .take(),
    );
    c.install_built(
        "discussion_",
        writable,
        &[(
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            audit,
            "insert",
        )],
    )?;

    let poster = || {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "discussion_poster"))
                .take(),
        )
    };
    let route_protection = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "discussion_protection"))
            .and_where(Expr::col("route").eq("/rpc/set_course_chat_protection"))
            .take(),
    );
    let write_gate = poster().or(route_protection);
    let run_ids = Query::select()
        .expr(Expr::col("course_run_id"))
        .from(("private", "discussion_poster"))
        .union(
            sea_query::UnionType::All,
            Query::select()
                .expr(Expr::col("run_key"))
                .from(("private", "discussion_protection"))
                .take(),
        )
        .take();
    let organisation_ids = Query::select()
        .expr(Expr::col("organisation_id"))
        .from(("private", "discussion_poster"))
        .union(
            sea_query::UnionType::All,
            Query::select()
                .expr(Expr::col("organisation_id"))
                .from(("private", "discussion_protection"))
                .take(),
        )
        .take();
    c.install_built(
        "discussion_",
        write_gate,
        &[
            (
                "identity",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(singleton)",
            ),
            (
                "actor_lock",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(role)",
            ),
            (
                "platform",
                "singleton",
                "private.platform_lms_settings",
                Expr::col("singleton").and(Expr::col("enabled")),
                "select,update(singleton)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").in_subquery(run_ids)),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").in_subquery(organisation_ids.clone())),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                Expr::col("enabled")
                    .and(Expr::col("activation"))
                    .and(Expr::col("organisation_id").in_subquery(organisation_ids)),
                "select,update(organisation_id)",
            ),
        ],
    )?;

    let p = || {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "discussion_poster"))
                .take(),
        )
    };
    c.install_built(
        "discussion_",
        p(),
        &[
            (
                "learner",
                "user_id",
                "private.company_participant_memberships",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("status").eq("active"))
                    .and(
                        Expr::col("organisation_id")
                            .eq(scalar("discussion_poster", "organisation_id")),
                    ),
                "select,update(user_id)",
            ),
            (
                "enrolment",
                "user_id",
                "public.course_enrolments",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("status").is_in(["enrolled", "completed"]))
                    .and(
                        Expr::col("course_run_id").eq(scalar("discussion_poster", "course_run_id")),
                    ),
                "select,update(user_id)",
            ),
            (
                "room",
                "id",
                "public.chat_rooms",
                Expr::col("id")
                    .eq(scalar("discussion_poster", "id"))
                    .and(Expr::col("kind").eq("participant_course")),
                "select,update(id)",
            ),
            (
                "member",
                "room_id",
                "public.chat_members",
                Expr::col("room_id")
                    .eq(scalar("discussion_poster", "id"))
                    .and(Expr::col("user_id").eq(uid()))
                    .and(Expr::col("removed_at").is_null()),
                "select,update(room_id)",
            ),
            (
                "document",
                "id",
                "public.documents",
                Expr::col("id").eq(scalar("discussion_upload", "id")),
                "select,update(id)",
            ),
            (
                "version",
                "id",
                "public.document_versions",
                Expr::col("id").eq(scalar("discussion_upload", "version_id")),
                "select,update(id)",
            ),
        ],
    )?;

    let protection_gate = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "discussion_protection"))
            .and_where(Expr::col("route").eq("/rpc/set_course_chat_protection"))
            .take(),
    );
    c.install_built(
        "discussion_",
        protection_gate,
        &[
            (
                "client",
                "user_id",
                "public.client_organisation_memberships",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("removed_at").is_null())
                    .and(
                        Expr::col("organisation_id")
                            .eq(scalar("discussion_protection", "organisation_id")),
                    ),
                "select,update(user_id)",
            ),
            (
                "change",
                "organisation_id,enabled,version",
                "private.course_chat_protection_settings",
                protection_target(),
                "select,insert(organisation_id),update(enabled,version)",
            ),
        ],
    )?;

    let managed_gate = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "discussion_managed"))
            .take(),
    );
    c.install_built(
        "discussion_",
        managed_gate,
        &[
            (
                "manage",
                "id",
                "public.chat_rooms",
                Expr::col("kind")
                    .eq("participant_course")
                    .and(Expr::col("id").eq(scalar("discussion_managed", "id"))),
                "select,update(id)",
            ),
            (
                "origin",
                "room_id,user_id,manual,assignment,unknown",
                "private.participant_chat_origins",
                Expr::tuple([Expr::col("room_id"), Expr::col("user_id")])
                    .in_subquery(
                        Query::select()
                            .columns(["id", "user_key"])
                            .from(("private", "discussion_managed"))
                            .take(),
                    )
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from(("private", "discussion_assignment"))
                            .take(),
                    )),
                "select,insert,update(manual,assignment,unknown)",
            ),
        ],
    )?;
    Ok(())
}

fn scalar(relation: &'static str, field: &'static str) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(field)
                .from(("private", relation))
                .take()
                .into(),
        ),
    )
}

fn protection_target() -> Expr {
    let own = || Expr::col(("course_chat_protection_settings", "organisation_id"));
    let global = || Expr::col(("p", "global_write"));
    let permitted = global()
        .and(own().is_null())
        .or(global().not().and(own().equals(("p", "organisation_id"))));
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "discussion_protection"), "p")
            .and_where(permitted)
            .take(),
    )
}

use super::actor_check;
use crate::commands::{Commands, filtered_member, member, path, scalar_field, setting, uid};
use sea_query::{Expr, ExprTrait, Query};

fn owns_expertise() -> Expr {
    Expr::custom_keyword("CURRENT_USER")
        .eq("authenticated")
        .and(setting("request.method").eq("POST"))
        .and(path().eq("/rpc/save_own_expertise"))
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "catalogue_actor"))
                .and_where(Expr::col("id").eq(uid()))
                .take(),
        ))
}

fn deselection() -> Expr {
    Expr::col("user_id")
        .cast_as("text")
        .eq(setting("luminovia.deselect_user"))
        .and(
            Expr::col("topic_id")
                .cast_as("text")
                .eq(setting("luminovia.deselect_topic")),
        )
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "own_expertise_",
        owns_expertise(),
        &[
            (
                "selected",
                "topic_id",
                "public.lecturer_topics",
                Expr::col("user_id").eq(uid()),
                "select",
            ),
            (
                "links",
                "user_id,topic_id,verified",
                "public.lecturer_topics",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("verified").not())
                    .and(
                        Expr::col("valid_until").is_null().or(Expr::col("topic_id")
                            .cast_as("text")
                            .eq(setting("luminovia.deselect_topic"))),
                    ),
                "select,insert(user_id,topic_id),delete",
            ),
        ],
    )?;

    let active = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "catalogue_people"))
            .and_where(Expr::col("active"))
            .and_where(
                Expr::col("id")
                    .cast_as("text")
                    .eq(setting("luminovia.deselect_user")),
            )
            .take(),
    );
    let staff = path()
        .is_in([
            "/rpc/course_catalogue_json_apply",
            "/rpc/set_lecturer_expertise",
        ])
        .and(actor_check(Expr::col("roles").and(Expr::col("verify"))))
        .and(active);
    let own = owns_expertise().and(uid().cast_as("text").eq(setting("luminovia.deselect_user")));
    let linked = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("public", "lecturer_topics"))
            .and_where(deselection())
            .take(),
    );
    c.install_built(
        "deselect_",
        staff.or(own).and(linked.not()),
        &[
            (
                "state",
                "user_id,topic_id,version,evidence_id",
                "private.qualification_states",
                deselection(),
                "select,update(version,evidence_id)",
            ),
            (
                "proof",
                "id,user_id,topic_id,withdrawn_at",
                "private.qualification_evidence",
                deselection().and(member("id", "deselect_state", "evidence_id")),
                "select(id,withdrawn_at),update(withdrawn_at)",
            ),
            (
                "events",
                "user_id,topic_id,actor_id,action,version,evidence_id",
                "private.qualification_events",
                deselection()
                    .and(Expr::col("actor_id").eq(uid()))
                    .and(Expr::col("action").eq("deselect"))
                    .and(member("version", "deselect_state", "version")),
                "insert(user_id,topic_id,actor_id,action,version,evidence_id)",
            ),
        ],
    )?;
    let verify = || scalar_field("catalogue_actor", "verify");
    c.install_built(
        "catalogue_edit_",
        scalar_field("catalogue_actor", "roles"),
        &[
            (
                "profiles",
                "id,display_name,locale,time_zone",
                "public.profiles",
                Expr::col("id")
                    .eq(scalar_field("catalogue_actor", "target"))
                    .and(Expr::col("id").ne(uid()))
                    .and(actor_check(Expr::col("users").or(Expr::col("verify")))),
                "select,update(display_name,locale,time_zone)",
            ),
            (
                "topics",
                "id",
                "public.topics",
                Expr::col("archived_at").is_null().and(verify()),
                "select,update(id)",
            ),
            (
                "expertise",
                "user_id,topic_id,verified",
                "public.lecturer_topics",
                filtered_member("user_id", "catalogue_people", "id", Expr::col("active"))
                    .and(verify()),
                "select,insert(user_id,topic_id),delete",
            ),
        ],
    )
}

use crate::commands::{Commands, member, path, uid};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let target_access = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "enrol_target"))
            .take(),
    );
    c.install_built(
        "enrol_lock_",
        target_access.clone(),
        &[
            (
                "course",
                "id",
                "public.course_runs",
                member("id", "enrol_target", "id"),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                member("id", "enrol_target", "organisation_id"),
                "select,update(id)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                member("id", "enrol_target", "person"),
                "select,update(id)",
            ),
            (
                "member",
                "user_id",
                "private.company_participant_memberships",
                Expr::tuple([Expr::col("user_id"), Expr::col("organisation_id")])
                    .in_subquery(
                        Query::select()
                            .columns(["person", "organisation_id"])
                            .from(("private", "enrol_target"))
                            .take(),
                    )
                    .and(Expr::col("status").eq("active")),
                "select,update(user_id)",
            ),
        ],
    )?;
    c.install_built(
        "enrol_write_",
        target_access,
        &[
            (
                "registration",
                "course_run_id,user_id,status,enrolled_by,updated_at,course_content_version,course_completion_policy_version",
                "public.course_enrolments",
                Expr::tuple([Expr::col("course_run_id"), Expr::col("user_id")]).in_subquery(
                    Query::select()
                        .columns(["id", "person"])
                        .from(("private", "enrol_target"))
                        .take(),
                ),
                "select,insert(course_run_id,user_id,status,enrolled_by,course_content_version,course_completion_policy_version),update(status,updated_at,course_content_version)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.enrolment.changed"))
                    .and(member("resource_id", "enrol_target", "id")),
                "insert",
            ),
            (
                "rooms",
                "id,owner_id",
                "public.chat_rooms",
                Expr::col("kind")
                    .eq("participant_course")
                    .and(member("course_run_id", "enrol_target", "id")),
                "select,update(id)",
            ),
            (
                "members",
                "room_id,user_id,joined_at,removed_at",
                "public.chat_members",
                member("room_id", "enrol_write_rooms", "id")
                    .and(member("user_id", "enrol_target", "person")),
                "select,insert(room_id,user_id),update(joined_at,removed_at)",
            ),
            (
                "origins",
                "room_id,user_id,manual,assignment,unknown",
                "private.participant_chat_origins",
                member("room_id", "enrol_write_rooms", "id")
                    .and(member("user_id", "enrol_target", "person")),
                "select,insert,update(manual,assignment,unknown)",
            ),
        ],
    )?;
    let publish_permission = path()
        .eq("/rpc/publish_course_welcome_content")
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "enrol_premium"))
                .and_where(Expr::col("writable"))
                .and_where(Expr::col("staff").or(Expr::col("client")))
                .take(),
        ));
    c.install_built(
        "enrol_publish_",
        publish_permission,
        &[
            (
                "course",
                "id",
                "public.course_runs",
                member("id", "enrol_premium", "id"),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                member("id", "enrol_premium", "organisation_id"),
                "select,update(id)",
            ),
            (
                "settings",
                "organisation_id",
                "private.company_premium_settings",
                member("organisation_id", "enrol_premium", "organisation_id")
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "welcome",
                "course_run_id,version,description,objectives,joining_instructions,heading,welcome_message,schedule_information,contact_instructions,protect_instructions,attachment_ids,published_by",
                "private.course_welcome_revisions",
                member("course_run_id", "enrol_premium", "id")
                    .and(Expr::col("published_by").eq(uid())),
                "insert",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrolment_writes_keep_target_pair_and_publish_gates() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("writer_fixture"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for name in [
            "enrol_lock_course",
            "enrol_lock_member",
            "enrol_write_registration",
            "enrol_write_rooms",
            "enrol_write_members",
            "enrol_write_origins",
            "enrol_publish_welcome",
        ] {
            assert!(sql.contains(name), "missing {name}");
        }
        assert!(sql.contains("course_content_version"));
        assert!(sql.contains("participant_course"));
        assert!(sql.contains("publish_course_welcome_content"));
        assert!(sql.contains("published_by"));
        assert!(sql.contains("grant select,insert,update(manual,assignment,unknown) on private.enrol_write_origins to authenticated;"));
    }
}

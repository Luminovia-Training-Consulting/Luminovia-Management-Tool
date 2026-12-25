//! Group visibility is separate from pending invitation visibility. Only an
//! active owner who is still a member can supply an actionable invitation.
use super::{
    Projection,
    commands::{Commands, filtered_member, member, path, selected_uuid, setting_uuid, uid},
};
use sea_query::{Expr, ExprTrait, Query};

fn actor(column: &'static str) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(column)
                .from(("private", "topics_actor"))
                .take()
                .into(),
        ),
    )
}

fn different_owner(person: Expr) -> Expr {
    crate::commands::distinct(Expr::col("owner_id"), person)
}

mod groups {
    use super::*;

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "topics_write_",
            path().eq("/rpc/create_chat_group").and(actor("manager")),
            &[
                (
                    "runs",
                    "id,organisation_id",
                    "public.course_runs",
                    Expr::col("archived_at")
                        .is_null()
                        .and(Expr::col("id").eq(setting_uuid("luminovia.topic_run"))),
                    "select,update(id)",
                ),
                (
                    "platform",
                    "enabled",
                    "private.platform_lms_settings",
                    Expr::col("enabled"),
                    "select,update(enabled)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    Expr::col("archived_at").is_null().and(member(
                        "id",
                        "topics_write_runs",
                        "organisation_id",
                    )),
                    "select,update(id)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    Expr::col("enabled")
                        .and(Expr::col("activation"))
                        .and(member("organisation_id", "topics_write_company", "id")),
                    "select,update(organisation_id)",
                ),
            ],
        )?;
        c.install_built(
            "topics_write_",
            path().is_in([
                "/rpc/create_chat_group",
                "/rpc/create_invitation_only_topic",
            ]),
            &[
                (
                    "new",
                    "id,kind,title,owner_id,course_run_id,invitation_only",
                    "public.chat_rooms",
                    Expr::col("owner_id").eq(uid()).and(
                        Expr::col("kind")
                            .eq("topic")
                            .and(Expr::col("course_run_id").is_null().and(actor("staff")))
                            .or(Expr::col("kind").eq("participant_course").and(member(
                                "course_run_id",
                                "topics_write_runs",
                                "id",
                            ))),
                    ),
                    "select,insert(kind,title,owner_id,course_run_id,invitation_only)",
                ),
                (
                    "initial",
                    "room_id,user_id",
                    "public.chat_members",
                    Expr::col("room_id")
                        .eq(setting_uuid("luminovia.topic_room"))
                        .and(member("room_id", "topics_write_new", "id"))
                        .and(
                            filtered_member(
                                "user_id",
                                "topics_candidates",
                                "id",
                                Expr::col("staff").or(Expr::col("participant")),
                            )
                            .or(member(
                                "user_id",
                                "topics_roster",
                                "user_id",
                            )),
                        ),
                    "insert",
                ),
            ],
        )?;
        c.install_built(
            "topics_write_",
            path().eq("/rpc/manage_chat_member"),
            &[(
                "members",
                "room_id,user_id,joined_at,removed_at",
                "public.chat_members",
                filtered_member(
                    "room_id",
                    "reader_chat_topic_managed",
                    "id",
                    different_owner(Expr::col(("chat_members", "user_id"))),
                )
                .and(Expr::col("user_id").eq(setting_uuid("luminovia.topic_target"))),
                "select,insert(room_id,user_id),update(joined_at,removed_at)",
            )],
        )?;
        c.install_built(
            "topics_write_",
            path().is_in(["/rpc/create_chat_group", "/rpc/manage_chat_member"]),
            &[(
                "origins",
                "room_id,user_id,manual,assignment,unknown",
                "private.participant_chat_origins",
                filtered_member(
                    "room_id",
                    "reader_chat_topic_managed",
                    "id",
                    Expr::col("kind").eq("participant_course"),
                ),
                "select,insert,update(manual,assignment,unknown)",
            )],
        )?;
        Ok(())
    }
}
mod identity {
    //! Identity, actor, room scope, and management projections for chat topics.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn reader_chat_topic_staff() -> SelectStatement {
        let role = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in([
                "owner",
                "admin",
                "management",
                "lecturer",
                "senior_lecturer",
            ]))
            .take();
        Query::select()
            .columns([("p", "id"), ("p", "display_name")])
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::exists(role))
            .take()
    }

    pub(super) fn topics_actor() -> SelectStatement {
        let staff = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_chat_topic_staff"))
            .and_where(Expr::col("id").equals(("i", "id")))
            .take();
        let manager = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("courses.manage"))
            .take();
        let internal = Query::select()
            .expr(Expr::val(1))
            .from(("private", "installation_identity"))
            .and_where(Expr::col("edition").eq("internal"))
            .take();
        Query::select()
            .column(("i", "id"))
            .expr_as(Expr::exists(staff), "staff")
            .expr_as(Expr::exists(manager), "manager")
            .from_as(("private", "reader_identity"), "i")
            .and_where(Expr::col(("i", "operational")))
            .and_where(Expr::exists(internal))
            .take()
    }

    pub(super) fn topics_rooms() -> SelectStatement {
        let actor = Query::select()
            .expr(Expr::val(1))
            .from(("private", "topics_actor"))
            .take();
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "kind"),
                ("r", "owner_id"),
                ("r", "invitation_only"),
                ("r", "course_run_id"),
            ])
            .from_as(("private", "reader_chat_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id")).equals(("s", "id")),
            )
            .and_where(Expr::col(("r", "kind")).is_in([
                "topic",
                "participant_course",
                "lecturer_course",
            ]))
            .and_where(Expr::exists(actor))
            .take()
    }

    pub(super) fn reader_chat_topic_managed() -> SelectStatement {
        Query::select()
            .column(("r", sea_query::Asterisk))
            .from_as(("private", "topics_rooms"), "r")
            .join_as(
                JoinType::CrossJoin,
                ("private", "topics_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("r", "owner_id"))
                    .equals(("a", "id"))
                    .or(Expr::col(("r", "kind"))
                        .is_in(["participant_course", "lecturer_course"])
                        .and(Expr::col(("a", "manager")))),
            )
            .take()
    }
}
mod invitations {
    //! Topic invitation projections preserve distinct sent, received, and pending inbox views.
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn topics_sent() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "room_id"),
                ("i", "invitee_id"),
                ("p", "display_name"),
                ("i", "created_at"),
            ])
            .from_as(("private", "chat_topic_invitations"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_chat_topic_managed"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("i", "room_id"))
                    .and(Expr::col(("r", "kind")).eq("topic")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_chat_topic_staff"),
                "p",
                Expr::col(("p", "id")).equals(("i", "invitee_id")),
            )
            .and_where(Expr::col(("i", "status")).eq("pending"))
            .and_where(Expr::col(("i", "inviter_id")).eq(uid()))
            .take()
    }

    pub(super) fn reader_chat_topic_received() -> SelectStatement {
        Query::select()
            .columns([
                ("i", "id"),
                ("i", "room_id"),
                ("i", "inviter_id"),
                ("i", "status"),
                ("r", "title"),
                ("p", "display_name"),
                ("i", "created_at"),
            ])
            .from_as(("private", "chat_topic_invitations"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("i", "room_id"))
                    .and(Expr::col(("r", "kind")).eq("topic"))
                    .and(Expr::col(("r", "owner_id")).equals(("i", "inviter_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_chat_topic_staff"),
                "p",
                Expr::col(("p", "id")).equals(("i", "inviter_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("m", "user_id")).equals(("p", "id")))
                    .and(Expr::col(("m", "removed_at")).is_null()),
            )
            .and_where(Expr::col(("i", "invitee_id")).eq(uid()))
            .and_where(Expr::SubQuery(
                None,
                Box::new(
                    Query::select()
                        .column("staff")
                        .from(("private", "topics_actor"))
                        .take()
                        .into(),
                ),
            ))
            .take()
    }

    pub(super) fn topics_inbox() -> SelectStatement {
        Query::select()
            .columns(["id", "room_id", "title", "display_name", "created_at"])
            .from(("private", "reader_chat_topic_received"))
            .and_where(Expr::col("status").eq("pending"))
            .take()
    }
}
mod rosters {
    use super::{actor, path, selected_uuid, setting_uuid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    pub(super) fn topics_candidates() -> SelectStatement {
        let staff = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_chat_topic_staff"), "s")
            .and_where(Expr::col(("s", "id")).equals(("p", "id")))
            .take();
        let participant = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).eq("participant"))
            .take();
        Query::select()
            .column(("p", "id"))
            .expr_as(Expr::exists(staff), "staff")
            .expr_as(Expr::exists(participant), "participant")
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "active")).eq(true))
            .and_where(selected_uuid(
                Expr::col(("p", "id")),
                "luminovia.topic_people",
            ))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "topics_actor"))
                    .and_where(Expr::col("staff").or(Expr::col("manager")))
                    .take(),
            ))
            .take()
    }
    pub(super) fn topics_existing() -> SelectStatement {
        Query::select()
            .columns(["id", "course_run_id"])
            .from(("public", "chat_rooms"))
            .and_where(Expr::col("kind").eq("participant_course"))
            .and_where(Expr::col("course_run_id").eq(setting_uuid("luminovia.topic_run")))
            .and_where(actor("manager"))
            .take()
    }
    pub(super) fn topics_courses() -> SelectStatement {
        Query::select()
            .columns([("j", "id"), ("j", "course_run_id")])
            .from_as(("public", "jobs"), "j")
            .and_where(path().eq("/rpc/create_chat_group"))
            .and_where(actor("manager"))
            .take()
    }
    pub(super) fn topics_roster() -> SelectStatement {
        let mut learners = Query::select()
            .expr(Expr::col(("r", "id")))
            .expr(Expr::col(("e", "user_id")))
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("p", "active")).eq(true)),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                    .and(Expr::col(("m", "status")).eq("active")),
            )
            .and_where(Expr::col(("r", "id")).eq(setting_uuid("luminovia.topic_run")))
            .and_where(actor("manager"))
            .take();
        let staff = Query::select()
            .expr(Expr::col(("j", "course_run_id")))
            .expr(Expr::col(("c", "lecturer_id")))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_chat_topic_staff"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).eq(setting_uuid("luminovia.topic_run")))
            .and_where(actor("manager"))
            .take();
        learners.union(UnionType::Distinct, staff).take()
    }
    pub(super) fn topics_grants() -> SelectStatement {
        let mut learners = Query::select()
            .expr(Expr::col(("r", "id")))
            .expr(Expr::col(("e", "user_id")))
            .from_as(("private", "reader_chat_topic_managed"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_enrolments"),
                "e",
                Expr::col(("e", "course_run_id"))
                    .equals(("r", "course_run_id"))
                    .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
            )
            .and_where(Expr::col(("r", "kind")).eq("participant_course"))
            .take();
        let staff = Query::select()
            .expr(Expr::col(("r", "id")))
            .expr(Expr::col(("c", "lecturer_id")))
            .from_as(("private", "reader_chat_topic_managed"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "course_run_id")).equals(("r", "course_run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id"))
                    .equals(("j", "id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .and_where(Expr::col(("r", "kind")).eq("participant_course"))
            .take();
        learners.union(UnionType::All, staff).take()
    }
}
mod write {
    use super::*;

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let people = || selected_uuid(Expr::col("id"), "luminovia.topic_people");
        let topic_path = path();
        c.install_built(
            "topics_write_",
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "topics_actor"))
                    .take(),
            )
            .and(topic_path.is_in([
                "/rpc/create_chat_group",
                "/rpc/create_invitation_only_topic",
                "/rpc/invite_topic_member",
                "/rpc/respond_topic_invitation",
                "/rpc/set_topic_invitation_only",
                "/rpc/leave_topic_group",
                "/rpc/transfer_topic_group_owner",
                "/rpc/manage_chat_member",
            ])),
            &[
                (
                    "people",
                    "id",
                    "public.profiles",
                    people(),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "user_id,role",
                    "public.user_roles",
                    selected_uuid(Expr::col("user_id"), "luminovia.topic_people"),
                    "select,update(user_id)",
                ),
            ],
        )?;
        c.install_built(
            "topics_write_",
            path().is_in([
                "/rpc/invite_topic_member",
                "/rpc/revoke_topic_invitation",
                "/rpc/set_topic_invitation_only",
                "/rpc/leave_topic_group",
                "/rpc/transfer_topic_group_owner",
                "/rpc/manage_chat_member",
            ]),
            &[(
                "rooms",
                "id,kind,owner_id,invitation_only",
                "public.chat_rooms",
                member("id", "topics_rooms", "id"),
                "select,update(id)",
            )],
        )?;
        c.install_built(
            "topics_write_",
            path().eq("/rpc/set_topic_invitation_only"),
            &[(
                "mode",
                "id,invitation_only",
                "public.chat_rooms",
                filtered_member(
                    "id",
                    "reader_chat_topic_managed",
                    "id",
                    Expr::col("kind").eq("topic"),
                ),
                "select,update(invitation_only)",
            )],
        )?;
        let owner_or_target_staff = Expr::col("owner_id").eq(uid()).or(Expr::col("owner_id")
            .eq(setting_uuid("luminovia.topic_target"))
            .and(
                Expr::col("owner_id").in_subquery(
                    Query::select()
                        .column(("m", "user_id"))
                        .from_as(("private", "messaging_members"), "m")
                        .and_where(Expr::col(("m", "room_id")).equals(("chat_rooms", "id")))
                        .and_where(Expr::col(("m", "active")))
                        .and_where(
                            Expr::col(("m", "management")).or(Expr::col(("m", "general_staff"))),
                        )
                        .take(),
                ),
            ));
        c.install_built(
            "topics_write_",
            path().eq("/rpc/transfer_topic_group_owner"),
            &[(
                "transfer",
                "id,owner_id",
                "public.chat_rooms",
                filtered_member("id", "topics_rooms", "id", Expr::col("kind").eq("topic"))
                    .and(owner_or_target_staff),
                "select,update(owner_id)",
            )],
        )?;
        c.install_built(
            "topics_write_",
            path().eq("/rpc/leave_topic_group"),
            &[(
                "leave",
                "room_id,user_id,removed_at",
                "public.chat_members",
                Expr::col("user_id").eq(uid()).and(filtered_member(
                    "room_id",
                    "topics_rooms",
                    "id",
                    Expr::col("kind").eq("topic").and(different_owner(uid())),
                )),
                "select,update(removed_at)",
            )],
        )?;
        c.install_built(
            "topics_write_",
            path().is_in([
                "/rpc/invite_topic_member",
                "/rpc/create_invitation_only_topic",
            ]),
            &[(
                "invite",
                "id,room_id,inviter_id,invitee_id,status,created_at,decided_at",
                "private.chat_topic_invitations",
                filtered_member(
                    "room_id",
                    "reader_chat_topic_managed",
                    "id",
                    Expr::col("kind").eq("topic"),
                ),
                "select,insert,update(id,inviter_id,status,created_at,decided_at)",
            )],
        )?;
        c.install_built(
            "topics_write_",
            path().eq("/rpc/revoke_topic_invitation"),
            &[(
                "revoke",
                "id,room_id,status,decided_at",
                "private.chat_topic_invitations",
                filtered_member(
                    "room_id",
                    "reader_chat_topic_managed",
                    "id",
                    Expr::col("kind").eq("topic"),
                ),
                "select,update(status,decided_at)",
            )],
        )?;
        let received = member("id", "reader_chat_topic_received", "id");
        c.install_built(
            "topics_write_",
            path().eq("/rpc/respond_topic_invitation"),
            &[
                (
                    "offered",
                    "id",
                    "public.chat_rooms",
                    member("id", "reader_chat_topic_received", "room_id"),
                    "select,update(id)",
                ),
                (
                    "answer",
                    "id,room_id,inviter_id,status,decided_at",
                    "private.chat_topic_invitations",
                    Expr::col("invitee_id").eq(uid()).and(received),
                    "select,update(status,decided_at)",
                ),
                (
                    "join",
                    "room_id,user_id,joined_at,removed_at",
                    "public.chat_members",
                    Expr::col("user_id").eq(uid()).and(filtered_member(
                        "room_id",
                        "reader_chat_topic_received",
                        "room_id",
                        Expr::col("status").is_in(["pending", "accepted"]),
                    )),
                    "select,insert(room_id,user_id),update(joined_at,removed_at)",
                ),
            ],
        )?;
        let log = Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("action").is_in([
                "chat.group_created",
                "chat.member_added",
                "chat.member_removed",
                "chat.member_left",
                "chat.owner_transferred",
                "chat.invitation_mode_changed",
            ]))
            .and(Expr::col("resource_id").eq(setting_uuid("luminovia.topic_room")));
        c.install_built(
            "topics_write_",
            path().is_in([
                "/rpc/set_topic_invitation_only",
                "/rpc/leave_topic_group",
                "/rpc/transfer_topic_group_owner",
                "/rpc/create_invitation_only_topic",
                "/rpc/create_chat_group",
                "/rpc/manage_chat_member",
            ]),
            &[(
                "log",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                log,
                "insert",
            )],
        )?;
        Ok(())
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!(
        "reader_chat_topic_staff",
        identity::reader_chat_topic_staff()
    ),
    built_view!("topics_actor", identity::topics_actor()),
    built_view!("topics_rooms", identity::topics_rooms()),
    built_view!(
        "reader_chat_topic_managed",
        identity::reader_chat_topic_managed()
    ),
    built_view!("topics_sent", invitations::topics_sent()),
    built_view!(
        "reader_chat_topic_received",
        invitations::reader_chat_topic_received()
    ),
    built_view!("topics_inbox", invitations::topics_inbox()),
    built_view!("topics_candidates", rosters::topics_candidates()),
    built_view!("topics_existing", rosters::topics_existing()),
    built_view!("topics_courses", rosters::topics_courses()),
    built_view!("topics_roster", rosters::topics_roster()),
    built_view!("topics_grants", rosters::topics_grants()),
];

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write::commands(c)?;
    groups::commands(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roster_deduplicates_but_membership_sources_preserve_multiplicity() {
        let view = |name| PROJECTIONS.iter().find(|p| p.name == name).unwrap().rows();
        let roster = view("topics_roster");
        assert!(roster.contains(" UNION ") && !roster.contains(" UNION ALL "));
        assert!(view("topics_grants").contains(" UNION ALL "));
    }

    #[test]
    fn owner_guards_cover_both_departure_and_member_administration() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("writer"))).unwrap();
        let text = String::from_utf8(output).unwrap();
        for (view, subject) in [
            ("leave", "(SELECT auth.uid())"),
            ("members", r#""chat_members"."user_id""#),
        ] {
            let rule = text
                .split_once(&format!("private.topics_write_{view} "))
                .unwrap()
                .1
                .split_once("with local check option")
                .unwrap()
                .0;
            assert!(
                rule.contains(&format!(r#""owner_id" IS DISTINCT FROM {subject}"#)),
                "{rule}"
            );
        }
    }
}

//! General chat is internal and operational only. Course chat uses its own
//! routes for Academy and participant identities.
use super::Projection;
use crate::reader_scope::{Source, operational};
use sea_query::Expr;

mod courses {
    //! Course and company labels attached to scoped messaging rooms.
    use crate::commands::uid;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn in_view(id: Expr, view: &'static str) -> Expr {
        id.in_subquery(Query::select().column("id").from(("private", view)).take())
    }

    use crate::reader_scope::grant;

    pub(super) fn messaging_courses() -> SelectStatement {
        let manager = grant("courses.manage");
        let lms = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_lms_clients"), "x")
                .and_where(Expr::col(("x", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        let lecturer = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        let not_blocked = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_company_blocks"), "b")
                .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        )
        .not();
        let confirmed_claim = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "jobs"), "a")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    Expr::col(("c", "job_id")).equals(("a", "id")),
                )
                .and_where(Expr::col(("a", "course_run_id")).equals(("r", "id")))
                .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
                .and_where(Expr::col(("c", "status")).eq("confirmed"))
                .take(),
        );
        let run_access = manager
            .or(lms)
            .or(lecturer.and(not_blocked).and(confirmed_claim));
        let run_id = Func::coalesce([
            Expr::col(("room", "course_run_id")),
            Expr::col(("j", "course_run_id")),
        ]);

        Query::select()
            .column(("room", "id"))
            .expr_as(Expr::col(("j", "id")), "job_id")
            .expr_as(Expr::col(("j", "title")), "job_title")
            .column(("customer", "customer_name"))
            .expr_as(Expr::col(("r", "id")), "run_id")
            .expr_as(Expr::col(("t", "title")), "course_title")
            .expr_as(Expr::col(("o", "id")), "company_id")
            .expr_as(Expr::col(("o", "name")), "company_name")
            .from_as(("private", "reader_chat_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "room",
                Expr::col(("room", "id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id"))
                    .equals(("room", "job_id"))
                    .and(in_view(Expr::col(("j", "id")), "reader_visible_jobs")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "jobs"),
                "customer",
                Expr::col(("customer", "id"))
                    .equals(("j", "id"))
                    .and(in_view(Expr::col(("j", "id")), "reader_customer_jobs")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).eq(run_id).and(run_access),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(in_view(Expr::col(("r", "id")), "reader_customer_runs")),
            )
            .and_where(Expr::col(("room", "kind")).is_in(["participant_course", "lecturer_course"]))
            .take()
    }

    pub(super) fn messaging_companies() -> SelectStatement {
        let elevated = grant("users.roles.manage");
        let dashboard = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dashboard_memberships"), "d")
                .and_where(Expr::col(("d", "organisation_id")).equals(("o", "id")))
                .take(),
        );
        Query::select()
            .column(("room", "id"))
            .expr_as(Expr::col(("o", "id")), "company_id")
            .column(("o", "name"))
            .from_as(("private", "reader_chat_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "room",
                Expr::col(("room", "id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("room", "kind")).eq("dm")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id"))
                    .equals(("room", "id"))
                    .and(Expr::col(("m", "removed_at")).is_null())
                    .and(Expr::col(("m", "user_id")).ne(uid())),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).eq("client")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "client_organisation_memberships"),
                "c",
                Expr::col(("c", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("c", "removed_at")).is_null()),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("c", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .and_where(elevated.or(dashboard))
            .take()
    }
}
mod people {
    //! Contact directory and room member projections for messaging.
    use crate::{commands::uid, reader_scope::Source};
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, JoinType, Query, SelectStatement, WithClause,
    };

    fn roles_for(user: Expr, roles: &[&'static str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).eq(user))
                .and_where(Expr::col(("u", "role")).is_in(roles.iter().copied()))
                .take(),
        )
    }

    // Both contact projections use this local CTE. Keep the underlying history
    // scoped to the current identity and to the caller's private or preview source.
    impl Source {
        pub(crate) fn contact_history(self) -> WithClause {
            let history = Query::select()
                .columns(["lecturer_id", "client_id"])
                .from(self.table("reader_chat_history"))
                .take();
            WithClause::new()
                .cte(
                    CommonTableExpression::new()
                        .table_name("history")
                        .materialized(true)
                        .query(history)
                        .to_owned(),
                )
                .to_owned()
        }
    }

    fn history(contact: Expr, peer: &'static str, actor: &'static str) -> Expr {
        contact.in_subquery(
            Query::select()
                .column(peer)
                .from("history")
                .and_where(Expr::col(actor).eq(uid()))
                .take(),
        )
    }
    pub(super) fn contact_permission(source: Source, contact: Expr) -> Expr {
        let target_client = roles_for(contact.clone(), &["client"]);
        let peer = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(source.table("reader_chat_peers"), "a")
                .join_as(
                    JoinType::InnerJoin,
                    source.table("reader_chat_peers"),
                    "b",
                    Expr::col(("a", "room_id")).equals(("b", "room_id")),
                )
                .and_where(Expr::col(("a", "user_id")).eq(uid()))
                .and_where(Expr::col(("b", "user_id")).eq(contact.clone()))
                .take(),
        );
        let staff_roles = [
            "admin",
            "owner",
            "management",
            "senior_lecturer",
            "lecturer",
        ];
        let mine_client = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(source.table("reader_roles"))
                .and_where(Expr::col("role").eq("client"))
                .take(),
        );
        let client_branch =
            target_client
                .clone()
                .not()
                .and(history(contact.clone(), "lecturer_id", "client_id"));
        let target_client_branch = history(contact.clone(), "client_id", "lecturer_id");
        let staff_branch = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(source.table("reader_roles"))
                .and_where(Expr::col("role").is_in(staff_roles))
                .take(),
        )
        .and(roles_for(contact, &staff_roles))
        .or(peer);
        Expr::case(mine_client, client_branch)
            .case(target_client, target_client_branch)
            .finally(staff_branch)
            .into()
    }

    pub(super) fn messaging_contacts() -> SelectStatement {
        let internal = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "installation_identity"))
                .and_where(Expr::col("edition").eq("internal"))
                .take(),
        );
        Query::select()
            .columns([("p", "id"), ("p", "display_name"), ("u", "role")])
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).equals(("p", "id")),
            )
            .and_where(internal)
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::col(("p", "id")).ne(uid()))
            .and_where(super::operational())
            .and_where(contact_permission(Source::Private, Expr::col(("p", "id"))))
            .with_cte(Source::Private.contact_history())
            .take()
    }
    pub(super) fn messaging_members() -> SelectStatement {
        Query::select()
            .columns([
                ("m", "room_id"),
                ("m", "user_id"),
                ("p", "display_name"),
                ("m", "joined_at"),
                ("p", "active"),
            ])
            .expr_as(Expr::col(("p", "id")).eq(uid()), "own")
            .expr_as(
                roles_for(
                    Expr::col(("p", "id")),
                    &["owner", "admin", "lecturer", "senior_lecturer"],
                ),
                "general_staff",
            )
            .expr_as(
                roles_for(Expr::col(("p", "id")), &["management"]),
                "management",
            )
            .from_as(("private", "reader_chat_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("m", "user_id")),
            )
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .take()
    }

    #[test]
    fn messaging_directory_reuses_history_and_keeps_internal_scope() {
        let sql = messaging_contacts()
            .to_string(sea_query::PostgresQueryBuilder)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(sql.matches(r#""private"."reader_chat_history""#).count(), 1);
        assert_eq!(sql.matches(r#""history" AS MATERIALIZED"#).count(), 1);
        assert_eq!(sql.matches(r#""p"."id" IN (SELECT"#).count(), 2);
        assert!(sql.contains(r#""edition" = 'internal'"#));
        assert!(sql.contains(r#""p"."active""#));
        assert!(sql.contains(r#""private"."reader_chat_peers""#));
    }
}
mod scope {
    use super::super::commands::{path, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn reader_chat_scope() -> SelectStatement {
        Query::select()
            .column("id")
            .from(("private", "reader_task_rooms"))
            .and_where(Expr::exists(
                Query::select()
                    .column("edition")
                    .from(("private", "installation_identity"))
                    .and_where(Expr::col("edition").eq("internal"))
                    .take(),
            ))
            .take()
    }
    pub(super) fn messaging_message_keys() -> SelectStatement {
        Query::select()
            .columns([("m", "id"), ("m", "room_id"), ("m", "deleted_at")])
            .from_as(("public", "messages"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_chat_scope"),
                "s",
                Expr::col(("s", "id")).equals(("m", "room_id")),
            )
            .and_where(path().is_in([
                "/rpc/hide_chat_message",
                "/rpc/clear_personal_chat",
                "/rpc/react_to_message",
            ]))
            .take()
    }
    pub(super) fn messaging_rooms() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "kind"),
                ("r", "title"),
                ("r", "description"),
                ("r", "settings_version"),
            ])
            .expr_as(Expr::col(("r", "owner_id")).eq(uid()), "owned")
            .columns([
                ("r", "retention_hours"),
                ("r", "retention_version"),
                ("m", "pinned"),
                ("m", "pinned_rank"),
                ("m", "personal_archived"),
            ])
            .from_as(("private", "reader_chat_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_rooms"),
                "r",
                Expr::col(("r", "id")).equals(("s", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "chat_members"),
                "m",
                Expr::col(("m", "room_id"))
                    .equals(("r", "id"))
                    .and(Expr::col(("m", "user_id")).eq(uid()))
                    .and(Expr::col(("m", "removed_at")).is_null()),
            )
            .take()
    }
    pub(super) fn messaging_retention() -> SelectStatement {
        let admin = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_roles"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "rp",
                Expr::col(("rp", "role")).equals(("r", "role")),
            )
            .and_where(Expr::col(("r", "role")).is_in(["owner", "admin"]))
            .and_where(Expr::col(("rp", "permission")).eq("users.manage"))
            .take();
        let moderator = Query::select()
            .column("permission")
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("chat.moderate"))
            .take();
        Query::select()
            .columns([("d", "hours"), ("d", "version")])
            .expr_as(Expr::exists(admin), "administrator")
            .expr_as(Expr::exists(moderator), "moderator")
            .from_as(("private", "chat_retention_default"), "d")
            .and_where(super::operational())
            .take()
    }
    pub(super) fn messaging_positions() -> SelectStatement {
        Query::select()
            .columns([("m", "room_id"), ("m", "id"), ("m", "created_at")])
            .from_as(("public", "messages"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_chat_scope"),
                "s",
                Expr::col(("s", "id")).equals(("m", "room_id")),
            )
            .and_where(path().eq("/rpc/mark_chat_read"))
            .take()
    }
    pub(super) fn messaging_pin_ranks() -> SelectStatement {
        Query::select()
            .column("pinned_rank")
            .from(("public", "chat_members"))
            .and_where(Expr::col("user_id").eq(uid()))
            .and_where(Expr::col("pinned").eq(true))
            .and_where(path().eq("/rpc/set_chat_pin"))
            .take()
    }
}
mod write_rooms {
    use crate::commands::{Commands, member, path, setting, setting_uuid, uid};
    use sea_query::extension::postgres::PgExpr;
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let peer = setting_uuid("luminovia.chat_peer");
        let pair_key = uid()
            .cast_as("text")
            .concatenate(":")
            .concatenate(Expr::col(("p", "id")).cast_as("text"));
        let reverse_pair = Expr::col(("p", "id"))
            .cast_as("text")
            .concatenate(":")
            .concatenate(uid().cast_as("text"));
        let dm_key = setting("luminovia.chat_pair");
        let dm = Expr::col("kind")
            .eq("dm")
            .and(Expr::col("dm_key").eq(dm_key))
            .and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "messaging_contacts"), "p")
                    .and_where(Expr::col(("p", "id")).eq(peer.clone()))
                    .and_where(Expr::col(("chat_rooms", "dm_key")).is_in([pair_key, reverse_pair]))
                    .take(),
            ));
        c.install_built(
            "messaging_write_",
            path().eq("/rpc/create_dm"),
            &[
                (
                    "dm",
                    "id,kind,dm_key",
                    "public.chat_rooms",
                    dm,
                    "select,insert(kind,dm_key)",
                ),
                (
                    "pair",
                    "room_id,user_id",
                    "public.chat_members",
                    member("room_id", "messaging_write_dm", "id")
                        .and(Expr::col("user_id").is_in([uid(), peer])),
                    "insert",
                ),
            ],
        )?;

        let roles = Query::select()
            .column("role")
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["owner", "admin", "lecturer", "senior_lecturer"]))
            .take();
        c.install_built(
            "messaging_write_",
            path()
                .eq("/rpc/ensure_general_chat")
                .and(Expr::exists(roles)),
            &[
                (
                    "general",
                    "id,kind,title",
                    "public.chat_rooms",
                    Expr::col("kind").eq("general"),
                    "select,insert(kind,title)",
                ),
                (
                    "lounge",
                    "room_id,user_id,removed_at",
                    "public.chat_members",
                    Expr::col("user_id").eq(uid()).and(member(
                        "room_id",
                        "messaging_write_general",
                        "id",
                    )),
                    "select,insert(room_id,user_id),update(removed_at)",
                ),
            ],
        )?;

        let scope = member("id", "reader_chat_scope", "id");
        let grant = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_grants"))
            .and_where(Expr::col("permission").eq("courses.manage"))
            .take();
        c.install_built(
            "messaging_write_",
            path().eq("/rpc/update_chat_group_settings"),
            &[
                (
                    "manager",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "settings",
                    "id,title,description,settings_version",
                    "public.chat_rooms",
                    scope
                        .clone()
                        .and(Expr::col("kind").is_in([
                            "topic",
                            "participant_course",
                            "lecturer_course",
                        ]))
                        .and(
                            Expr::col("owner_id").eq(uid()).or(Expr::col("kind")
                                .is_in(["participant_course", "lecturer_course"])
                                .and(Expr::exists(grant))),
                        ),
                    "select,update(title,description,settings_version)",
                ),
                (
                    "settings_log",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").eq("chat.settings_updated"))
                        .and(member("resource_id", "messaging_write_settings", "id")),
                    "insert",
                ),
            ],
        )?;

        let administrator = Query::select()
            .expr(Expr::val(1))
            .from(("private", "messaging_retention"))
            .and_where(Expr::col("administrator"))
            .take();
        let retention_allowed = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "messaging_retention"), "a")
            .and_where(
                Expr::col(("a", "administrator")).or(Expr::col(("chat_rooms", "kind"))
                    .ne("dm")
                    .and(
                        Expr::col(("chat_rooms", "owner_id"))
                            .eq(uid())
                            .or(Expr::col(("a", "moderator"))),
                    )),
            )
            .take();
        c.install_built(
            "messaging_write_",
            path().eq("/rpc/set_chat_retention_policy"),
            &[
                (
                    "default",
                    "hours,version",
                    "private.chat_retention_default",
                    Expr::exists(administrator),
                    "select,update(hours,version)",
                ),
                (
                    "retention",
                    "id,retention_hours,retention_version",
                    "public.chat_rooms",
                    scope.and(Expr::exists(retention_allowed)),
                    "select,update(retention_hours,retention_version)",
                ),
                (
                    "retention_log",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").eq("chat.retention.updated"))
                        .and(
                            Expr::col("resource_id")
                                .is_null()
                                .and(Expr::exists(
                                    Query::select()
                                        .expr(Expr::val(1))
                                        .from(("private", "messaging_write_default"))
                                        .take(),
                                ))
                                .or(member("resource_id", "messaging_write_retention", "id")),
                        ),
                    "insert",
                ),
            ],
        )?;
        Ok(())
    }
}
mod write_state {
    use crate::commands::{
        Commands, distinct, filtered_member, member, path, setting, setting_uuid, uid,
    };
    use sea_query::{Expr, ExprTrait};

    fn own() -> Expr {
        Expr::col("user_id")
            .eq(uid())
            .and(Expr::col("removed_at").is_null())
            .and(member("room_id", "reader_chat_scope", "id"))
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "messaging_write_",
            path().eq("/rpc/react_to_message"),
            &[(
                "reaction",
                "message_id,user_id,emoji,removed_at",
                "public.message_reactions",
                Expr::col("user_id").eq(uid()).and(filtered_member(
                    "message_id",
                    "messaging_message_keys",
                    "id",
                    Expr::col("deleted_at").is_null(),
                )),
                "select,insert,update(removed_at)",
            )],
        )?;
        c.install_built(
            "messaging_write_",
            path().is_in(["/rpc/clear_personal_chat", "/rpc/hide_chat_message"]),
            &[
                (
                    "hidden",
                    "message_id,user_id",
                    "private.chat_hidden_messages",
                    Expr::col("user_id").eq(uid()).and(filtered_member(
                        "message_id",
                        "messaging_message_keys",
                        "id",
                        distinct(setting("luminovia.chat_effect_write"), Expr::val("rust-v1"))
                            .or(path()
                                .eq("/rpc/hide_chat_message")
                                .and(setting("luminovia.chat_effect").eq("hide"))
                                .and(
                                    Expr::col("id")
                                        .eq(setting_uuid("luminovia.chat_effect_target")),
                                ))
                            .or(path()
                                .eq("/rpc/clear_personal_chat")
                                .and(setting("luminovia.chat_effect").eq("clear"))
                                .and(
                                    Expr::col("room_id")
                                        .eq(setting_uuid("luminovia.chat_effect_target")),
                                )),
                    )),
                    "select,insert",
                ),
                (
                    "generation",
                    "room_id,hidden_generation",
                    "public.chat_members",
                    own(),
                    "select,update(hidden_generation)",
                ),
            ],
        )?;
        c.install_built(
        "messaging_write_",
        path().eq("/rpc/clear_personal_chat"),
        &[(
            "clear",
            "room_id,personal_history_cleared,personal_archived,pinned,pinned_rank,manual_unread_at,hidden_generation",
            "public.chat_members",
            own(),
            "select,update(personal_history_cleared,personal_archived,pinned,pinned_rank,manual_unread_at,hidden_generation)",
        )],
    )?;
        c.install_built(
            "messaging_write_",
            path().eq("/rpc/set_chat_personal_archive"),
            &[
                (
                    "profile",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "archives",
                    "room_id,personal_archived",
                    "public.chat_members",
                    own(),
                    "select,update(personal_archived)",
                ),
            ],
        )?;
        c.install_built(
            "messaging_write_",
            path().is_in(["/rpc/set_chat_pin", "/rpc/move_chat_pin"]),
            &[(
                "pins",
                "room_id,pinned,pinned_rank",
                "public.chat_members",
                own(),
                "select,update(pinned,pinned_rank)",
            )],
        )?;
        c.install_built(
            "messaging_write_",
            path().is_in([
                "/rpc/mark_chat_unread",
                "/rpc/clear_chat_manual_unread",
                "/rpc/mark_chat_read",
            ]),
            &[(
                "markers",
                "room_id,manual_unread_at",
                "public.chat_members",
                own(),
                "select,update(manual_unread_at)",
            )],
        )?;
        c.install_built(
            "messaging_write_",
            path().eq("/rpc/mark_chat_read"),
            &[(
                "positions",
                "room_id,last_read_at,last_read_message_id,muted",
                "public.chat_members",
                own(),
                "select,update(last_read_at,last_read_message_id,muted)",
            )],
        )?;
        Ok(())
    }
}
pub(super) fn contact_permission(source: Source, contact: Expr) -> Expr {
    people::contact_permission(source, contact)
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_chat_scope", scope::reader_chat_scope()),
    built_view!("messaging_courses", courses::messaging_courses()),
    built_view!("messaging_companies", courses::messaging_companies()),
    built_view!("messaging_message_keys", scope::messaging_message_keys()),
    built_view!("messaging_rooms", scope::messaging_rooms()),
    built_view!("messaging_members", people::messaging_members()),
    built_view!("messaging_contacts", people::messaging_contacts()),
    built_view!("messaging_retention", scope::messaging_retention()),
    built_view!("messaging_positions", scope::messaging_positions()),
    built_view!("messaging_pin_ranks", scope::messaging_pin_ranks()),
];

pub(super) fn commands(
    c: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    write_rooms::commands(c)?;
    write_state::commands(c)
}

#[test]
fn personal_chat_state_requires_current_membership_and_account() {
    let mut output = Vec::new();
    commands(&mut crate::commands::Commands::new(
        &mut output,
        Some("writer"),
    ))
    .unwrap();
    let ddl = String::from_utf8(output).unwrap();
    let rule = |name: &str| {
        ddl.split_once(&format!("private.messaging_write_{name} "))
            .unwrap()
            .1
            .split_once("with local check option")
            .unwrap()
            .0
    };
    for name in [
        "generation",
        "clear",
        "archives",
        "pins",
        "markers",
        "positions",
    ] {
        let condition = rule(name);
        for guard in [
            r#""user_id" = (SELECT auth.uid())"#,
            r#""removed_at" IS NULL"#,
            r#""private"."reader_chat_scope""#,
        ] {
            assert!(condition.contains(guard), "{name} missing {guard}");
        }
    }
    assert!(rule("reaction").contains(r#""deleted_at" IS NULL"#));
    for pin in [
        "luminovia.chat_effect_write",
        "luminovia.chat_effect_target",
        "luminovia.chat_effect'",
    ] {
        assert!(rule("hidden").contains(pin), "missing {pin}");
    }
}

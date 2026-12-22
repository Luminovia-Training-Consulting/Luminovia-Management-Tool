//! Account projections separate the independent guest name editor from staff
//! preferences and exact document-version access.
use super::{Projection, commands::Commands};
use std::io::{self, Write};

mod pictures {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn statement() -> SelectStatement {
        let avatar_version = Query::select()
            .columns([
                ("v", "id"),
                ("v", "mime_type"),
                ("v", "size_bytes"),
                ("d", "owner_id"),
            ])
            .from_as(("public", "document_versions"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "kind")).eq("avatar"))
                    .and(Expr::col(("d", "scope")).eq("personal"))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).is_not_null())
            .take();
        let options = Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "account_options"))
                .take(),
        );
        Query::select()
            .column(("p", "id"))
            .expr_as(Expr::col(("v", "id")), "version_id")
            .columns([("v", "mime_type"), ("v", "size_bytes"), ("a", "updated_at")])
            .from_as(("private", "profile_people"), "p")
            .join_as(
                JoinType::LeftJoin,
                ("public", "profile_avatars"),
                "a",
                Expr::col(("a", "user_id")).equals(("p", "id")),
            )
            .join_subquery(
                JoinType::LeftJoin,
                avatar_version,
                "v",
                Expr::col(("v", "id"))
                    .equals(("a", "document_version_id"))
                    .and(Expr::col(("v", "owner_id")).equals(("p", "id"))),
            )
            .and_where(options)
            .take()
    }

    #[test]
    fn picture_metadata_keeps_the_avatar_timestamp_when_version_is_unavailable() {
        let sql = statement().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.starts_with(r#"SELECT "p"."id", "v"."id" AS "version_id", "v"."mime_type", "v"."size_bytes", "a"."updated_at""#));
        assert_eq!(sql.matches("LEFT JOIN").count(), 2);
        assert!(sql.contains(r#""v"."owner_id" = "p"."id""#));
        assert!(sql.contains(r#""v"."sha256" IS NOT NULL"#));
        assert!(sql.contains("account_options"));
    }
}
mod read {
    //! Read-only account settings and contact projections.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn roles(list: &[&'static str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(list.iter().copied()))
                .take(),
        )
    }

    pub(super) fn account_options() -> SelectStatement {
        Query::select()
            .columns([("a", "id"), ("p", "mode")])
            .expr_as(roles(&["owner", "admin"]), "privileged")
            .expr_as(
                roles(&[
                    "lecturer",
                    "senior_lecturer",
                    "admin",
                    "owner",
                    "management",
                ]),
                "staff",
            )
            .expr_as(roles(&["client"]), "company")
            .columns([("v", "topics_version"), ("v", "topics_visible")])
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "privileged_authenticator_policy"),
                "p",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "staff_contact_visibility"),
                "v",
                Expr::col(("v", "user_id")).equals(("a", "id")),
            )
            .and_where(Expr::col(("p", "singleton")))
            .and_where(Expr::col(("a", "operational")))
            .take()
    }

    pub(super) fn account_personal() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "locale"),
                ("u", "theme"),
                ("u", "sidebar_collapsed"),
                ("u", "version"),
            ])
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "account_ui_preferences"),
                "u",
                Expr::col(("u", "user_id")).equals(("p", "id")),
            )
            .and_where(
                Expr::col(("a", "operational"))
                    .or(Expr::col(("a", "guest")))
                    .or(Expr::col(("a", "participant"))),
            )
            .take()
    }

    pub(super) fn account_dashboard() -> SelectStatement {
        Query::select()
            .columns([
                ("d", "widget_order"),
                ("d", "hidden_widgets"),
                ("d", "version"),
            ])
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_preferences"),
                "d",
                Expr::col(("d", "user_id")).equals(("a", "id")),
            )
            .and_where(Expr::col(("a", "operational")))
            .take()
    }

    pub(super) fn account_contacts() -> SelectStatement {
        Query::select()
            .column(("p", "phone"))
            .expr_as(Expr::col(("u", "email")).cast_as("text"), "email")
            .columns([
                ("v", "version"),
                ("v", "phone_visible"),
                ("v", "email_visible"),
                ("a", "staff"),
            ])
            .from_as(("private", "account_options"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("a", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).equals(("p", "id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "staff_contact_visibility"),
                "v",
                Expr::col(("v", "user_id")).equals(("a", "id")),
            )
            .take()
    }

    #[test]
    fn account_read_views_preserve_scope_and_projection_shape() {
        use sea_query::PostgresQueryBuilder;
        let options = account_options().to_string(PostgresQueryBuilder);
        let personal = account_personal().to_string(PostgresQueryBuilder);
        let dashboard = account_dashboard().to_string(PostgresQueryBuilder);
        let contacts = account_contacts().to_string(PostgresQueryBuilder);
        for role in ["owner", "admin", "lecturer", "senior_lecturer", "client"] {
            assert!(options.contains(role));
        }
        for field in ["topics_version", "topics_visible", "privileged", "company"] {
            assert!(options.contains(field));
        }
        for field in ["locale", "theme", "sidebar_collapsed", "participant"] {
            assert!(personal.contains(field));
        }
        for field in ["widget_order", "hidden_widgets", "operational"] {
            assert!(dashboard.contains(field));
        }
        for field in ["phone", "email", "phone_visible", "email_visible", "staff"] {
            assert!(contacts.contains(field));
        }
        assert!(contacts.contains("auth"));
        assert!(
            contacts.find(r#"AS "email""#).unwrap() < contacts.find(r#""v"."version""#).unwrap()
        );
    }
}
mod write {
    use crate::commands::{Commands, path, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};

    fn identity_scope(predicate: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_identity"))
                .and_where(predicate)
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let user = uid();
        let operational = Expr::col("operational");
        let personal = identity_scope(
            operational
                .clone()
                .or(Expr::col("guest"))
                .or(Expr::col("participant")),
        );
        let staff = identity_scope(operational);
        c.install_built(
            "settings_",
            path().eq("/rpc/save_ui_preferences").and(personal.clone()),
            &[
                (
                    "profile",
                    "id,locale",
                    "public.profiles",
                    Expr::col("id").eq(user.clone()).and(Expr::col("active")),
                    "select,update(locale)",
                ),
                (
                    "ui",
                    "user_id,theme,sidebar_collapsed,version,updated_at",
                    "private.account_ui_preferences",
                    Expr::col("user_id").eq(user.clone()),
                    "select,insert(user_id),update(theme,sidebar_collapsed,version,updated_at)",
                ),
            ],
        )?;
        c.install_built(
            "settings_",
            path()
                .is_in([
                    "/rpc/save_dashboard_preferences",
                    "/rpc/save_contact_visibility_preferences",
                ])
                .and(staff.clone()),
            &[
                (
                    "widgets",
                    "user_id,widget_order,hidden_widgets,version,updated_at",
                    "private.dashboard_preferences",
                    Expr::col("user_id").eq(user.clone()),
                    "select,insert(user_id),update(widget_order,hidden_widgets,version,updated_at)",
                ),
                (
                    "contacts",
                    "user_id,phone_visible,email_visible,version,updated_at",
                    "private.staff_contact_visibility",
                    Expr::col("user_id").eq(user.clone()),
                    "select,insert(user_id),update(phone_visible,email_visible,version,updated_at)",
                ),
            ],
        )?;
        c.install_built(
            "account_write_",
            path().eq("/rpc/save_profile_display_name").and(personal),
            &[(
                "name",
                "id,display_name",
                "public.profiles",
                Expr::col("id").eq(user.clone()).and(Expr::col("active")),
                "select,update(display_name)",
            )],
        )?;
        c.install_built(
        "account_write_",
        path()
            .is_in([
                "/rpc/save_profile_topic_preferences",
                "/rpc/set_profile_avatar",
            ])
            .and(staff),
        &[
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(user.clone()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "topics",
                "user_id,topics_visible,topics_version,updated_at",
                "private.staff_contact_visibility",
                Expr::col("user_id").eq(user.clone()),
                "select,insert(user_id),update(topics_visible,topics_version,updated_at)",
            ),
            (
                "avatar",
                "user_id,document_version_id,updated_at",
                "public.profile_avatars",
                Expr::col("user_id").eq(user.clone()),
                "select,insert(user_id,document_version_id),update(document_version_id,updated_at),delete",
            ),
            (
                "doc",
                "id",
                "public.documents",
                Expr::col("owner_id")
                    .eq(user.clone())
                    .and(Expr::col("uploaded_by").eq(user.clone()))
                    .and(Expr::col("scope").eq("personal"))
                    .and(Expr::col("kind").eq("avatar"))
                    .and(Expr::col("deleted_at").is_null()),
                "select,update(id)",
            ),
            (
                "png",
                "id,document_id,mime_type,size_bytes",
                "public.document_versions",
                Expr::col("status")
                    .eq("clean")
                    .and(Expr::col("sha256").is_not_null())
                    .and(Expr::col("document_id").in_subquery(
                        Query::select()
                            .column("id")
                            .from(("private", "account_write_doc"))
                            .take(),
                    )),
                "select,update(id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(user.clone())
                    .and(Expr::col("resource_id").eq(user.clone()))
                    .and(Expr::col("action").is_in([
                        "profile.avatar_removed",
                        "profile.avatar_selected",
                    ])),
                "insert",
            ),
        ],
    )
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn account_write_commands_keep_route_role_and_column_gates() {
            let mut output = Vec::new();
            let mut commands = Commands::new(&mut output, Some("reader_fixture"));
            super::commands(&mut commands).unwrap();
            let sql = String::from_utf8(output).unwrap();
            for path in [
                "/rpc/save_ui_preferences",
                "/rpc/save_dashboard_preferences",
                "/rpc/save_contact_visibility_preferences",
                "/rpc/save_profile_display_name",
                "/rpc/save_profile_topic_preferences",
                "/rpc/set_profile_avatar",
            ] {
                assert!(sql.contains(path));
            }
            for privilege in [
                "update(locale)",
                "update(widget_order,hidden_widgets,version,updated_at)",
                "update(display_name)",
                "insert(user_id,document_version_id),update(document_version_id,updated_at),delete",
            ] {
                assert!(sql.contains(privilege));
            }
            assert!(sql.contains("reader_identity"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("account_options", read::account_options()),
    built_view!("account_personal", read::account_personal()),
    built_view!("account_dashboard", read::account_dashboard()),
    built_view!("account_contacts", read::account_contacts()),
    built_view!("account_pictures", pictures::statement()),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

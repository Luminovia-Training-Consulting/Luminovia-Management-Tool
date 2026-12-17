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

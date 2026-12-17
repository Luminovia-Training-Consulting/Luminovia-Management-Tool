use crate::commands::{Commands, member, path, uid};
use sea_query::{Expr, ExprTrait};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "mail_admin_",
        path()
            .is_in([
                "/rpc/save_mail_configuration",
                "/rpc/retry_course_mail_delivery",
            ])
            .and(super::writable()),
        &[
            (
                "installation",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal")),
                "select,update(singleton)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role,user_id",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
        ],
    )?;
    c.install_built(
        "mail_retry_",
        path()
            .eq("/rpc/retry_course_mail_delivery")
            .and(super::writable()),
        &[
            (
                "item",
                "id,state,attempts,available_at,lease_token,lease_until,last_outcome,error_code,finished_at,academy_authorized_at",
                "private.notification_email_outbox",
                member("id", "mail_retry_notice", "outbox_id"),
                "select(id,state,attempts,error_code,finished_at),update(state,attempts,available_at,lease_token,lease_until,last_outcome,error_code,finished_at,academy_authorized_at)",
            ),
            (
                "history",
                "outbox_id,failed_at,actor_id,request_id,attempt_count,error_code",
                "private.course_mail_delivery_retries",
                member("outbox_id", "mail_retry_notice", "outbox_id"),
                "select(outbox_id,failed_at,actor_id,request_id)",
            ),
            (
                "record",
                "outbox_id,failed_at,actor_id,request_id,attempt_count,error_code",
                "private.course_mail_delivery_retries",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(member("outbox_id", "mail_retry_notice", "outbox_id")),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("mail.course_delivery_requeued"))
                    .and(member("resource_id", "mail_retry_notice", "outbox_id")),
                "insert",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_write_commands_keep_scoped_retry_and_admin_grants() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("reader_fixture"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("mail_admin_installation"));
        assert!(sql.contains("/rpc/save_mail_configuration"));
        assert!(sql.contains("/rpc/retry_course_mail_delivery"));
        assert!(sql.contains("mail_retry_item"));
        assert!(sql.contains("mail_retry_notice"));
        assert!(sql.contains("mail.course_delivery_requeued"));
        assert!(sql.contains("update(singleton)"));
        assert!(sql.contains("select(outbox_id,failed_at,actor_id,request_id)"));
    }
}

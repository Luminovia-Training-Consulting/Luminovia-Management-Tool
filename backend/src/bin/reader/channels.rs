//! Self-service device registration. Public configuration and device labels
//! are readable separately from endpoint and subscription key mutations.
use crate::{
    Projection,
    commands::{Commands, uid},
};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
use std::io::{self, Write};

/// Mail diagnostics and the retry command must agree on eligible events.
pub(super) const fn course_mail_kinds() -> [&'static str; 11] {
    [
        "session_reminder",
        "course_preparation_updated",
        "course_question",
        "course_answer",
        "course_resource_shared",
        "course_quiz_published",
        "course_attendance_updated",
        "course_schedule_changed",
        "academy_course_enrolled",
        "course_completion_issued",
        "course_completion_revoked",
    ]
}

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("notice_delivery_options", delivery()),
    built_view!("notice_push", push()),
    built_view!("notice_devices", devices()),
    built_view!("notice_upcoming", upcoming()),
];

fn internal_actor() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "notice_actor"))
            .and_where(Expr::col("edition").eq("internal"))
            .and_where(Expr::col("participant").not())
            .take(),
    )
}

fn delivery() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "edition"),
            ("d", "email_enabled"),
            ("d", "quiet_start"),
            ("d", "quiet_end"),
            ("d", "time_zone"),
            ("d", "version"),
        ])
        .expr_as(
            Expr::col(("u", "email_confirmed_at")).is_not_null(),
            "verified",
        )
        .from_as(("private", "notice_actor"), "a")
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("a", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "delivery_preferences"),
            "d",
            Expr::col(("d", "user_id")).equals(("a", "id")),
        )
        .and_where(
            Expr::col(("a", "edition"))
                .ne("internal")
                .or(Expr::col(("a", "participant")).not()),
        )
        .take()
}

fn push() -> SelectStatement {
    Query::select()
        .columns(["enabled", "public_key"])
        .from(("private", "push_configuration"))
        .and_where(Expr::col("singleton"))
        .and_where(internal_actor())
        .take()
}

fn owned() -> Expr {
    Expr::col("user_id").eq(uid())
}
fn devices() -> SelectStatement {
    let configured = Query::select()
        .expr(1)
        .from(("private", "notice_push"))
        .take();
    Query::select()
        .columns([
            "id",
            "device_token",
            "label",
            "created_at",
            "expires_at",
            "consent_generation",
        ])
        .from(("private", "push_subscriptions"))
        .and_where(owned())
        .and_where(Expr::col("active"))
        .and_where(Expr::exists(configured))
        .take()
}

fn upcoming() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("s", "starts_at")])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take()
}

// Recurring reminders reuse their notification ID. Bind the outbox entry
// to the actual occurrence, and push to the current device consent only.
fn occurrence(outbox: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "channel_write_reminders"), "n")
            .and_where(Expr::col(("n", "id")).equals((outbox, "notification_id")))
            .and_where(Expr::col(("n", "created_at")).equals((outbox, "occurrence_at")))
            .take(),
    )
}
fn current_consent() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "notice_devices"), "d")
            .and_where(
                Expr::col(("d", "id")).equals(("notification_push_outbox", "subscription_id")),
            )
            .and_where(
                Expr::col(("d", "consent_generation"))
                    .equals(("notification_push_outbox", "subscription_generation")),
            )
            .take(),
    )
}

pub(super) fn commands(access: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let delivery = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "notice_delivery_options"))
            .take(),
    );
    access.install_built(
        "channel_write_",
        delivery,
        &[(
            "delivery",
            "user_id,email_enabled,quiet_start,quiet_end,time_zone,version,updated_at",
            "private.delivery_preferences",
            owned(),
            "select,update(email_enabled,quiet_start,quiet_end,time_zone,version,updated_at)",
        )],
    )?;
    let reminder = owned().and(Expr::col("kind").is_in([
        "task_due",
        "session_reminder",
        "contract_expiring",
        "qualification_expiring",
    ]));
    let targets = [
        (
            "devices",
            "id,user_id,endpoint,p256dh,auth_secret,device_token,label,active,expires_at,updated_at,consent_generation",
            "private.push_subscriptions",
            owned(),
            "select(id,endpoint,active,expires_at,consent_generation,device_token,p256dh,auth_secret),insert(user_id,endpoint,p256dh,auth_secret,device_token,label,expires_at),update(p256dh,auth_secret,device_token,label,active,expires_at,updated_at,consent_generation)",
        ),
        (
            "reminders",
            "id,user_id,kind,resource_id,created_at",
            "public.notifications",
            reminder,
            "select,insert(user_id,kind,resource_id,created_at)",
        ),
        (
            "email",
            "notification_id,occurrence_at",
            "private.notification_email_outbox",
            occurrence("notification_email_outbox"),
            "select,insert(notification_id,occurrence_at)",
        ),
        (
            "push",
            "notification_id,subscription_id,occurrence_at,subscription_generation",
            "private.notification_push_outbox",
            occurrence("notification_push_outbox").and(current_consent()),
            "select,insert(notification_id,subscription_id,occurrence_at,subscription_generation)",
        ),
    ];
    access.install_built("channel_write_", internal_actor(), &targets)
}

pub(super) fn separate_writers(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    super::notification_create::separate_writers(out, login)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn device_list_omits_subscription_credentials() {
        let sql = devices().to_string(PostgresQueryBuilder);
        for secret in ["endpoint", "p256dh", "auth_secret"] {
            assert!(!sql.contains(secret));
        }
        assert!(sql.contains("consent_generation"));
        assert!(sql.contains("auth.uid()"));
    }
    #[test]
    fn outbox_entries_require_current_occurrences_and_push_consent() {
        let mut out = Vec::new();
        commands(&mut Commands::new(&mut out, Some("writer"))).unwrap();
        let sql = String::from_utf8(out).unwrap();
        for table in ["notification_email_outbox", "notification_push_outbox"] {
            assert!(sql.contains(&format!(r#""n"."created_at" = "{table}"."occurrence_at""#)));
        }
        assert!(sql.contains(
            r#""d"."consent_generation" = "notification_push_outbox"."subscription_generation""#
        ));
    }
}

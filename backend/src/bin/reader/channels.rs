//! Self-service device registration. Public configuration and device labels
//! are readable separately from endpoint and subscription key mutations.
use crate::{
    Projection,
    commands::{Commands, uid},
};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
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
    built_view!("notice_course_start_lecturer", course_start_lecturer()),
    built_view!("notice_course_start_company", course_start_company()),
    built_view!("notice_course_start_lecturers", course_start_lecturers()),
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

fn unblocked_lecturer(lecturer: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturer_blocks"), "blk")
            .and_where(Expr::col(("blk", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("blk", "lecturer_id")).eq(lecturer))
            .and_where(Expr::col(("blk", "blocked")))
            .take(),
    )
    .not()
}

fn course_start_base() -> SelectStatement {
    Query::select()
        .column(("r", "id"))
        .expr_as(Func::min(Expr::col(("s", "starts_at"))), "starts_at")
        .columns([("t", "title"), ("r", "time_zone"), ("b", "code")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            InnerJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "building_blocks"),
            "b",
            Expr::col(("b", "id")).equals(("t", "building_block_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("r", "archived_at")).is_null())
        .and_where(internal_actor())
        .group_by_columns([
            ("r", "id"),
            ("t", "title"),
            ("r", "time_zone"),
            ("b", "code"),
        ])
        .take()
}

fn course_start_lecturer() -> SelectStatement {
    let confirmed_claim = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "c")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    course_start_base()
        .and_where(confirmed_claim)
        .and_where(unblocked_lecturer(uid()))
        .take()
}

fn course_start_company() -> SelectStatement {
    let client_role = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "ur")
            .and_where(Expr::col(("ur", "user_id")).eq(uid()))
            .and_where(Expr::col(("ur", "role")).eq("client"))
            .take(),
    );
    let assigned_lecturer = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "c")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("c", "lecturer_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(unblocked_lecturer(Expr::col(("p", "id"))))
            .take(),
    );
    course_start_base()
        .join_as(
            InnerJoin,
            ("public", "client_organisation_memberships"),
            "m",
            Expr::col(("m", "organisation_id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("m", "user_id")).eq(uid()))
                .and(Expr::col(("m", "removed_at")).is_null()),
        )
        .and_where(client_role)
        .and_where(assigned_lecturer)
        .take()
}

fn course_start_lecturers() -> SelectStatement {
    let unblocked = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturer_blocks"), "blk")
            .and_where(Expr::col(("blk", "organisation_id")).equals(("cr", "organisation_id")))
            .and_where(Expr::col(("blk", "lecturer_id")).equals(("p", "id")))
            .and_where(Expr::col(("blk", "blocked")))
            .take(),
    )
    .not();
    Query::select()
        .distinct()
        .expr_as(Expr::col(("cr", "id")), "run_id")
        .expr_as(Expr::col(("p", "id")), "lecturer_id")
        .column(("p", "display_name"))
        .from_as(("private", "notice_course_start_company"), "v")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "cr",
            Expr::col(("cr", "id")).equals(("v", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "course_run_id")).equals(("cr", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("j", "id"))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("c", "lecturer_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(unblocked)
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
        "course_start_lecturer_reminder",
        "course_start_company_reminder",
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
    #[test]
    fn course_start_reminder_views_and_grants_keep_isolation() {
        let lecturer = course_start_lecturer().to_string(PostgresQueryBuilder);
        assert!(lecturer.contains("company_lecturer_blocks"));
        assert!(lecturer.contains("MIN("));
        assert!(lecturer.contains("building_blocks"));
        assert!(lecturer.contains("GROUP BY"));
        let company = course_start_company().to_string(PostgresQueryBuilder);
        assert!(company.contains("client_organisation_memberships"));
        assert!(company.contains("company_lecturer_blocks"));
        assert!(company.contains("MIN("));
        assert!(company.contains("GROUP BY"));
        let lecturers = course_start_lecturers().to_string(PostgresQueryBuilder);
        assert!(lecturers.contains("notice_course_start_company"));
        assert!(lecturers.contains("company_lecturer_blocks"));
        assert!(lecturers.contains("DISTINCT"));
        let mut out = Vec::new();
        commands(&mut Commands::new(&mut out, Some("writer"))).unwrap();
        let sql = String::from_utf8(out).unwrap();
        assert!(sql.contains("course_start_lecturer_reminder"));
        assert!(sql.contains("course_start_company_reminder"));
    }
}

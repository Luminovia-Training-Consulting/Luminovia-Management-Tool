//! Typed read projections for course mail retries.
use crate::commands::{path, setting, setting_uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn mail_retry_notice() -> SelectStatement {
    Query::select()
        .columns([("n", "id"), ("n", "user_id"), ("n", "kind")])
        .expr_as(Expr::col(("d", "id")), "outbox_id")
        .expr_as(
            Expr::col(("n", "created_at")).equals(("d", "occurrence_at")),
            "same_occurrence",
        )
        .column(("d", "academy_release_commit"))
        .from_as(("private", "notification_email_outbox"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "notifications"),
            "n",
            Expr::col(("n", "id")).equals(("d", "notification_id")),
        )
        .and_where(path().eq("/rpc/retry_course_mail_delivery"))
        .and_where(Expr::col(("d", "id")).eq(setting_uuid("luminovia.mail_delivery")))
        .and_where(super::writable())
        .and_where(Expr::col(("n", "kind")).is_in(crate::channels::course_mail_kinds()))
        .take()
}

pub(super) fn mail_retry_recipient() -> SelectStatement {
    let implicit_role = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "r")
            .and_where(Expr::col(("r", "user_id")).equals(("n", "user_id")))
            .and_where(Expr::col(("r", "role")).is_in([
                "owner",
                "admin",
                "management",
                "lecturer",
                "senior_lecturer",
                "client",
            ]))
            .take(),
    );
    let release_current = Expr::exists(
        one("private", "reader_installation", "i")
            .join_as(
                JoinType::CrossJoin,
                ("private", "oversight_transport"),
                "t",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("i", "installed_release")).equals(("n", "academy_release_commit")),
            )
            .and_where(Expr::col(("t", "smtp_enabled")))
            .and_where(Expr::col(("t", "smtp_configured")))
            .take(),
    );
    let category = setting("luminovia.retry_category");
    let categories = ["chat", "courses", "events", "reminders"];
    let email_choice: Expr = Expr::case(
        Expr::col(("n", "academy_release_commit"))
            .is_null()
            .and(category.clone().is_in(categories)),
        Func::cust("pg_catalog.jsonb_extract_path")
            .arg(Expr::col(("f", "delivery_channels")))
            .arg("email")
            .arg(category),
    )
    .finally(Expr::val(Option::<String>::None).cast_as("jsonb"))
    .into();
    let implicit = Func::coalesce([Expr::col(("p", "version")).eq(1), Expr::val(false)]);
    Query::select()
        .expr_as(Expr::col(("p", "email_enabled")), "opted")
        .expr_as(implicit.and(implicit_role), "implicit")
        .columns([
            ("f", "reminders"),
            ("f", "events"),
            ("f", "job_updates"),
            ("f", "chat"),
        ])
        .expr_as(release_current, "release_current")
        .expr_as(email_choice, "email_choice")
        .expr_as(
            Expr::col(("p", "version")).cast_as("int"),
            "preference_version",
        )
        .from_as(("private", "mail_retry_notice"), "n")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "u",
            Expr::col(("u", "id"))
                .equals(("n", "user_id"))
                .and(Expr::col(("u", "active"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "a",
            Expr::col(("a", "id"))
                .equals(("u", "id"))
                .and(Expr::col(("a", "email_confirmed_at")).is_not_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "delivery_preferences"),
            "p",
            Expr::col(("p", "user_id")).equals(("u", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "notification_preferences"),
            "f",
            Expr::col(("f", "user_id")).equals(("u", "id")),
        )
        .take()
}

#[test]
fn retry_recipient_preserves_category_json_path_and_release_fences() {
    use sea_query::PostgresQueryBuilder;
    let notice = mail_retry_notice().to_string(PostgresQueryBuilder);
    let recipient = mail_retry_recipient().to_string(PostgresQueryBuilder);
    assert!(notice.contains("retry_course_mail_delivery"));
    assert!(notice.contains("luminovia.mail_delivery"));
    for kind in crate::channels::course_mail_kinds() {
        assert!(notice.contains(kind));
    }
    assert!(recipient.contains("email_confirmed_at"));
    assert!(recipient.contains("jsonb_extract_path"));
    assert!(recipient.contains("luminovia.retry_category"));
    assert!(recipient.contains("installed_release") && recipient.contains("smtp_configured"));
    assert!(recipient.contains("preference_version") && recipient.contains("email_choice"));
}

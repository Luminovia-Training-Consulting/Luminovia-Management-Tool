//! Recipient delivery and outbox gates after a course offer publication.
use super::source::{publication, source};
use crate::commands::{Commands, Definition, member, setting, setting_uuid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::InnerJoin,
    Query,
    extension::postgres::{PgBinOper, PgFunc},
};
use std::io::{self, Write};

pub(super) fn install(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let gate = source()
        .and(publication())
        .and(setting("luminovia.filter_origin").eq("published"))
        .and(setting("luminovia.filter_kind").eq("course_offer_published"))
        .and(setting_uuid("luminovia.filter_resource").eq(super::job()))
        .and(setting("luminovia.filter_stage").eq("insert"));

    let target_job = super::job();
    let notice_transaction = Func::cust("pg_catalog.transaction_timestamp");
    let notice_scope = || {
        Expr::col(("n", "kind"))
            .eq("course_offer_published")
            .and(Expr::col(("n", "resource_id")).eq(target_job.clone()))
            .and(Expr::col(("n", "created_at")).eq(notice_transaction.clone()))
            .and(member("user_id", "np_selected", "user_id"))
    };
    let selected_ids = Expr::from(
        Func::cust("pg_catalog.string_to_array")
            .arg(
                Func::cust("NULLIF")
                    .arg(setting("luminovia.offer_mail_ids"))
                    .arg(""),
            )
            .arg(","),
    )
    .cast_as("uuid[]");
    let notices = notice_scope();
    let fresh = notice_scope()
        .and(Expr::col(("n", "id")).eq(PgFunc::any(selected_ids)))
        .and(crate::commands::current_change("n"));

    let delivery_rows = Query::select()
        .expr(1)
        .from_as(("private", "offer_mail_fresh"), "n")
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("n", "user_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "notification_preferences"),
            "p",
            Expr::col(("p", "user_id"))
                .equals(("u", "id"))
                .and(Expr::col(("p", "job_updates"))),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "a",
            Expr::col(("a", "id"))
                .equals(("u", "id"))
                .and(Expr::col(("a", "active"))),
        )
        .and_where(Expr::col(("n", "user_id")).equals(("d", "user_id")))
        .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
        .and_where(
            Expr::from(Func::cust("pg_catalog.length").arg(Expr::col(("u", "email")))).lte(254),
        )
        .and_where(Expr::col(("u", "email")).binary(
            PgBinOper::Regex,
            r"^[^[:space:]<>@,;]+@[^[:space:]<>@,;]+\.[^[:space:]<>@,;]+$",
        ))
        .and_where(crate::reader_scope::lecturer(("u", "id")))
        .take();

    let outbox_rows = Query::select()
        .expr(1)
        .from_as(("private", "offer_mail_fresh"), "n")
        .join_as(
            InnerJoin,
            ("private", "offer_mail_delivery"),
            "d",
            Expr::col(("d", "user_id")).equals(("n", "user_id")),
        )
        .and_where(Expr::col(("o", "notification_id")).equals(("n", "id")))
        .and_where(Expr::col(("o", "occurrence_at")).equals(("n", "created_at")))
        .and_where(Expr::col(("d", "email_enabled")).or(Expr::col(("d", "version")).eq(1)))
        .take();

    let definitions: [Definition<Expr>; 4] = [
        (
            "notices",
            "id,user_id,resource_id,kind,created_at",
            "public.notifications n",
            notices,
            "select(id),insert(user_id,kind,resource_id)",
        ),
        (
            "fresh",
            "id,user_id,created_at",
            "public.notifications n",
            fresh,
            "select",
        ),
        (
            "delivery",
            "user_id,email_enabled,version",
            "private.delivery_preferences d",
            Expr::exists(delivery_rows),
            "select",
        ),
        (
            "outbox",
            "notification_id,occurrence_at",
            "private.notification_email_outbox o",
            Expr::exists(outbox_rows),
            "insert(notification_id,occurrence_at)",
        ),
    ];
    c.install_built("offer_mail_", gate, &definitions)
}

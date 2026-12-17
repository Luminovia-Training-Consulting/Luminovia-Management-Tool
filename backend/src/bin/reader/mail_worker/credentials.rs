use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

fn decrypted(field: &'static str) -> Expr {
    Expr::col(("v", "decrypted_secret"))
        .cast_as("jsonb")
        .binary(PgBinOper::CastJsonField, Expr::val(field))
}

fn active_test(protocol: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "mail_connection_tests"), "t")
            .and_where(Expr::col(("t", "id")).equals(("s", "target")))
            .and_where(Expr::col(("t", "settings_version")).equals(("c", "version")))
            .and_where(Expr::col(("t", "status")).eq("running"))
            .and_where(Expr::col(("t", "protocol")).eq(protocol))
            .and_where(Expr::col(("t", "expires_at")).gt(sea_query::Func::cust("now")))
            .take(),
    )
}

pub(super) fn statement() -> SelectStatement {
    let admin = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "relay_admin"))
            .take(),
    );
    let mut smtp = Query::select()
        .column(("c", "version"))
        .expr_as(Expr::col(("c", "smtp_host")), "host")
        .expr_as(Expr::col(("c", "smtp_port")), "port")
        .expr_as(Expr::col(("c", "smtp_security")), "security")
        .expr_as(Expr::col(("c", "smtp_sender_email")), "sender_email")
        .expr_as(Expr::col(("c", "smtp_sender_name")), "sender_name")
        .expr_as(decrypted("username"), "username")
        .expr_as(decrypted("password"), "password")
        .from_as(("private", "relay_scope"), "s")
        .join_as(
            JoinType::CrossJoin,
            ("private", "mail_transport_settings"),
            "c",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("vault", "decrypted_secrets"),
            "v",
            Expr::col(("v", "id")).equals(("c", "smtp_secret_id")),
        )
        .and_where(Expr::col(("c", "singleton")))
        .and_where(Expr::col(("c", "smtp_enabled")))
        .and_where(
            Expr::col(("s", "operation"))
                .eq("transport")
                .and(Expr::col(("s", "licence")).is_in(["active", "grace"]))
                .or(Expr::col(("s", "operation"))
                    .eq("claim")
                    .and(
                        Expr::col(("s", "internal"))
                            .or(Expr::col(("s", "licence")).eq("active").and(admin)),
                    )
                    .and(active_test("smtp"))),
        )
        .take();
    let imap = Query::select()
        .column(("c", "version"))
        .expr_as(Expr::col(("c", "imap_host")), "host")
        .expr_as(Expr::col(("c", "imap_port")), "port")
        .expr_as(Expr::col(("c", "imap_security")), "security")
        .expr(Expr::val(None::<String>))
        .expr(Expr::val(None::<String>))
        .expr_as(decrypted("username"), "username")
        .expr_as(decrypted("password"), "password")
        .from_as(("private", "relay_scope"), "s")
        .join_as(
            JoinType::CrossJoin,
            ("private", "mail_transport_settings"),
            "c",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("vault", "decrypted_secrets"),
            "v",
            Expr::col(("v", "id")).equals(("c", "imap_secret_id")),
        )
        .and_where(Expr::col(("c", "singleton")))
        .and_where(Expr::col(("c", "imap_enabled")))
        .and_where(Expr::col(("s", "operation")).eq("claim"))
        .and_where(Expr::col(("s", "internal")))
        .and_where(active_test("imap"))
        .take();
    smtp.union(UnionType::All, imap).take()
}

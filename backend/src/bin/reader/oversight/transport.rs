use crate::commands::scalar_field;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn oversight_transport() -> SelectStatement {
    Query::select()
        .columns([
            "version",
            "smtp_enabled",
            "smtp_host",
            "smtp_port",
            "smtp_security",
            "smtp_sender_email",
            "smtp_sender_name",
        ])
        .expr_as(Expr::col("smtp_secret_id").is_not_null(), "smtp_configured")
        .columns(["imap_enabled", "imap_host", "imap_port", "imap_security"])
        .expr_as(Expr::col("imap_secret_id").is_not_null(), "imap_configured")
        .from(("private", "mail_transport_settings"))
        .and_where(Expr::col("singleton"))
        .and_where(scalar_field("oversight_actor", "mail"))
        .take()
}

pub(super) fn oversight_tests() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "protocol"),
            ("t", "status"),
            ("t", "error_code"),
            ("t", "created_at"),
            ("t", "finished_at"),
        ])
        .from_as(("private", "mail_connection_tests"), "t")
        .join_as(
            sea_query::JoinType::InnerJoin,
            ("private", "oversight_transport"),
            "c",
            Expr::col(("c", "version")).equals(("t", "settings_version")),
        )
        .and_where(Expr::col(("t", "protocol")).is_in(["smtp", "imap"]))
        .take()
}

#[test]
fn transport_exposes_only_credential_presence() {
    let sql = oversight_transport().to_string(sea_query::PostgresQueryBuilder);
    for protocol in ["smtp", "imap"] {
        let marker = format!(r#""{protocol}_secret_id" IS NOT NULL AS "{protocol}_configured""#);
        assert!(sql.contains(&marker), "{sql}");
        assert_eq!(
            sql.matches(&format!(r#""{protocol}_secret_id""#)).count(),
            1
        );
    }
    assert!(sql.contains(r#"SELECT "mail" FROM "private"."oversight_actor""#));
}

//! Bound update for the mail transport configuration.
use super::Transport;
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{Error, PgConnection};

pub(super) async fn update(
    db: &mut PgConnection,
    smtp: &Transport,
    imap: &Transport,
    version: i32,
    next: i32,
) -> Result<u64, Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "mail_save_settings"))
            .values([
                ("version", Expr::val(next)),
                ("smtp_enabled", Expr::val(smtp.enabled)),
                ("smtp_host", Expr::val(smtp.host.clone())),
                ("smtp_port", Expr::val(smtp.port)),
                ("smtp_security", Expr::val(smtp.security.clone())),
                ("smtp_sender_email", Expr::val(smtp.sender_email.clone())),
                ("smtp_sender_name", Expr::val(smtp.sender_name.clone())),
                ("imap_enabled", Expr::val(imap.enabled)),
                ("imap_host", Expr::val(imap.host.clone())),
                ("imap_port", Expr::val(imap.port)),
                ("imap_security", Expr::val(imap.security.clone())),
                ("updated_by", crate::invoice_repository::builder::auth_uid()),
                (
                    "updated_at",
                    Expr::val(jiff::Timestamp::now().to_string())
                        .cast_as("text")
                        .cast_as("timestamptz"),
                ),
            ])
            .and_where(Expr::col("version").eq(version)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

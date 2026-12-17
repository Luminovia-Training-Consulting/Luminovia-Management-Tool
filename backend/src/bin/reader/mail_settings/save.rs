use crate::commands::{Commands, distinct, path, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Func, Query};
use std::io::{self, Write};

const SMTP: &str = "Luminovia SMTP transport credentials";
const IMAP: &str = "Luminovia IMAP transport credentials";

fn previous(column: &'static str) -> Expr {
    Expr::from(
        Query::select()
            .column(column)
            .from(("private", "mail_transport_settings"))
            .and_where(Expr::col("singleton"))
            .take(),
    )
}

fn install_secret(column: &'static str, description: &'static str) -> Expr {
    let created = Query::select()
        .column("id")
        .from(("vault", "secrets"))
        .and_where(Expr::col("xmin").eq(Func::cust("pg_catalog.pg_current_xact_id").cast_as("xid")))
        .and_where(Expr::col("description").eq(description))
        .take();
    let secret = Expr::col(column);
    distinct(secret.clone(), previous(column))
        .not()
        .or(secret.in_subquery(created))
}

fn delete_secret(column: &'static str, description: &'static str) -> Expr {
    Expr::col("id")
        .eq(previous(column))
        .and(Expr::col("description").eq(description))
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let internal = scalar_field("oversight_actor", "edition").eq("internal");
    let singleton = Expr::col("singleton");
    c.install_built(
        "mail_save_",
        path().eq("/rpc/save_mail_configuration").and(super::writable()),
        &[
            (
                "settings",
                "version,smtp_enabled,smtp_host,smtp_port,smtp_security,smtp_sender_email,smtp_sender_name,imap_enabled,imap_host,imap_port,imap_security,updated_by,updated_at",
                "private.mail_transport_settings",
                singleton.clone(),
                "select,update",
            ),
            (
                "audit",
                "actor_id,settings_version,action,details",
                "private.mail_configuration_audit",
                Expr::col("actor_id").eq(uid()).and(Expr::col("action").eq("saved")),
                "insert",
            ),
            (
                "smtp",
                "version,smtp_secret_id",
                "private.mail_transport_settings",
                singleton.clone().and(install_secret("smtp_secret_id", SMTP)),
                "select(version),update(smtp_secret_id)",
            ),
            (
                "imap",
                "version,imap_secret_id",
                "private.mail_transport_settings",
                singleton.and(internal.clone()).and(install_secret("imap_secret_id", IMAP)),
                "select(version),update(imap_secret_id)",
            ),
            (
                "old_smtp",
                "id",
                "vault.secrets",
                delete_secret("smtp_secret_id", SMTP),
                "delete",
            ),
            (
                "old_imap",
                "id",
                "vault.secrets",
                internal.and(delete_secret("imap_secret_id", IMAP)),
                "delete",
            ),
        ],
    )
}

#[test]
fn secret_updates_require_same_transaction_or_unchanged_id() {
    let mut buffer = Vec::new();
    commands(&mut Commands::new(&mut buffer, Some("reader_fixture"))).unwrap();
    let sql = String::from_utf8(buffer).unwrap();
    for marker in [
        "pg_catalog.pg_current_xact_id()",
        "IS DISTINCT FROM",
        SMTP,
        IMAP,
        "select(version),update(smtp_secret_id)",
        "select(version),update(imap_secret_id)",
        "grant delete on private.mail_save_old_smtp",
        "grant delete on private.mail_save_old_imap",
    ] {
        assert!(sql.contains(marker), "{sql}");
    }
}

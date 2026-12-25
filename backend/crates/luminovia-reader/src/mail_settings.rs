use super::{Projection, commands::Commands};
use sea_query::{Expr, Query};
use std::io::{self, Write};

mod preflight {
    //! Typed verification for the restricted mail settings writer login.
    use sea_query::{Expr, ExprTrait, Func, Query};

    fn vault_procedures(login: Expr) -> sea_query::SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_proc"), "p")
            .and_where(
                Expr::col(("p", "pronamespace")).eq(Expr::val("vault").cast_as("regnamespace")),
            )
            .and_where(
                Expr::col(("p", "oid"))
                    .ne(Expr::val("vault.create_secret(text,text,text,uuid)")
                        .cast_as("regprocedure")),
            )
            .and_where(
                Func::cust("pg_catalog.has_function_privilege")
                    .arg(login)
                    .arg(Expr::col(("p", "oid")))
                    .arg("EXECUTE")
                    .into(),
            )
            .take()
    }

    fn vault_relations(login: Expr) -> sea_query::SelectStatement {
        let columns = Func::cust("pg_catalog.has_any_column_privilege")
            .arg(login.clone())
            .arg(Expr::col(("c", "oid")))
            .arg("SELECT,INSERT,UPDATE,REFERENCES");
        let table = Func::cust("pg_catalog.has_table_privilege")
            .arg(login)
            .arg(Expr::col(("c", "oid")))
            .arg("DELETE,TRUNCATE,TRIGGER");
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_class"), "c")
            .and_where(
                Expr::col(("c", "relnamespace")).eq(Expr::val("vault").cast_as("regnamespace")),
            )
            .and_where(Expr::col(("c", "relkind")).is_in(["r", "v", "m", "p"]))
            .and_where(columns.or(table))
            .take()
    }

    fn extra_memberships() -> sea_query::SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_auth_members"), "m")
            .and_where(Expr::col(("m", "member")).equals(("r", "oid")))
            .and_where(
                Expr::col(("m", "roleid"))
                    .ne(Expr::val("authenticated").cast_as("regrole"))
                    .or(Expr::col(("m", "admin_option")))
                    .or(Expr::col(("m", "inherit_option"))),
            )
            .take()
    }

    /// Emit a fail-closed role check: an empty regrole cast aborts the installer.
    pub(super) fn check(login: &str) -> String {
        let role = Expr::col(("r", "oid"));
        let allowed = Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_roles"), "r")
            .and_where(Expr::col(("r", "rolname")).eq(login.to_owned()))
            .and_where(Expr::col(("r", "rolcanlogin")))
            .and_where(Expr::col(("r", "rolname")).is_not_in([
                "anon",
                "authenticated",
                "service_role",
                "authenticator",
            ]))
            .and_where(
                Expr::col(("r", "rolsuper"))
                    .or(Expr::col(("r", "rolinherit")))
                    .or(Expr::col(("r", "rolcreatedb")))
                    .or(Expr::col(("r", "rolcreaterole")))
                    .or(Expr::col(("r", "rolreplication")))
                    .or(Expr::col(("r", "rolbypassrls")))
                    .not(),
            )
            .and_where(
                Func::cust("pg_catalog.pg_has_role")
                    .arg(role.clone())
                    .arg("authenticated")
                    .arg("SET")
                    .into(),
            )
            .and_where(Expr::exists(extra_memberships()).not())
            .and_where(Expr::exists(vault_procedures(role.clone())).not())
            .and_where(Expr::exists(vault_relations(role.clone())).not())
            .and_where(
                Expr::from(
                    Func::cust("pg_catalog.has_schema_privilege")
                        .arg(role)
                        .arg("vault")
                        .arg("CREATE"),
                )
                .not(),
            )
            .take();
        crate::trigger_verification::role_check(login, Expr::exists(allowed))
    }

    #[test]
    fn mail_writer_preflight_keeps_vault_privileges_fail_closed() {
        let sql = check("mail_writer_fixture");
        for fragment in [
            "mail_writer_fixture",
            "pg_roles",
            "rolcanlogin",
            "pg_auth_members",
            "authenticated",
            "pg_proc",
            "vault.create_secret(text,text,text,uuid)",
            "has_function_privilege",
            "pg_class",
            "has_any_column_privilege",
            "has_table_privilege",
            "has_schema_privilege",
            "regrole",
        ] {
            assert!(sql.contains(fragment), "missing {fragment}: {sql}");
        }
        for privilege in ["SELECT,INSERT,UPDATE,REFERENCES", "DELETE,TRUNCATE,TRIGGER"] {
            assert!(sql.contains(privilege));
        }
    }
}
mod read {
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
}
mod save {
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
            .and_where(
                Expr::col("xmin").eq(Func::cust("pg_catalog.pg_current_xact_id").cast_as("xid")),
            )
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
}
mod write {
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
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("mail_retry_notice", read::mail_retry_notice()),
    built_view!("mail_retry_recipient", read::mail_retry_recipient()),
];

fn writable() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("mail"))
            .and_where(Expr::col("writable"))
            .take(),
    )
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

// Opt in separately from the normal reader installation. The existing
// NOINHERIT command login can create a secret, never read or rewrite one.
// No other Vault capability may be unlocked by adding USAGE.
pub(super) fn writer(out: &mut impl Write, login: &str) -> io::Result<()> {
    let check = preflight::check(login);
    writeln!(
        out,
        r#"set local lock_timeout='5s';
 {check};
 grant usage on schema vault to "{login}";
 grant execute on function vault.create_secret(text,text,text,uuid) to "{login}";"#
    )?;
    save::commands(&mut Commands::new(out, Some(login)))
}

#[test]
fn mail_writer_uses_one_installer_transaction() {
    let mut out = Vec::new();
    crate::emit(
        ["--mail-writer", "writer_fixture"]
            .into_iter()
            .map(String::from),
        &mut out,
    )
    .unwrap();
    let sql = String::from_utf8(out).unwrap();
    assert!(sql.starts_with("begin; set local search_path=pg_catalog;"));
    assert!(sql.ends_with("commit;\n"));
    assert_eq!(sql.matches("begin;").count(), 1);
    assert_eq!(sql.matches("commit;").count(), 1);
    assert!(sql.find("pg_roles").unwrap() < sql.find("grant usage on schema vault").unwrap());
}

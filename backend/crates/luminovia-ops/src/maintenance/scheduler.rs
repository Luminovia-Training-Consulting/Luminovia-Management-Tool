//! Installer-only access policy shared by timer workers and local push setup.
//! All identifiers come from the Rust service definitions, never request data.
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};
use std::io::{self, Write};

pub(super) fn setting(name: &'static str) -> Expr {
    Func::cust("pg_catalog.current_setting")
        .arg(name)
        .arg(true)
        .into()
}
pub(super) fn parameter(name: &'static str, ty: &'static str) -> Expr {
    Expr::from(Func::cust("NULLIF").arg(setting(name)).arg("")).cast_as(ty)
}
fn session() -> Expr {
    Expr::custom_keyword("SESSION_USER")
}
pub(super) fn login(name: &'static str) -> Expr {
    session()
        .eq(Expr::val(name).cast_as("name"))
        .and(Expr::custom_keyword("CURRENT_USER").eq(session()))
}
fn cron_database() -> Expr {
    Expr::from(Func::cust("pg_catalog.current_database")).eq(setting("cron.database_name"))
}
fn scalar(query: SelectStatement) -> Expr {
    Expr::SubQuery(None, Box::new(query.into()))
}
// The role is always bound as r in both the installer and the auth event reader.
pub(super) fn restricted_role() -> Expr {
    let member = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_auth_members"), "m")
            .and_where(
                Expr::col(("m", "member"))
                    .equals(("r", "oid"))
                    .or(Expr::col(("m", "roleid")).equals(("r", "oid"))),
            )
            .take(),
    );
    let mut role = Expr::col(("r", "rolcanlogin")).and(member.not());
    for field in [
        "rolinherit",
        "rolsuper",
        "rolcreatedb",
        "rolcreaterole",
        "rolreplication",
        "rolbypassrls",
    ] {
        role = role.and(Expr::col(("r", field)).not());
    }
    role
}
pub(super) fn operator(worker: &'static str) -> Expr {
    let role = Query::select()
        .expr(1)
        .from_as(("pg_catalog", "pg_roles"), "r")
        .and_where(Expr::col(("r", "rolname")).eq(worker))
        .and_where(restricted_role())
        .take();
    Expr::custom_keyword("CURRENT_USER")
        .eq(session())
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("pg_catalog", "pg_roles"))
                .and_where(Expr::col("rolname").eq(session()))
                .and_where(Expr::col("rolsuper"))
                .take(),
        ))
        .and(Expr::exists(role))
}
fn require(worker: &'static str, condition: Expr) -> String {
    // Invalid regrole aborts the transaction before any grants can be issued.
    Query::select()
        .expr(Into::<Expr>::into(Expr::case(condition, worker).finally("")).cast_as("regrole"))
        .to_string(PostgresQueryBuilder)
}
pub(super) fn local_install(worker: &'static str) -> String {
    require(worker, operator(worker))
}
pub(super) fn cron_install(worker: &'static str) -> String {
    let extension = Expr::exists(
        Query::select()
            .expr(1)
            .from(("pg_catalog", "pg_extension"))
            .and_where(Expr::col("extname").eq("pg_cron"))
            .take(),
    );
    require(worker, operator(worker).and(cron_database()).and(extension))
}
pub(super) fn current_installation(name: &'static str) -> Expr {
    Expr::col("singleton").and(Expr::col("installation_id").eq(parameter(name, "uuid")))
}
pub(super) fn legacy(
    marker: &'static str,
    jobs: impl IntoIterator<Item = (String, &'static str)>,
) -> SelectStatement {
    let mut matches = sea_query::Cond::any();
    for (name, routine) in jobs {
        let calls = Expr::from(
            Func::cust("pg_catalog.strpos")
                .arg(Func::lower(Expr::col("command")))
                .arg(routine),
        )
        .gt(0);
        matches = matches.add(Expr::col("jobname").eq(name)).add(calls);
    }
    Query::select()
        .distinct()
        .expr_as(true, marker)
        .from(("cron", "job"))
        .and_where(Expr::col("active"))
        .and_where(Expr::col("database").eq(Func::cust("pg_catalog.current_database")))
        .cond_where(matches)
        .take()
}
pub(super) fn trusted(schema: &'static str, worker: &'static str) -> Expr {
    let owner = Query::select()
        .column("relowner")
        .from(("pg_catalog", "pg_class"))
        .and_where(Expr::col("oid").eq(Expr::val(format!("{schema}.legacy")).cast_as("regclass")))
        .take();
    let trusted = Expr::exists(
        Query::select()
            .expr(1)
            .from(("pg_catalog", "pg_roles"))
            .and_where(Expr::col("rolsuper"))
            .and_where(Expr::col("oid").eq(scalar(owner)))
            .take(),
    );
    login(worker)
        .and(setting("role").eq("none"))
        .and(setting("session_replication_role").eq("origin"))
        .and(cron_database())
        .and(trusted)
        .and(Expr::exists(Query::select().expr(1).from((schema, "legacy")).take()).not())
}
pub(super) fn ready(schema: &'static str) -> Expr {
    scalar(
        Query::select()
            .column("ready")
            .from((schema, "identity"))
            .take(),
    )
}
#[derive(Clone, Copy)]
pub(super) enum Access {
    Legacy,
    AlertPolicy,
    AlertEvent,
    Cursor,
    Lock,
    DeleteLocked,
    Delete,
    DetachTask,
    Enrolment,
    Internal,
    Read,
    State,
    Publish,
    Receipt,
    Insert,
}

impl Access {
    fn grants(self) -> &'static str {
        match self {
            Self::AlertPolicy => "select,insert(course_run_id),update(checked_at)",
            Self::AlertEvent => "select,insert(course_run_id,deadline,stage)",
            Self::Legacy => "select,update",
            Self::Cursor => "select,update(last_slot)",
            Self::Lock => "select,update(lock_only)",
            Self::Delete => "select,delete",
            Self::DetachTask => {
                "select,update(source_message_id,version,updated_at,request_payload)"
            }
            Self::DeleteLocked => "select,delete,update(lock_only)",
            Self::Enrolment => "select,update(course_content_version)",
            Self::Internal => "",
            Self::Read => "select",
            Self::State => "select,update(state)",
            Self::Publish => "select,update(status,lifecycle_version)",
            Self::Receipt => "select(payload),insert",
            Self::Insert => "insert",
        }
    }

    fn requires_check(self) -> bool {
        matches!(
            self,
            Self::Cursor
                | Self::AlertPolicy
                | Self::AlertEvent
                | Self::State
                | Self::Publish
                | Self::Receipt
                | Self::Insert
                | Self::Enrolment
        )
    }
}

pub(super) fn view(
    w: &mut impl Write,
    schema: &'static str,
    worker: &'static str,
    name: &'static str,
    query: sea_query::SelectStatement,
    access: Access,
) -> io::Result<()> {
    let rights = access.grants();
    let mut body = query.to_string(sea_query::PostgresQueryBuilder);
    if access.requires_check() {
        body.push_str(" with local check option");
    }
    writeln!(
        w,
        "create view {schema}.{name} with(security_barrier=true) as {body};
        revoke all on {schema}.{name} from public,anon,authenticated,service_role;"
    )?;
    if !rights.is_empty() {
        writeln!(w, "grant {rights} on {schema}.{name} to {worker};")?;
    }
    Ok(())
}

#[test]
fn local_operator_and_cron_installs_share_role_restrictions() {
    for (sql, cron) in [
        (local_install("push_worker"), false),
        (cron_install("timer_worker"), true),
    ] {
        for marker in [
            "pg_auth_members",
            "roleid",
            "member",
            "rolcanlogin",
            "rolinherit",
            "rolsuper",
            "rolcreatedb",
            "rolcreaterole",
            "rolreplication",
            "rolbypassrls",
            "regrole",
        ] {
            assert!(sql.contains(marker), "{marker}");
        }
        assert_eq!(sql.contains("pg_cron"), cron);
        assert_eq!(sql.contains("cron.database_name"), cron);
    }
}

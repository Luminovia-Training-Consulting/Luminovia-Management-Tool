//! Validate the installed reader/command contract without reading business data.
//! Run the emitted SQL with psql -X -v ON_ERROR_STOP=1 as the schema owner.
use super::{access, reader_dao, valid};
use luminovia_backend::transaction_dao::ScriptProfile;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use std::io::{self, Write};

// The two NOINHERIT logins assume authenticated. The shared gate admits both
// session users, while course_room_creator pins the command login alone.
const CREATOR: &str = "course_room_creator";
const INSERT: &str = "course_room_insert";
const PEOPLE: &str = "people_readiness";
const REQUIRED: &[(&str, &str, &str, &str)] = &[
    (access::GATE, "authorized", "bool", "SELECT"),
    ("staff_accounts_people", "setup_pending", "bool", "SELECT"),
    (PEOPLE, "user_id", "uuid", "SELECT"),
    (PEOPLE, "confirmed_after_invite", "bool", "SELECT"),
    (PEOPLE, "confirmed", "bool", "SELECT"),
    (PEOPLE, "pending", "bool", "SELECT"),
    (PEOPLE, "exempt", "bool", "SELECT"),
    (PEOPLE, "cv", "bool", "SELECT"),
    (PEOPLE, "admin", "bool", "SELECT"),
    (PEOPLE, "id", "uuid", "SELECT"),
    (PEOPLE, "parent_contract_id", "uuid", "SELECT"),
    (PEOPLE, "version", "int4", "SELECT"),
    (PEOPLE, "status", "contracts", "SELECT"),
    (PEOPLE, "effective_from", "contracts", "SELECT"),
    (PEOPLE, "expires_at", "contracts", "SELECT"),
    (PEOPLE, "revoked_at", "contracts", "SELECT"),
    (CREATOR, "actor", "uuid", "SELECT"),
    (CREATOR, "offer", "uuid", "SELECT"),
    (CREATOR, "active", "bool", "SELECT"),
    (CREATOR, "roles", "text[]", "SELECT"),
    (CREATOR, "lms_enabled", "bool", "SELECT"),
    (INSERT, "id", "uuid", "SELECT"),
    (INSERT, "job_id", "uuid", "INSERT"),
    (INSERT, "owner_id", "uuid", "INSERT"),
];

// Cast the result, not a constant failure branch: the planner may fold constants
// even on a passing check. The error identifies the missing contract element.
fn require(out: &mut impl Write, condition: Expr, label: &str) -> io::Result<()> {
    let result: Expr = Expr::case(condition, "true")
        .finally(format!("cutover check failed: {label}"))
        .into();
    let sql = Query::select()
        .expr_as(result.cast_as("boolean"), "cutover_ok")
        .to_string(PostgresQueryBuilder);
    writeln!(out, "{sql};")
}

fn column(view: &str, name: &str, kind: &str, privilege: &str) -> Expr {
    // Contract dates and status are projected without a cast. Compare against
    // their installed source types, including any deployment-specific enum.
    let expected = if kind == "contracts" {
        Expr::from(
            Query::select()
                .column("atttypid")
                .from(("pg_catalog", "pg_attribute"))
                .and_where(
                    Expr::col("attrelid").eq(Expr::val("public.contracts").cast_as("regclass")),
                )
                .and_where(Expr::col("attname").eq(name.to_owned()))
                .and_where(Expr::col("attisdropped").not())
                .take(),
        )
    } else {
        Expr::val(kind.to_owned()).cast_as("regtype")
    };
    let allowed = Func::cust("pg_catalog.has_column_privilege")
        .arg("authenticated")
        .arg(Expr::col(("c", "oid")))
        .arg(Expr::col(("a", "attnum")))
        .arg(privilege.to_owned());
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("pg_catalog", "pg_class"), "c")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("pg_catalog", "pg_attribute"),
                "a",
                Expr::col(("a", "attrelid")).equals(("c", "oid")),
            )
            .and_where(
                Expr::col(("c", "oid"))
                    .eq(Expr::val(format!("private.{view}")).cast_as("regclass")),
            )
            .and_where(Expr::col(("c", "relkind")).eq("v"))
            .and_where(Expr::col(("a", "attname")).eq(name.to_owned()))
            .and_where(Expr::col(("a", "attisdropped")).not())
            .and_where(Expr::col(("a", "atttypid")).eq(expected))
            .and_where(allowed.into())
            .take(),
    )
}

fn definition_contains(view: &str, fragment: String) -> Expr {
    let definition = Func::cust("pg_catalog.pg_get_viewdef")
        .arg(Expr::val(format!("private.{view}")).cast_as("regclass"));
    Expr::from(
        Func::cust("pg_catalog.strpos")
            .arg(definition)
            .arg(fragment),
    )
    .gt(0)
}

pub(super) fn emit(
    args: &mut impl Iterator<Item = String>,
    out: &mut impl Write,
) -> io::Result<()> {
    let usage =
        || io::Error::other("Usage: luminovia-reader --check-cutover reader_login command_login");
    let allowed = |s: &String| valid(s) && !s.starts_with("pg_");
    let reader = args.next().filter(allowed).ok_or_else(usage)?;
    let writer = args.next().filter(allowed).ok_or_else(usage)?;
    if reader == writer || args.next().is_some() {
        return Err(usage());
    }
    ScriptProfile::Evidence.begin(out)?;
    writeln!(
        out,
        "set local search_path=pg_catalog;\nset local statement_timeout='10s';"
    )?;
    for login in [&reader, &writer] {
        reader_dao::write_login_checks(out, login)?;
    }
    require(
        out,
        Func::cust("pg_catalog.has_schema_privilege")
            .arg("authenticated")
            .arg("private")
            .arg("USAGE")
            .into(),
        "authenticated private USAGE",
    )?;
    for &(view, name, kind, privilege) in REQUIRED {
        require(
            out,
            column(view, name, kind, privilege),
            &format!("private.{view}.{name} {kind} {privilege}"),
        )?;
    }
    require(
        out,
        definition_contains(access::GATE, format!("'{reader}'::name")),
        "reader login in dashboard_reader",
    )?;
    require(
        out,
        definition_contains(access::GATE, format!("'{writer}'::name")),
        "command login in dashboard_reader",
    )?;
    require(
        out,
        definition_contains(CREATOR, format!("SESSION_USER = '{writer}'::name"))
            .and(definition_contains(CREATOR, format!("'{reader}'::name")).not()),
        "command login in course_room_creator",
    )?;
    // PostgreSQL's CMD_INSERT bit. A SELECT-only view may still have INSERT grants.
    require(
        out,
        Expr::from(
            Func::cust("pg_catalog.pg_relation_is_updatable")
                .arg(Expr::val("private.course_room_insert").cast_as("regclass"))
                .arg(false),
        )
        .bit_and(8)
        .eq(8),
        "course_room_insert must accept inserts",
    )?;
    writeln!(out, "{}", reader_dao::TX_COMMIT)
}

#[cfg(test)]
mod tests {
    fn script(args: &[&str]) -> (std::io::Result<()>, String) {
        let mut bytes = Vec::new();
        let args = std::iter::once("--check-cutover")
            .chain(args.iter().copied())
            .map(str::to_owned);
        let result = crate::emit(args, &mut bytes);
        (result, String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn bad_logins_emit_no_sql() {
        for args in [
            &[][..],
            &["reader"],
            &["reader", "reader"],
            &["reader", "pg_monitor"],
            &["reader", "bad'login"],
            &["authenticated", "writer"],
            &["reader", "writer", "extra"],
        ] {
            let (result, sql) = script(args);
            assert!(result.is_err() && sql.is_empty());
        }
    }

    #[test]
    fn cutover_verifies_effective_privileges_without_reading_private_rows() {
        let (result, sql) = script(&["portal_reader", "portal_command"]);
        result.unwrap();
        let mut opening = Vec::new();
        super::ScriptProfile::Evidence.begin(&mut opening).unwrap();
        assert!(sql.as_bytes().starts_with(&opening));
        assert!(sql.ends_with("commit;\n"));
        assert_eq!(sql.matches("pg_catalog.pg_has_role").count(), 2);
        assert_eq!(
            sql.matches("pg_catalog.has_column_privilege").count(),
            super::REQUIRED.len()
        );
        assert!(sql.contains("private.people_readiness.confirmed_after_invite bool SELECT"));
        assert!(sql.contains("private.staff_accounts_people.setup_pending bool SELECT"));
        assert!(sql.contains("private.people_readiness.version int4 SELECT"));
        assert!(sql.contains("private.people_readiness.revoked_at contracts SELECT"));
        assert!(sql.contains(r"SESSION_USER = \'portal_command\'::name"));
        assert!(sql.contains("NOT pg_catalog.strpos"));
        assert!(sql.contains("pg_catalog.pg_relation_is_updatable"));
        assert!(sql.contains("private.course_room_creator.lms_enabled bool SELECT"));
        assert!(sql.contains("private.course_room_insert.id uuid SELECT"));
        assert!(sql.contains("private.course_room_insert.owner_id uuid INSERT"));
        assert!(sql.contains("private.course_room_insert.job_id uuid INSERT"));
        assert!(!sql.contains("FROM \"private\""));
        assert!(!sql.contains("create or replace"));
    }
}

//! All mutation DAOs use the same login and privilege boundary. Only the
//! offline installer sees these descriptors. HTTP data never enters the DDL.
use std::io::{self, Write};

use sea_query::{
    BinOper, Expr, ExprTrait, Func, PostgresQueryBuilder, Query, QueryBuilder,
    extension::postgres::PgFunc,
};

// PostgreSQL gives changes inside savepoints a subtransaction ID.
// Only exclusive transaction locks owned by this backend qualify.
pub(super) fn current_change(row: &'static str) -> Expr {
    let locks = Query::select()
        .column("transactionid")
        .from(("pg_catalog", "pg_locks"))
        .and_where(Expr::col("locktype").eq("transactionid"))
        .and_where(Expr::col("mode").eq("ExclusiveLock"))
        .and_where(Expr::col("granted"))
        .and_where(Expr::col("pid").eq(Func::cust("pg_catalog.pg_backend_pid")))
        .take();
    let xmin = || Expr::col((row, "xmin"));
    xmin()
        .eq(Expr::from(Func::cust("pg_catalog.pg_current_xact_id")).cast_as("xid"))
        .or(xmin().in_subquery(locks))
}

pub(super) fn uid() -> Expr {
    Func::cust("auth.uid").into()
}

// SeaQuery 1.0 lacks a PostgreSQL variant for this null-safe comparison.
// Keep the operator fixed. Both operands are always builder expressions.
pub(super) fn distinct(left: Expr, right: Expr) -> Expr {
    left.binary(BinOper::Custom("IS DISTINCT FROM"), right)
}

pub(super) fn setting(name: &'static str) -> Expr {
    Func::cust("pg_catalog.current_setting")
        .arg(name)
        .arg(true)
        .into()
}

pub(super) fn path() -> Expr {
    setting("request.path")
}

// An unset or cleared session pin must match no rows. Cast only after
// normalizing the empty value so pooled connections can safely clear it.
pub(super) fn optional_setting(name: &'static str) -> Expr {
    Func::cust("NULLIF").arg(setting(name)).arg("").into()
}

pub(super) fn setting_uuid(name: &'static str) -> Expr {
    optional_setting(name).cast_as("uuid")
}

pub(super) fn setting_uuid_array(name: &'static str) -> Expr {
    optional_setting(name).cast_as("uuid[]")
}

pub(super) fn selected_uuid(column: Expr, name: &'static str) -> Expr {
    column.eq(PgFunc::any(setting_uuid_array(name)))
}

/// Preserve the single decision row contract, including NULL on missing input.
pub(super) fn allowed(relation: &'static str) -> Expr {
    scalar_field(relation, "allowed")
}

/// A missing row yields NULL. Multiple decision rows must raise an error.
pub(super) fn scalar_field(relation: &'static str, field: &'static str) -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(field)
                .from(("private", relation))
                .take()
                .into(),
        ),
    )
}

pub(super) fn member(column: &'static str, relation: &'static str, field: &'static str) -> Expr {
    Expr::col(column).in_subquery(
        Query::select()
            .column(field)
            .from(("private", relation))
            .take(),
    )
}

pub(super) fn filtered_member(
    column: &'static str,
    relation: &'static str,
    field: &'static str,
    filter: Expr,
) -> Expr {
    Expr::col(column).in_subquery(
        Query::select()
            .column(field)
            .from(("private", relation))
            .and_where(filter)
            .take(),
    )
}

// Only the row restriction varies. Relation, column and grant descriptors
// are fixed at compile time, including in the signed journal companions.
pub(super) type Definition<R = &'static str> =
    (&'static str, &'static str, &'static str, R, &'static str);

pub(super) struct Commands<'a, W> {
    out: &'a mut W,
    gate: String,
    login: Option<String>,
    names: std::collections::BTreeSet<String>,
}
impl<'a, W: Write> Commands<'a, W> {
    pub(super) fn new(out: &'a mut W, login: Option<&str>) -> Self {
        Self {
            out,
            gate: login.map_or_else(|| "false".into(), |s| format!("session_user='{s}'::name")),
            login: login.map(str::to_owned),
            names: Default::default(),
        }
    }
    pub(super) fn reserve(&mut self, name: &str) -> io::Result<()> {
        super::ordering::name(name)?;
        if !self.names.insert(name.into()) {
            return Err(super::ordering::duplicate(name));
        }
        Ok(())
    }
    fn writer_login(&self) -> Expr {
        self.login.as_ref().map_or_else(
            || Expr::val(false),
            |login| {
                Expr::custom_keyword("SESSION_USER").eq(Expr::val(login.clone()).cast_as("name"))
            },
        )
    }

    pub(super) fn guard(&mut self, name: &'static str, permission: Expr) -> io::Result<()> {
        self.reserve(name)?;
        let rows = Query::select()
            .expr_as(self.writer_login().and(permission), "allowed")
            .to_string(PostgresQueryBuilder);
        writeln!(
            self.out,
            "create or replace view private.{name} with (security_barrier=true) as
        {rows};
        revoke all on private.{name} from public,anon,service_role,authenticated;
        grant select on private.{name} to authenticated;"
        )
    }
    pub(super) fn install(
        &mut self,
        prefix: &str,
        permission: &str,
        definitions: &[Definition],
    ) -> io::Result<()> {
        for &definition in definitions {
            self.install_one(prefix, permission, definition)?;
        }
        Ok(())
    }

    /// Computed facts needed only by the mutation login, never a public read API.
    pub(super) fn install_writer_read(
        &mut self,
        name: &'static str,
        mut query: sea_query::SelectStatement,
    ) -> io::Result<()> {
        self.reserve(name)?;
        let rows = query
            .and_where(self.writer_login())
            .to_string(PostgresQueryBuilder);
        writeln!(
            self.out,
            "create or replace view private.{name} with (security_barrier=true) as
                {rows} with local check option;
                revoke all on private.{name} from public,anon,service_role,authenticated;"
        )?;
        if self.login.is_some() {
            writeln!(self.out, "grant select on private.{name} to authenticated;")?;
        }
        Ok(())
    }

    pub(super) fn install_built(
        &mut self,
        prefix: &'static str,
        permission: Expr,
        definitions: &[Definition<Expr>],
    ) -> io::Result<()> {
        let mut gate = String::new();
        PostgresQueryBuilder.prepare_expr(&permission, &mut gate);
        let mut row = String::new();
        for (suffix, fields, table, restriction, permissions) in definitions {
            row.clear();
            PostgresQueryBuilder.prepare_expr(restriction, &mut row);
            self.install_one(prefix, &gate, (suffix, fields, table, &row, permissions))?;
        }
        Ok(())
    }

    fn install_one(
        &mut self,
        prefix: &str,
        permission: &str,
        (suffix, fields, table, restriction, permissions): Definition<&str>,
    ) -> io::Result<()> {
        let name = format!("{prefix}{suffix}");
        self.reserve(&name)?;
        let gate = &self.gate;
        writeln!(
            self.out,
            "create or replace view private.{name} with (security_barrier=true) as
                select {fields} from {table}
                where {gate} and ({permission}) and ({restriction}) with local check option;
                revoke all on private.{name} from public,anon,service_role,authenticated;"
        )?;
        super::admin_activity::source(
            self.out,
            gate,
            permission,
            &name,
            (suffix, fields, table, restriction, permissions),
            self.login.is_some(),
        )?;
        super::writers::activity_view(
            self.out,
            gate,
            permission,
            &name,
            (suffix, fields, table, restriction, permissions),
            self.login.is_some(),
        )?;
        if self.login.is_some() {
            writeln!(
                self.out,
                "grant {permissions} on private.{name} to authenticated;"
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_decisions_gate_every_alternative_and_disable_without_login() {
        for (login, gate) in [
            (None, "FALSE"),
            (Some("writer"), "SESSION_USER = CAST('writer' AS name)"),
        ] {
            let mut out = Vec::new();
            let mut commands = Commands::new(&mut out, login);
            let decision = allowed("pricing_admin").or(allowed("company_admin"));
            commands.guard("test_writer", decision).unwrap();
            assert!(commands.reserve("test_writer").is_err());
            let rendered = String::from_utf8(out).unwrap();
            assert!(rendered.contains(&format!(
                r#"SELECT {gate} AND ((SELECT "allowed" FROM "private"."pricing_admin") OR (SELECT "allowed" FROM "private"."company_admin")) AS "allowed""#
            )), "{rendered}");
        }
    }

    #[test]
    fn built_commands_keep_the_login_gate_outside_both_disjunctions() {
        let definitions = [
            (
                "first",
                "id",
                "public.profiles",
                Expr::col("active").or(Expr::col("staff")),
                "select",
            ),
            (
                "second",
                "id",
                "public.profiles",
                Expr::col("active"),
                "select",
            ),
        ];
        for login in [None, Some("writer")] {
            let mut out = Vec::new();
            let mut commands = Commands::new(&mut out, login);
            let permission = Expr::col("manager").or(Expr::col("lecturer"));
            commands
                .install_built("sample_", permission, &definitions)
                .unwrap();
            assert!(commands.reserve("sample_first").is_err());
            let text = String::from_utf8(out).unwrap();
            let gate = if login.is_some() {
                "session_user='writer'::name"
            } else {
                "false"
            };
            for restriction in [r#""active" OR "staff""#, r#""active""#] {
                assert!(text.contains(&format!(
                    r#"where {gate} and ("manager" OR "lecturer") and ({restriction}) with local check option;"#
                )), "{text}");
            }
            assert_eq!(
                text.matches("grant select on").count(),
                if login.is_some() { 2 } else { 0 }
            );
        }
    }
}

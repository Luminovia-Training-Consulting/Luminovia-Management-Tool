//! Offline installation of reviewed chat triggers. Runtime input never
//! supplies trigger identifiers, events or function names.
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, QueryBuilder};
use std::io::{self, Write};

pub(super) struct ChatTrigger {
    pub table: &'static str,
    pub name: &'static str,
    pub event: &'static str,
    pub func: &'static str,
    pub marker: &'static str,
}

impl ChatTrigger {
    // The stock transition is compared to PostgreSQL's deparsed text only.
    fn verify(&self, login: &str) -> String {
        let Self {
            table,
            name,
            event,
            func,
            marker,
        } = *self;
        let shape = format!("CREATE TRIGGER {name} {event} ON {table} FOR EACH ROW");
        let stock = if name == "chat_archive_soft_deleted" {
            " WHEN (((new.deleted_at IS NOT NULL) AND (old.deleted_at IS NULL)))"
        } else {
            ""
        };
        let definition =
            || Expr::from(Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col("oid")));
        let original = definition().eq(format!("{shape}{stock} EXECUTE FUNCTION private.{func}()"));
        let installed = Expr::from(
            Func::cust("pg_catalog.obj_description")
                .arg(Expr::col("oid"))
                .arg("pg_trigger"),
        )
        .eq(marker)
        .and(Expr::from(
            Func::cust("pg_catalog.starts_with")
                .arg(definition())
                .arg(format!("{shape} WHEN ")),
        ));
        let trigger = Query::select()
            .expr(Expr::val(1))
            .from(("pg_catalog", "pg_trigger"))
            .and_where(Expr::col("tgrelid").eq(Expr::val(table).cast_as("regclass")))
            .and_where(Expr::col("tgname").eq(name))
            .and_where(Expr::col("tgisinternal").not())
            .and_where(Expr::col("tgenabled").eq("O"))
            .and_where(
                Expr::col("tgfoid")
                    .eq(Func::cust("pg_catalog.to_regprocedure").arg(format!("private.{func}()"))),
            )
            .and_where(original.or(installed))
            .take();
        let role: Expr = Expr::case(Expr::exists(trigger), login.to_owned())
            .finally("")
            .into();
        Query::select()
            .expr(role.cast_as("regrole"))
            .to_string(PostgresQueryBuilder)
    }

    pub fn install(&self, out: &mut impl Write, login: &str, guard: &Expr) -> io::Result<()> {
        let Self {
            table,
            name,
            event,
            func,
            marker,
        } = *self;
        let check = self.verify(login);
        let mut predicate = String::new();
        PostgresQueryBuilder.prepare_expr(guard, &mut predicate);
        writeln!(
            out,
            "{check};
create or replace trigger {name} {event} on {table} for each row
 when ({predicate})
 execute function private.{func}();
comment on trigger {name} on {table} is '{marker}';"
        )
    }
}

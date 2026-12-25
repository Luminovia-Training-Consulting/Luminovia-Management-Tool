//! SeaQuery trigger probe checks and DDL emitters for `native_zones`.
use crate::trigger_catalogue::signature_hash;
use crate::trigger_verification::role_check;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, extension::postgres::PgExpr};
use std::io::{self, Write};

const VALIDATOR: &str = "2dbb0a35fc7c2bfd27d048f018090771388d5a4ba720194a82631677d4fb53cf";

/// Verify and replace the `validate_time_zone` trigger guard on `public.{table}`.
pub(super) fn write_zone_trigger(
    out: &mut impl Write,
    login: &str,
    table: &str,
    hashes: &str,
) -> io::Result<()> {
    let relation = format!("public.{table}");
    let name = format!("{table}_time_zone");
    let shape = format!(
        "CREATE TRIGGER {name} BEFORE INSERT OR UPDATE OF time_zone ON {relation} FOR EACH ROW"
    );
    let call = "EXECUTE FUNCTION private.validate_time_zone()";
    let trigger_def = Func::cust("pg_catalog.pg_get_triggerdef").arg(Expr::col(("t", "oid")));
    let seal_expr = Expr::val(format!("Luminovia Rust zone {login} v1 "))
        .concatenate(signature_hash(trigger_def.clone().into()));
    let fn_def = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
    let comment = Func::cust("pg_catalog.obj_description")
        .arg(Expr::col(("t", "oid")))
        .arg("pg_trigger");
    let check = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(relation.clone()).cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq(&name))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(
            Expr::col(("t", "tgfoid"))
                .eq(Func::cust("pg_catalog.to_regprocedure").arg("private.validate_time_zone()")),
        )
        .and_where(signature_hash(fn_def.into()).eq(VALIDATOR))
        .and_where(
            Expr::from(trigger_def.clone())
                .eq(format!("{shape} {call}"))
                .or(Expr::from(
                    Func::cust("pg_catalog.starts_with")
                        .arg(trigger_def)
                        .arg(format!("{shape} WHEN ")),
                )
                .and(Expr::from(comment).eq(seal_expr.clone()))),
        )
        .take();
    let verification = role_check(login, Expr::exists(check));
    let seal_comment = Query::select()
        .expr(
            Func::cust("pg_catalog.format")
                .arg(format!("comment on trigger {name} on {relation} is %L"))
                .arg(seal_expr),
        )
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val(relation.clone()).cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq(&name))
        .to_string(PostgresQueryBuilder);
    // Trigger DDL and psql `\gexec` meta-command cannot be expressed via sea-query.
    writeln!(
        out,
        r#"{verification};
create or replace trigger {name} before insert or update of time_zone on {relation} for each row
 when ((session_user='{login}'::name and current_user='authenticated'::name
 and pg_trigger_depth()=0 and current_setting('request.method',true)='POST' and auth.uid() is not null
 and (new.time_zone collate "C"='Europe/Berlin' or new.time_zone collate "C"=current_setting('luminovia.validated_zone',true))
 and encode(sha256(convert_to(current_query(),'UTF8')),'hex') in ({hashes})) is not true)
 {call};
{seal_comment}
 \gexec"#
    )
}

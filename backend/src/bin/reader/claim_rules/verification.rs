//! Preflight checks for claim trigger installation and its versioned seals.
use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};

pub(super) use crate::trigger_catalogue::signature_hash;

fn role_check(login: &str, check: Expr) -> String {
    // The empty regrole cast aborts the installer transaction on false or NULL.
    let role: Expr = Expr::case(check, login.to_owned()).finally("").into();
    Query::select()
        .expr(role.cast_as("regrole"))
        .to_string(PostgresQueryBuilder)
}

pub(super) fn function(login: &str, signature: &str, hash: &str) -> String {
    let source = Func::cust("pg_catalog.pg_get_functiondef")
        .arg(Expr::val(format!("private.{signature}")).cast_as("regprocedure"));
    role_check(login, signature_hash(source.into()).eq(hash))
}

fn trigger_definition() -> Expr {
    Func::cust("pg_catalog.pg_get_triggerdef")
        .arg(Expr::col(("t", "oid")))
        .into()
}

fn trigger_comment() -> Expr {
    Func::cust("pg_catalog.obj_description")
        .arg(Expr::col(("t", "oid")))
        .arg("pg_trigger")
        .into()
}

fn v2_seal(login: &str, name: &str) -> Expr {
    Expr::val(format!("Luminovia Rust {name} {login} v2 "))
        .concatenate(signature_hash(trigger_definition()))
}

fn trigger_row(name: &str) -> SelectStatement {
    Query::select()
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(
            Expr::col(("t", "tgrelid")).eq(Expr::val("public.job_claims").cast_as("regclass")),
        )
        .and_where(Expr::col(("t", "tgname")).eq(name))
        .take()
}

pub(super) fn trigger(login: &str, name: &str, event: &str, func: &str, legacy: bool) -> String {
    // These are reference strings for PostgreSQL's deparser. The query
    // compares them as values and never executes them as statements.
    let shape = format!("CREATE TRIGGER {name} {event} ON public.job_claims FOR EACH ROW");
    let call = format!("EXECUTE FUNCTION private.{func}()");
    let mut accepted = trigger_definition().eq(format!("{shape} {call}"));
    if legacy {
        let v1 = format!(
            "{shape} WHEN (((SESSION_USER <> '{login}'::name) OR (current_setting('luminovia.claim_ledger'::text, true) IS DISTINCT FROM 'rust-v1'::text))) {call}"
        );
        accepted = accepted.or(trigger_comment()
            .eq("Luminovia Rust allocation v1")
            .and(trigger_definition().eq(v1)));
    }
    let has_shape: Expr = Func::cust("pg_catalog.starts_with")
        .arg(trigger_definition())
        .arg(format!("{shape} WHEN "))
        .into();
    accepted = accepted.or(has_shape.and(trigger_comment().eq(v2_seal(login, name))));
    let check = trigger_row(name)
        .expr(Expr::val(1))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(
            Expr::col(("t", "tgfoid"))
                .eq(Expr::val(format!("private.{func}()")).cast_as("regprocedure")),
        )
        .and_where(accepted)
        .take();
    role_check(login, Expr::exists(check))
}

pub(super) fn comment(login: &str, name: &str) -> String {
    trigger_row(name)
        .expr(
            Func::cust("pg_catalog.format")
                .arg("comment on trigger %I on public.job_claims is %L")
                .arg(name)
                .arg(v2_seal(login, name)),
        )
        .to_string(PostgresQueryBuilder)
}

#[cfg(test)]
mod tests {
    use super::{comment, function, trigger};

    #[test]
    fn preflights_fail_closed_and_legacy_seals_are_opt_in() {
        let login = "claim_fixture";
        let hash = "a".repeat(64);
        let check = function(login, "check_claim_capacity()", &hash);
        for term in [
            "pg_catalog.pg_get_functiondef",
            "pg_catalog.sha256",
            "regprocedure",
            &hash,
            "ELSE ''",
            "regrole",
        ] {
            assert!(check.contains(term), "{check}");
        }
        let plain = trigger(
            login,
            "claim_guard",
            "BEFORE INSERT",
            "check_claim_capacity",
            false,
        );
        let legacy = trigger(
            login,
            "claim_guard",
            "BEFORE INSERT",
            "check_claim_capacity",
            true,
        );
        assert!(legacy.contains("rust-v1") && legacy.contains("Luminovia Rust allocation v1"));
        assert!(!plain.contains("rust-v1"));
        for sql in [plain, legacy] {
            for term in [
                "tgfoid",
                "tgisinternal",
                "tgenabled",
                "public.job_claims",
                "pg_catalog.starts_with",
                "Luminovia Rust claim_guard claim_fixture v2 ",
                "ELSE ''",
                "regrole",
            ] {
                assert!(sql.contains(term), "{sql}");
            }
            assert!(!sql.ends_with(';'));
        }
    }

    #[test]
    fn comment_renders_a_quoted_identifier_and_a_shared_seal() {
        let sql = comment("claim_fixture", "claim_guard");
        assert!(sql.contains("comment on trigger %I on public.job_claims is %L"));
        assert!(sql.contains("Luminovia Rust claim_guard claim_fixture v2 "));
        assert!(sql.contains("pg_catalog.pg_get_triggerdef"));
        assert!(!sql.contains("\\gexec"));
    }
}

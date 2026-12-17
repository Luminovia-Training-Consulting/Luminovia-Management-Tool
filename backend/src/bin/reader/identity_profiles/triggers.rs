use crate::trigger_verification::{role_check, verified_probe};
use sea_query::{Expr, ExprTrait, Func, Query};

pub(super) fn stock(login: &str) -> String {
    let function = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
    let exact = "CREATE TRIGGER profiles_assign_luminovia_user_id BEFORE INSERT OR UPDATE OF luminovia_user_id ON public.profiles FOR EACH ROW EXECUTE FUNCTION private.assign_luminovia_user_id()";
    let installed = Query::select()
        .expr(Expr::val(1))
        .from_as(("pg_catalog", "pg_trigger"), "t")
        .and_where(Expr::col(("t", "tgrelid")).eq(Expr::val("public.profiles").cast_as("regclass")))
        .and_where(Expr::col(("t", "tgname")).eq("profiles_assign_luminovia_user_id"))
        .and_where(Expr::col(("t", "tgisinternal")).not())
        .and_where(Expr::col(("t", "tgenabled")).eq("O"))
        .and_where(
            Expr::col(("t", "tgfoid"))
                .eq(Expr::val("private.assign_luminovia_user_id()").cast_as("regprocedure")),
        )
        .and_where(
            crate::trigger_catalogue::signature_hash(function.into())
                .eq("f5667a1509fc93cb3312dd2190741e11aabe2ca59a135b3fc5c31dd48c7a0cf9"),
        )
        .and_where(crate::trigger_verification::trigger_definition().eq(exact))
        .take();
    role_check(login, Expr::exists(installed))
}

pub(super) fn transition(
    login: &str,
    name: &str,
    digest: &str,
    probe: &'static str,
    legacy: &'static str,
) -> String {
    let original = format!(
        "CREATE TRIGGER {name} AFTER INSERT ON public.profiles FOR EACH ROW EXECUTE FUNCTION private.{name}()"
    );
    let mut probes = verified_probe("public.profiles", name, name, &original, [probe, legacy]);
    let body = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("t", "tgfoid")));
    probes.and_where(crate::trigger_catalogue::signature_hash(body.into()).eq(digest));
    role_check(login, Expr::exists(probes))
}

//! Refuse unknown LMS hooks before replacing a guard. PostgreSQL
//! canonicalizes trigger definitions, so compare against probes on the same table.
use crate::{trigger_catalogue::signature_hash, trigger_verification::role_check};
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin};

pub(crate) struct LearningHook<'a> {
    pub table: &'static str,
    pub name: &'static str,
    pub routine: &'static str,
    pub definition: &'static str,
    pub privileged: bool,
    pub original: &'a str,
}
impl LearningHook<'_> {
    pub(crate) fn verify<const N: usize>(&self, login: &str, probes: [&'static str; N]) -> String {
        let Self {
            table,
            name,
            routine,
            definition: digest,
            privileged,
            original,
        } = *self;
        let source = Func::cust("pg_catalog.pg_get_functiondef").arg(Expr::col(("p", "oid")));
        let config = Expr::val(r#"{"search_path=\"\""}"#).cast_as("text[]");
        let check =
            crate::trigger_verification::verified_probe(table, name, routine, original, probes)
                .join_as(
                    InnerJoin,
                    ("pg_catalog", "pg_proc"),
                    "p",
                    Expr::col(("p", "oid")).equals(("t", "tgfoid")),
                )
                .join_as(
                    InnerJoin,
                    ("pg_catalog", "pg_language"),
                    "l",
                    Expr::col(("l", "oid")).equals(("p", "prolang")),
                )
                .and_where(Expr::col(("l", "lanname")).eq("plpgsql"))
                .and_where(Expr::col(("p", "prokind")).eq("f"))
                .and_where(Expr::col(("p", "provolatile")).eq("v"))
                .and_where(Expr::col(("p", "proparallel")).eq("u"))
                .and_where(Expr::col(("p", "proretset")).not())
                .and_where(Expr::col(("p", "proisstrict")).not())
                .and_where(
                    Expr::col(("p", "prorettype")).eq(Expr::val("trigger").cast_as("regtype")),
                )
                .and_where(Expr::col(("p", "prosecdef")).eq(privileged))
                .and_where(Expr::col(("p", "proconfig")).eq(config))
                .and_where(signature_hash(source.into()).eq(digest))
                .take();
        role_check(login, Expr::exists(check))
    }
}

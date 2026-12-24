//! `sea-query` builders for the static legacy schedule cutover bootstrap script
//! executed via `docker exec -i supabase_db_<id> psql`.
//!
//! Ported from `legacySchedules` in `scripts/runtime-supervisor.mjs`.

use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement,
    UnionType, WithClause,
};

fn advisory_lock_sql(name: &str) -> String {
    let tag = format!("luminovia:{name}-cutover");
    Query::select()
        .expr(
            Func::cust("pg_advisory_xact_lock").arg(Func::cust("hashtextextended").arg(tag).arg(0)),
        )
        .to_string(PostgresQueryBuilder)
}

fn managed_check_sql(schema: &str) -> String {
    Query::select()
        .expr_as(
            Expr::from(Func::cust("to_regnamespace").arg(schema)).is_not_null(),
            "managed",
        )
        .to_string(PostgresQueryBuilder)
}

fn expected_slots_cte(slots: &[&str]) -> CommonTableExpression {
    let mut iter = slots.iter();
    let first = iter.next().copied().unwrap_or("");
    let mut union_q = Query::select().expr_as(Expr::val(first), "slot").take();
    for &slot in iter {
        let next = Query::select().expr_as(Expr::val(slot), "slot").take();
        union_q.union(UnionType::All, next);
    }
    let mut cte = CommonTableExpression::new()
        .table_name("expected")
        .query(union_q)
        .to_owned();
    cte.columns(["slot"]);
    cte
}

fn legacy_check_sql(schema: &'static str, key: &'static str, slots: &[&str]) -> String {
    let enabled_exists = Expr::exists(
        Query::select()
            .expr(1)
            .from((schema, "schedule"))
            .and_where(Expr::col("enabled"))
            .take(),
    );
    let superuser_exists = Expr::exists(
        Query::select()
            .expr(1)
            .from("pg_roles")
            .and_where(Expr::col("rolname").eq(Expr::custom_keyword("CURRENT_USER")))
            .and_where(Expr::col("rolsuper"))
            .take(),
    );
    let extra_slot = Expr::exists(
        Query::select()
            .expr(1)
            .from_as((schema, "schedule"), "s")
            .and_where(Expr::not_exists(
                Query::select()
                    .expr(1)
                    .from_as("expected", "e")
                    .and_where(Expr::col(("s", key)).equals(("e", "slot")))
                    .take(),
            ))
            .take(),
    );
    let missing_slot = Expr::exists(
        Query::select()
            .expr(1)
            .from_as("expected", "e")
            .and_where(Expr::not_exists(
                Query::select()
                    .expr(1)
                    .from_as((schema, "schedule"), "s")
                    .and_where(Expr::col(("s", key)).equals(("e", "slot")))
                    .take(),
            ))
            .take(),
    );

    let select: SelectStatement = Query::select()
        .expr_as(Expr::not(enabled_exists), "legacy")
        .and_where(superuser_exists)
        .and_where(Expr::not(extra_slot))
        .and_where(Expr::not(missing_slot))
        .with_cte(WithClause::new().cte(expected_slots_cte(slots)).to_owned())
        .take();
    select.to_string(PostgresQueryBuilder)
}

fn native_owner_check_sql(schema: &'static str) -> String {
    Query::select()
        .expr_as(Expr::val(true), "native_owner")
        .and_where(Expr::not_exists(
            Query::select()
                .expr(1)
                .from((schema, "schedule"))
                .and_where(Expr::col("enabled").not())
                .take(),
        ))
        .and_where(Expr::not_exists(
            Query::select().expr(1).from((schema, "legacy")).take(),
        ))
        .to_string(PostgresQueryBuilder)
}

fn ensure_call_sql(qualified_fn: &'static str) -> String {
    Query::select()
        .expr(Func::cust(qualified_fn))
        .to_string(PostgresQueryBuilder)
}

fn render_plan(
    name: &str,
    schema: &'static str,
    key: &'static str,
    slots: &[&str],
    calls: &[&'static str],
) -> String {
    let lock = advisory_lock_sql(name);
    let managed = managed_check_sql(schema);
    let legacy_check = legacy_check_sql(schema, key, slots);
    let native_owner = native_owner_check_sql(schema);
    let call_lines: String = calls
        .iter()
        .map(|f| format!("{};\n", ensure_call_sql(f)))
        .collect();

    format!(
        "\nbegin;\nset local search_path=pg_catalog;\n{lock};\n\\set legacy on\n{managed} \\gset\n\\if :managed\n  {legacy_check} \\gset\n  \\if :legacy\n  \\else\n    {native_owner} \\gset\n  \\endif\n\\endif\n\\if :legacy\n{call_lines}\\endif\ncommit;\n"
    )
}

/// Renders the two static, legacy-only schedule bootstrap plans executed via `psql`.
pub fn legacy_schedules_script() -> String {
    let publication = render_plan(
        "publication",
        "portal_publication",
        "family",
        &["course", "job"],
        &[
            "private.ensure_course_curriculum_schedule",
            "private.ensure_job_publication_schedule",
        ],
    );
    let retention = render_plan(
        "retention",
        "maintenance",
        "job",
        &[
            "administration-activity",
            "chat",
            "login-attempt",
            "company-course-webhook",
        ],
        &[
            "private.ensure_administration_activity_schedule",
            "private.ensure_chat_retention_schedule",
            "private.ensure_login_attempt_retention_schedule",
            "private.ensure_company_course_webhook_retention_schedule",
        ],
    );
    format!("{publication}{retention}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_schedules_script_covers_both_ownership_families_via_sea_query() {
        let sql = legacy_schedules_script();
        assert!(sql.contains("luminovia:publication-cutover"));
        assert!(sql.contains("luminovia:retention-cutover"));
        assert!(sql.contains(r#"to_regnamespace('portal_publication') IS NOT NULL AS "managed""#));
        assert!(sql.contains(r#"to_regnamespace('maintenance') IS NOT NULL AS "managed""#));
        assert!(sql.contains("private.ensure_course_curriculum_schedule()"));
        assert!(sql.contains("private.ensure_job_publication_schedule()"));
        assert!(sql.contains("private.ensure_administration_activity_schedule()"));
        assert!(sql.contains("private.ensure_chat_retention_schedule()"));
        assert!(sql.contains("private.ensure_login_attempt_retention_schedule()"));
        assert!(sql.contains("private.ensure_company_course_webhook_retention_schedule()"));
        assert!(sql.contains("CURRENT_USER"));
        assert!(sql.contains(r#"FROM "portal_publication"."legacy""#));
        assert!(sql.contains(r#"FROM "maintenance"."legacy""#));
    }
}

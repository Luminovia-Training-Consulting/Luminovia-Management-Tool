use super::Projection;

mod commission {
    use crate::commands::{Commands, allowed, uid};
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let editable_job = |relation: &'static str, field: &'static str| {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "pricing_editable"), "e")
                    .and_where(Expr::col(("e", "id")).equals((relation, field)))
                    .take(),
            )
        };
        let offer_editable = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "pricing_editable"), "e")
                .and_where(Expr::col(("e", "id")).equals(("job_commission_offers", "job_id")))
                .and_where(
                    Expr::col(("e", "gross")).or(Expr::col(("e", "organisation_id"))
                        .equals(("job_commission_offers", "organisation_id"))
                        .and(
                            Expr::col("platform_percent_override")
                                .is_not_null()
                                .or(Expr::col("platform_share_per_teaching_day").is_not_null())
                                .or(Expr::col("platform_share_fixed_total").is_not_null()),
                        )),
                )
                .take(),
        );
        c.install_built(
        "",
        allowed("commission_writer"),
        &[
            ("commission_job", "id,terms_version,amount,total_amount,capacity", "public.jobs", editable_job("jobs", "id"), "select,update(capacity,terms_version,amount,total_amount)"),
            ("commission_quote", "job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,platform_share_per_teaching_day,platform_share_fixed_total,updated_at", "private.job_commission_offers", offer_editable, "select,insert,update(organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,platform_share_per_teaching_day,platform_share_fixed_total,updated_at)"),
            ("commission_audit", "actor_id,action,resource_id,details", "public.audit_events", Expr::col("actor_id").eq(uid()).and(Expr::col("action").eq("job.commission_configured")).and(editable_job("audit_events", "resource_id")), "insert(actor_id,action,resource_id,details)"),
        ],
    )?;
        Ok(())
    }
}
mod identity {
    //! Personal ledger, pricing capability, and eligible teacher facts.
    use crate::{
        commands::{allowed, uid},
        reader_scope::grant,
    };
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    pub(super) fn pricing_personal() -> SelectStatement {
        Query::select()
            .columns([
                ("c", "id"),
                ("l", "currency"),
                ("l", "lecturer_net_total_amount"),
                ("l", "training_snapshot"),
            ])
            .from_as(("private", "claim_revenue_ledger"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id")).equals(("l", "claim_id")),
            )
            .and_where(
                Expr::col(("c", "lecturer_id")).eq(scalar(Query::select().expr(uid()).take())),
            )
            .and_where(scalar(
                Query::select()
                    .column("operational")
                    .from(("private", "reader_identity"))
                    .take(),
            ))
            .and_where(Expr::col(("l", "training_snapshot")).is_not_null())
            .take()
    }

    pub(super) fn pricing_admin() -> SelectStatement {
        Query::select()
            .expr_as(grant("finance.gross.read"), "allowed")
            .take()
    }

    pub(super) fn pricing_capabilities() -> SelectStatement {
        let configured = exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "compensation_policy"))
                .take(),
        );
        let member = exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "dashboard_memberships"))
                .take(),
        );
        let price_own = Expr::col(("i", "edition"))
            .eq("internal")
            .and(grant("jobs.manage"))
            .and(grant("courses.manage"))
            .and(grant("courses.pricing.manage"));
        Query::select()
            .column(("i", "edition"))
            .expr_as(Expr::col(("a", "allowed")), "gross")
            .expr_as(configured, "configured")
            .expr_as(member, "member")
            .expr_as(grant("users.roles.manage"), "roles")
            .expr_as(grant("organisations.manage"), "organisations")
            .expr_as(price_own, "price_own")
            .from_as(("private", "installation_identity"), "i")
            .join_as(
                JoinType::CrossJoin,
                ("private", "pricing_admin"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("i", "singleton")))
            .take()
    }

    pub(super) fn pricing_teachers() -> SelectStatement {
        let senior = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).eq("senior_lecturer"))
                .take(),
        );
        let lecturer = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                .take(),
        );
        Query::select()
            .column(("p", "id"))
            .expr_as(senior, "senior")
            .columns([
                ("c", "mode"),
                ("c", "percent"),
                ("c", "daily_rate"),
                ("c", "currency"),
                ("c", "version"),
            ])
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::LeftJoin,
                ("private", "lecturer_compensation"),
                "c",
                Expr::col(("c", "user_id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("p", "active")))
            .and_where(lecturer)
            .and_where(allowed("pricing_admin"))
            .take()
    }

    fn scalar(query: SelectStatement) -> Expr {
        Expr::SubQuery(None, Box::new(query.into()))
    }
}
#[path = "pricing/jobs.rs"]
mod jobs;
mod visibility {
    //! Pricing facts and write eligibility projections.
    use crate::commands::{allowed, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn pricing_policy() -> SelectStatement {
        Query::select()
            .columns(["version", "regular_percent", "senior_percent"])
            .from(("private", "compensation_policy"))
            .and_where(Expr::col("singleton"))
            .and_where(allowed("pricing_admin"))
            .take()
    }
    pub(super) fn pricing_visible_policy() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "rate_unit"),
                ("j", "time_zone"),
                ("j", "company_internal"),
                ("o", "gross_amount"),
                ("o", "gross_total_amount"),
                ("o", "platform_percent_override"),
                ("o", "platform_share_fixed_total"),
                ("o", "platform_share_per_teaching_day"),
                ("o", "pricing_mode"),
                ("o", "policy_version"),
                ("o", "regular_percent"),
                ("o", "senior_percent"),
            ])
            .column(("a", "gross"))
            .column(("o", "currency"))
            .column(("o", "platform_total_amount"))
            .column(("o", "platform_percent"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::CrossJoin,
                ("private", "pricing_capabilities"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("j", "id")).equals(("o", "job_id")),
            )
            .and_where(
                Expr::col(("a", "gross")).or(Expr::col(("a", "price_own"))
                    .and(Expr::col(("j", "created_by")).eq(uid()))
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("public", "course_runs"), "r")
                            .and_where(Expr::col(("r", "id")).equals(("j", "course_run_id")))
                            .and_where(Expr::col(("r", "organisation_id")).is_not_null())
                            .take(),
                    ))
                    .and(
                        Expr::col(("o", "job_id"))
                            .is_null()
                            .or(Expr::col(("o", "platform_percent_override")).is_not_null())
                            .or(Expr::col(("o", "platform_share_fixed_total")).is_not_null())
                            .or(Expr::col(("o", "platform_share_per_teaching_day")).is_not_null()),
                    )),
            )
            .take()
    }
    pub(super) fn pricing_policy_slots() -> SelectStatement {
        Query::select()
            .columns([("s", "job_id"), ("s", "starts_at"), ("s", "ends_at")])
            .from_as(("public", "job_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "pricing_visible_policy"),
                "p",
                Expr::col(("p", "id")).equals(("s", "job_id")),
            )
            .take()
    }
    pub(super) fn pricing_editable() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "currency"),
                ("r", "organisation_id"),
                ("p", "version"),
                ("a", "edition"),
                ("v", "gross"),
            ])
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("j", "course_run_id")).equals(("r", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "pricing_visible_policy"),
                "v",
                Expr::col(("v", "id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "pricing_capabilities"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "compensation_policy"),
                "p",
                Expr::col(("p", "singleton")),
            )
            .and_where(Expr::col(("j", "status")).is_in(["draft", "published"]))
            .and_where(Expr::col(("j", "company_internal")).not())
            .and_where(Expr::col(("r", "organisation_id")).is_not_null())
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "training_block_imports"), "b")
                        .and_where(Expr::col(("b", "job_id")).equals(("j", "id")))
                        .take(),
                )
                .not(),
            )
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "job_claims"), "c")
                        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
                        .take(),
                )
                .not(),
            )
            .take()
    }
}
mod writes {
    use crate::commands::{Commands, allowed, member, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn unclaimed() -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "job_claims"), "c")
                .and_where(Expr::col(("c", "job_id")).equals(("jobs", "id")))
                .take(),
        )
        .not()
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let no_import = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "training_block_imports"), "b")
                .and_where(Expr::col(("b", "job_id")).equals(("jobs", "id")))
                .take(),
        )
        .not();
        let role_split = || Expr::col("pricing_mode").eq("role_split");
        let revenue = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "pricing_internal"), "j")
                .and_where(Expr::col(("j", "id")).equals(("internal_course_revenue", "job_id")))
                .and_where(Expr::col(("j", "company_internal")))
                .and_where(Expr::col(("j", "confirmed")))
                .take(),
        );
        c.install_built("", allowed("pricing_writer"), &[
        ("price_defaults", "singleton,regular_percent,senior_percent,version,updated_by,updated_at", "private.compensation_policy", Expr::col("singleton"), "select,insert,update(regular_percent,senior_percent,version,updated_by,updated_at)"),
        ("price_unclaimed_jobs", "id,terms_version,capacity", "public.jobs", unclaimed().and(no_import), "select,update(capacity,terms_version)"),
        ("price_unclaimed_offers", "job_id,policy_version,gross_amount,gross_total_amount,regular_percent,senior_percent,platform_percent,lecturer_net_amount,lecturer_net_total_amount,platform_total_amount", "private.job_commission_offers",
            role_split().and(Expr::col("platform_share_fixed_total").is_null())
                .and(Expr::col("platform_share_per_teaching_day").is_null())
                .and(Expr::col("platform_percent_override").is_null())
                .and(member("job_id", "price_unclaimed_jobs", "id")),
            "select,update(policy_version,regular_percent,senior_percent,platform_percent,lecturer_net_amount,lecturer_net_total_amount,platform_total_amount)"),
        ("price_job", "id,terms_version,capacity", "public.jobs", Expr::col("status").is_in(["draft", "published"]).and(unclaimed()), "select,update(capacity,terms_version)"),
        ("price_offer", "job_id,training_components,updated_at", "private.job_commission_offers", role_split().and(member("job_id", "price_job", "id")), "select,update(training_components,updated_at)"),
        ("price_preset", "id,organisation_id,name,currency,revision,base_rate,rate_unit,configuration,updated_at,archived_at", "private.training_commercial_presets",
            member("organisation_id", "pricing_clients", "id"),
            "select,insert(organisation_id,name,currency,base_rate,rate_unit,configuration),update(name,currency,base_rate,rate_unit,configuration,revision,archived_at,updated_at)"),
        ("price_revenue", "job_id,amount,calculation,updated_at", "private.internal_course_revenue", revenue, "select,insert(job_id,amount,calculation,updated_at),update(amount,calculation,updated_at)"),
        ("price_teacher", "user_id,mode,percent,daily_rate,currency,version,updated_by,updated_at", "private.lecturer_compensation", member("user_id", "pricing_teachers", "id"), "select,insert(user_id,mode,percent,daily_rate,currency,version,updated_by),update(mode,percent,daily_rate,currency,version,updated_by,updated_at)"),
        ("price_audit", "actor_id,action,resource_id,details", "public.audit_events", Expr::col("actor_id").eq(uid()).and(Expr::col("action").is_in([
            "compensation.policy_changed", "lecturer.compensation_changed", "finance.internal_course_price_saved",
            "job.commercial_components_saved", "organisation.commercial_preset_saved", "organisation.commercial_preset_archived",
        ])), "insert(actor_id,action,resource_id,details)"),
    ])
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("pricing_personal", identity::pricing_personal()),
    built_view!("pricing_admin", identity::pricing_admin()),
    built_view!("pricing_capabilities", identity::pricing_capabilities()),
    built_view!("pricing_policy", visibility::pricing_policy()),
    built_view!("pricing_teachers", identity::pricing_teachers()),
    built_view!(
        "pricing_visible_policy",
        visibility::pricing_visible_policy()
    ),
    built_view!("pricing_policy_slots", visibility::pricing_policy_slots()),
    built_view!("pricing_editable", visibility::pricing_editable()),
    built_view!("pricing_internal", jobs::pricing_internal()),
    built_view!("pricing_jobs", jobs::pricing_jobs()),
    built_view!("pricing_slots", jobs::pricing_slots()),
    built_view!("pricing_accepted", jobs::pricing_accepted()),
    built_view!("pricing_clients", jobs::pricing_clients()),
    built_view!("pricing_presets", jobs::pricing_presets()),
];

// Every updatable view is bound to the separate command login. Even an
// authenticated staff member through PostgREST cannot use that connection.
// Reinstallation without a writer disables existing grants and the guard.
pub(super) fn commands(
    access: &mut super::commands::Commands<'_, impl std::io::Write>,
) -> std::io::Result<()> {
    use sea_query::{Expr, ExprTrait, Query};
    access.guard("pricing_writer", super::commands::allowed("pricing_admin"))?;
    let capability = Query::select()
        .expr(Expr::val(1))
        .from(("private", "pricing_capabilities"))
        .and_where(Expr::col("gross").or(Expr::col("price_own")))
        .take();
    access.guard("commission_writer", Expr::exists(capability))?;
    commission::commands(access)?;
    writes::commands(access)
}
#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn pricing_keeps_nullable_policy_and_claim_boundaries() {
        let internal = jobs::pricing_internal().to_string(PostgresQueryBuilder);
        assert!(internal.contains(r#"OFFSET 1) AS "multiple_claims""#));
        assert!(internal.contains(r#""c"."status" = 'confirmed'"#));
        let editable = visibility::pricing_editable().to_string(PostgresQueryBuilder);
        assert!(editable.contains(r#"LEFT JOIN "private"."compensation_policy""#));
        assert!(editable.contains(r#""r"."organisation_id" IS NOT NULL"#));
        for relation in ["job_claims", "training_block_imports"] {
            assert!(editable.contains(relation));
        }
    }

    #[test]
    fn pricing_write_keeps_claim_and_organisation_guards() {
        let mut output = Vec::new();
        commands(&mut super::super::commands::Commands::new(
            &mut output,
            Some("pricing_fixture"),
        ))
        .unwrap();
        let sql = String::from_utf8(output).unwrap();
        let quote = projection(&sql, "commission_quote");
        assert!(
            quote.contains(r#""e"."organisation_id" = "job_commission_offers"."organisation_id""#)
        );
        assert!(quote.contains(r#""platform_share_per_teaching_day" IS NOT NULL"#));
        let revenue = projection(&sql, "price_revenue");
        assert!(revenue.contains(r#""j"."company_internal" AND "j"."confirmed""#));
        let jobs = projection(&sql, "price_unclaimed_jobs");
        assert!(jobs.contains("job_claims"));
        assert!(jobs.contains("training_block_imports"));
    }

    fn projection<'a>(sql: &'a str, name: &str) -> &'a str {
        sql.split_once(&format!("create or replace view private.{name} "))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0
    }
}

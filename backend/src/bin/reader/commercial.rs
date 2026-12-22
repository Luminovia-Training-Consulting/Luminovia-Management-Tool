use super::{Projection, commands::Commands};

mod companies {
    //! Company scoped spend, request and offer projections.
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    pub(super) fn spend_companies() -> SelectStatement {
        Query::select()
            .columns([("o", "id"), ("o", "name")])
            .from_as(("public", "organisations"), "o")
            .join_as(
                JoinType::CrossJoin,
                ("private", "commercial_scope"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "gross")).or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "dashboard_memberships"), "m")
                        .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
                        .take(),
                )),
            )
            .take()
    }
    pub(super) fn spend_requests() -> SelectStatement {
        Query::select()
            .column(("r", "organisation_id"))
            .expr_as(
                Expr::col(("r", "payload")).binary(PgBinOper::CastJsonField, "currency"),
                "currency",
            )
            .columns([("r", "job_id"), ("r", "status")])
            .expr_as(Expr::col(("j", "status")), "job_status")
            .expr_as(
                Func::cust("pg_catalog.jsonb_exists")
                    .arg(Expr::col(("r", "payload")))
                    .arg("own_lecturers_only"),
                "internal",
            )
            .expr_as(
                Expr::col(("r", "payload")).binary(PgBinOper::CastJsonField, "gross_total_amount"),
                "requested",
            )
            .columns([
                ("o", "gross_total_amount"),
                ("j", "capacity"),
                ("r", "id"),
                ("r", "created_at"),
                ("r", "payload"),
                ("o", "gross_amount"),
            ])
            .from_as(("private", "client_course_requests"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "spend_companies"),
                "a",
                Expr::col(("a", "id")).equals(("r", "organisation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("r", "job_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "job_commission_offers"),
                "o",
                Expr::col(("o", "job_id"))
                    .equals(("r", "job_id"))
                    .and(Expr::col(("o", "organisation_id")).equals(("r", "organisation_id"))),
            )
            .take()
    }
    pub(super) fn spend_offers() -> SelectStatement {
        Query::select()
            .columns([
                ("o", "organisation_id"),
                ("o", "currency"),
                ("o", "job_id"),
                ("j", "status"),
                ("o", "gross_total_amount"),
                ("j", "capacity"),
            ])
            .from_as(("private", "job_commission_offers"), "o")
            .join_as(
                JoinType::InnerJoin,
                ("private", "spend_companies"),
                "a",
                Expr::col(("a", "id")).equals(("o", "organisation_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("o", "job_id")),
            )
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "client_course_requests"), "r")
                        .and_where(Expr::col(("r", "job_id")).equals(("j", "id")))
                        .take(),
                )
                .not(),
            )
            .take()
    }
}
mod contracts {
    //! Contract actor capability and scoped account/contract records.
    use crate::commands::{scalar_field, uid};
    use crate::reader_scope::{grant, teaching_role};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn exists(select: SelectStatement) -> Expr {
        Expr::exists(select)
    }

    pub(super) fn commercial_scope() -> SelectStatement {
        Query::select()
            .column(("p", "id"))
            .expr_as(grant("contracts.manage"), "manage")
            .expr_as(grant("contracts.read"), "records")
            .expr_as(grant("finance.manage"), "finance")
            .expr_as(grant("finance.gross.read"), "gross")
            .expr_as(teaching_role(), "lecturer")
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "id")).eq(uid()))
            .and_where(scalar_field("reader_identity", "operational"))
            .take()
    }

    pub(super) fn commercial_accounts() -> SelectStatement {
        let eligible_role = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in([
                    "lecturer",
                    "senior_lecturer",
                    "admin",
                    "owner",
                ]))
                .take(),
        );
        let staff_access = Expr::col(("a", "manage"))
            .or(Expr::col(("a", "records")))
            .or(Expr::col(("a", "finance")))
            .and(Expr::col(("p", "active")))
            .and(eligible_role);
        Query::select()
            .columns([("p", "id"), ("p", "display_name")])
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::CrossJoin,
                ("private", "commercial_scope"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "id")).equals(("p", "id")).or(staff_access))
            .take()
    }

    pub(super) fn commercial_contracts() -> SelectStatement {
        Query::select()
            .columns([("c", "id"), ("c", "user_id")])
            .expr_as(Expr::col(("p", "display_name")), "user_name")
            .columns([
                ("c", "title"),
                ("c", "kind"),
                ("c", "parent_contract_id"),
                ("c", "status"),
                ("c", "effective_from"),
                ("c", "expires_at"),
                ("c", "version"),
                ("c", "document_version_id"),
            ])
            .column(("v", "document_id"))
            .columns([("c", "document_sha256")])
            .expr_as(Expr::col(("x", "created_at")), "acknowledged_at")
            .column(("c", "created_at"))
            .from_as(("public", "contracts"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "user_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("c", "document_version_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "contract_acceptances"),
                "x",
                Expr::col(("x", "contract_id"))
                    .equals(("c", "id"))
                    .and(Expr::col(("x", "user_id")).equals(("c", "user_id"))),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "commercial_scope"),
                "a",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "manage"))
                    .or(Expr::col(("a", "records")))
                    .or(Expr::col(("c", "user_id")).equals(("a", "id"))),
            )
            .take()
    }
}
mod spend {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn spend_claims() -> SelectStatement {
        Query::select()
            .columns([
                ("l", "organisation_id"),
                ("l", "job_id"),
                ("l", "currency"),
                ("l", "gross_total_amount"),
            ])
            .expr_as(Expr::col(("p", "id")), "teacher")
            .column(("p", "display_name"))
            .from_as(("private", "claim_revenue_ledger"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("private", "spend_companies"),
                "a",
                Expr::col(("a", "id")).equals(("l", "organisation_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("l", "claim_id"))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("l", "lecturer_id")),
            )
            .take()
    }
    pub(super) fn spend_teachers() -> SelectStatement {
        let request = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "spend_requests"), "r")
            .and_where(Expr::col(("r", "job_id")).equals(("c", "job_id")))
            .take();
        Query::select()
            .columns([("c", "job_id"), ("c", "id"), ("c", "created_at")])
            .expr_as(Expr::col(("p", "id")), "teacher")
            .column(("p", "display_name"))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::exists(request))
            .take()
    }
    pub(super) fn spend_members() -> SelectStatement {
        Query::select()
            .columns([("o", "id"), ("o", "name"), ("o", "time_zone")])
            .from_as(("public", "organisations"), "o")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("o", "id")),
            )
            .take()
    }
    pub(super) fn spend_ledger() -> SelectStatement {
        Query::select()
            .columns([
                ("l", "organisation_id"),
                ("l", "accepted_at"),
                ("l", "currency"),
                ("l", "gross_total_amount"),
            ])
            .from_as(("private", "claim_revenue_ledger"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                Expr::col(("m", "organisation_id")).equals(("l", "organisation_id")),
            )
            .take()
    }
}
mod write {
    use crate::commands::{Commands, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};

    pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let contract = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "commercial_contracts"), "c")
            .and_where(Expr::col(("c", "id")).equals(("contract_acceptances", "contract_id")))
            .and_where(Expr::col(("c", "user_id")).eq(uid()))
            .and_where(Expr::col(("c", "document_version_id")).is_not_null())
            .and_where(
                Expr::col(("c", "document_sha256"))
                    .equals(("contract_acceptances", "document_sha256")),
            )
            .take();
        let status_change = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "commercial_status"), "s")
            .and_where(Expr::col(("s", "id")).equals(("audit_events", "resource_id")))
            .take();
        let acknowledged = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "commercial_receipts"), "r")
            .and_where(Expr::col(("r", "contract_id")).equals(("audit_events", "resource_id")))
            .take();
        let activity = Expr::col("actor_id").eq(uid()).and(
            Expr::col("action")
                .eq("contract.status_changed")
                .and(Expr::exists(status_change))
                .or(Expr::col("action")
                    .eq("contract.receipt_acknowledged")
                    .and(Expr::exists(acknowledged))),
        );
        access.install_built(
            "commercial_",
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "commercial_scope"))
                    .take(),
            ),
            &[
                (
                    "status",
                    "id,user_id,status,expires_at,revoked_at",
                    "public.contracts",
                    scalar_field("commercial_scope", "manage"),
                    "select,update(status,revoked_at)",
                ),
                (
                    "receipts",
                    "id,user_id,contract_id,client_id,document_sha256",
                    "public.contract_acceptances",
                    Expr::col("user_id").eq(uid()).and(Expr::exists(contract)),
                    "select,insert(user_id,contract_id,client_id,document_sha256)",
                ),
                (
                    "activity",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    activity,
                    "insert",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("commercial_scope", contracts::commercial_scope()),
    built_view!("commercial_accounts", contracts::commercial_accounts()),
    built_view!("commercial_contracts", contracts::commercial_contracts()),
    built_view!("spend_companies", companies::spend_companies()),
    built_view!("spend_requests", companies::spend_requests()),
    built_view!("spend_offers", companies::spend_offers()),
    built_view!("spend_claims", spend::spend_claims()),
    built_view!("spend_teachers", spend::spend_teachers()),
    built_view!("spend_members", spend::spend_members()),
    built_view!("spend_ledger", spend::spend_ledger()),
];

pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(access)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn commercial_receipts_and_audits_keep_restricted_writes() {
        let mut output = Vec::new();
        commands(&mut Commands::new(&mut output, Some("commercial_fixture"))).unwrap();
        let sql = String::from_utf8(output).unwrap();
        assert!(sql.contains("contract.status_changed"));
        assert!(sql.contains("contract.receipt_acknowledged"));
        assert!(sql.contains(r#""c"."document_version_id" IS NOT NULL"#));
        assert!(sql.contains(r#""contract_acceptances"."document_sha256""#));
    }

    #[test]
    fn spending_keeps_request_payload_and_confirmed_claim_scope() {
        let requests = companies::spend_requests().to_string(PostgresQueryBuilder);
        assert!(
            requests.contains(r#"pg_catalog.jsonb_exists("r"."payload", 'own_lecturers_only')"#)
        );
        assert!(requests.contains(r#""o"."organisation_id" = "r"."organisation_id""#));
        let claims = spend::spend_claims().to_string(PostgresQueryBuilder);
        assert!(claims.contains(r#""c"."status" = 'confirmed'"#));
        assert!(claims.contains(r#""private"."spend_companies""#));
    }
}

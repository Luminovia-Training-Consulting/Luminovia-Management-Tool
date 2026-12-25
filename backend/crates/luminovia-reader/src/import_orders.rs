//! Company course imports are scoped to one current client membership.
//! The actor may retry a receipt only while each destination still belongs to it.
use super::{Projection, commands::Commands};

mod built {
    use super::super::commands::{Commands, Definition, path, scalar_field, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn scope() -> SelectStatement {
        Query::select()
            .column(("m", "organisation_id"))
            .expr_as(uid(), "actor")
            .expr_as(setting_uuid("luminovia.order_import_key"), "request_id")
            .from_as(("private", "dashboard_memberships"), "m")
            .from_as(("private", "reader_installation"), "i")
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .and_where(exists(
                "private",
                "reader_identity",
                Expr::col("operational"),
            ))
            .and_where(exists(
                "private",
                "reader_roles",
                Expr::col("role").eq("client"),
            ))
            .and_where(
                Expr::col(("m", "organisation_id")).eq(setting_uuid("luminovia.order_import_org")),
            )
            .and_where(path().is_in([
                "/rpc/company_import_course_json",
                "/rpc/company_import_course_json_batch_item",
            ]))
            .take()
    }

    pub(super) fn replay() -> SelectStatement {
        let available = Expr::col(("r", "template_id"))
            .is_null()
            .or(Expr::col(("t", "id")).is_not_null())
            .and(
                Expr::col(("r", "course_run_id"))
                    .is_null()
                    .or(Expr::col(("c", "id")).is_not_null()),
            )
            .and(
                Expr::col(("r", "client_request_id"))
                    .is_null()
                    .or(Expr::col(("q", "id")).is_not_null()),
            );
        Query::select()
            .column(("r", "request_digest"))
            .expr_as(
                Expr::col(("r", "company_organisation_id")).equals(("s", "organisation_id")),
                "same_company",
            )
            .expr_as(Expr::col(("t", "id")), "template_id")
            .expr_as(Expr::col(("c", "id")), "course_run_id")
            .expr_as(Expr::col(("q", "id")), "client_request_id")
            .expr_as(available, "available")
            .from_as(("private", "order_import_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_json_import_receipts"),
                "r",
                Expr::col(("r", "actor_id"))
                    .equals(("s", "actor"))
                    .and(Expr::col(("r", "request_id")).equals(("s", "request_id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")).and(
                    Expr::col(("t", "owner_organisation_id")).equals(("s", "organisation_id")),
                ),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "course_runs"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("r", "course_run_id"))
                    .and(Expr::col(("c", "organisation_id")).equals(("s", "organisation_id"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "client_course_requests"),
                "q",
                Expr::col(("q", "id"))
                    .equals(("r", "client_request_id"))
                    .and(Expr::col(("q", "organisation_id")).equals(("s", "organisation_id"))),
            )
            .take()
    }

    fn exists(schema: &'static str, table: &'static str, predicate: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from((schema, table))
                .and_where(predicate)
                .take(),
        )
    }

    fn exists_as(
        schema: &'static str,
        table: &'static str,
        alias: &'static str,
        predicate: Expr,
    ) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as((schema, table), alias)
                .and_where(predicate)
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let receipt_template = exists_as(
            "public",
            "course_templates",
            "t",
            Expr::col(("t", "id"))
                .equals(("course_json_import_receipts", "template_id"))
                .and(
                    Expr::col(("t", "owner_organisation_id"))
                        .equals(("course_json_import_receipts", "company_organisation_id")),
                ),
        );
        let receipt_run = exists_as(
            "public",
            "course_runs",
            "r",
            Expr::col(("r", "id"))
                .equals(("course_json_import_receipts", "course_run_id"))
                .and(
                    Expr::col(("r", "organisation_id"))
                        .equals(("course_json_import_receipts", "company_organisation_id")),
                ),
        );
        let receipt_request = exists_as(
            "private",
            "client_course_requests",
            "q",
            Expr::col(("q", "id"))
                .equals(("course_json_import_receipts", "client_request_id"))
                .and(
                    Expr::col(("q", "organisation_id"))
                        .equals(("course_json_import_receipts", "company_organisation_id")),
                )
                .and(Expr::col(("q", "requested_by")).eq(uid())),
        );

        let replay_target = Expr::col(("audit_events", "resource_id")).is_in([
            Expr::col(("r", "template_id")),
            Expr::col(("r", "course_run_id")),
            Expr::col(("r", "client_request_id")),
        ]);
        let audit_replay = exists_as(
            "private",
            "order_import_replay",
            "r",
            Expr::col(("r", "same_company"))
                .and(Expr::col(("r", "available")))
                .and(replay_target),
        );

        let definitions: [Definition<Expr>; 8] = [
            (
                "account",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "role",
                "user_id",
                "public.user_roles",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("role").eq("client")),
                "select,update(user_id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id")
                    .eq(scalar_field("order_import_scope", "organisation_id"))
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "membership",
                "organisation_id",
                "public.client_organisation_memberships",
                Expr::col("organisation_id")
                    .eq(scalar_field("order_import_scope", "organisation_id"))
                    .and(Expr::col("user_id").eq(uid()))
                    .and(Expr::col("removed_at").is_null()),
                "select,update(organisation_id)",
            ),
            (
                "topics",
                "id,kind,label_de,label_en",
                "public.topics",
                Expr::col("archived_at").is_null(),
                "select,update(id)",
            ),
            (
                "offer",
                "id,portable_offer",
                "private.client_course_requests",
                Expr::col("organisation_id")
                    .eq(scalar_field("order_import_scope", "organisation_id"))
                    .and(Expr::col("requested_by").eq(uid()))
                    .and(Expr::col("status").eq("submitted"))
                    .and(Expr::col("job_id").is_null())
                    .and(Expr::col("id").eq(setting_uuid("luminovia.request_id"))),
                "select,update(portable_offer)",
            ),
            (
                "receipt",
                "actor_id,request_id,request_digest,company_organisation_id,template_id,course_run_id,client_request_id,published",
                "private.course_json_import_receipts",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("published").not())
                    .and(
                        Expr::col("request_id")
                            .eq(scalar_field("order_import_scope", "request_id")),
                    )
                    .and(
                        Expr::col("company_organisation_id")
                            .eq(scalar_field("order_import_scope", "organisation_id")),
                    )
                    .and(Expr::col("template_id").is_null().or(receipt_template))
                    .and(Expr::col("course_run_id").is_null().or(receipt_run))
                    .and(Expr::col("client_request_id").is_null().or(receipt_request)),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.json.company_imported"))
                    .and(audit_replay),
                "insert",
            ),
        ];
        let permission = exists("private", "order_import_scope", Expr::val(true));
        c.install_built("order_import_", permission, &definitions)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn import_order_views_keep_current_membership_and_destination_fences() {
            let scope_sql = scope().to_string(PostgresQueryBuilder);
            assert!(scope_sql.contains("dashboard_memberships"));
            assert!(scope_sql.contains("order_import_org"));
            assert!(scope_sql.contains("company_import_course_json_batch_item"));

            let replay_sql = replay().to_string(PostgresQueryBuilder);
            assert!(replay_sql.contains("owner_organisation_id"));
            assert!(replay_sql.contains("client_course_requests"));
            assert!(replay_sql.contains("same_company"));
        }
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("order_import_scope", built::scope()),
    built_view!("order_import_replay", built::replay()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    built::commands(c)
}

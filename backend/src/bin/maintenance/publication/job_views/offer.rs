use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType};

fn evidence() -> SelectStatement {
    let mut resources = Query::select()
        .columns([("r", "category"), ("v", "sha256")])
        .from_as(("private", "course_resources"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("r", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null())
                .and(Expr::col(("d", "kind")).eq("material")),
        )
        .and_where(Expr::col(("r", "run_id")).equals(("j", "course_run_id")))
        .and_where(Expr::col(("r", "removed_at")).is_null())
        .and_where(Expr::col(("r", "audience")).is_in(["staff", "all"]))
        .take();
    let documents = Query::select()
        .expr_as(Expr::col(("d", "kind")).cast_as("text"), "category")
        .column(("v", "sha256"))
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("d", "current_version_id"))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .and_where(Expr::col(("d", "job_id")).equals(("j", "id")))
        .and_where(Expr::col(("d", "scope")).eq("job_before"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .take();
    resources.union(UnionType::All, documents).take()
}

fn material_pin() -> Expr {
    let value = Func::cust("pg_catalog.current_setting")
        .arg("luminovia.publication_materials")
        .arg(true);
    Expr::from(Func::cust("NULLIF").arg(value).arg("")).cast_as("uuid")
}

fn permitted_proof() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("portal_publication", "permitted"))
            .and_where(Expr::col("id").equals(("j", "actor")))
            .take(),
    )
}

fn reviewed_plan() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "job_publication_plans"), "p")
            .and_where(Expr::col(("p", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("p", "reviewed_by")).equals(("j", "actor")))
            .and_where(Expr::col(("p", "state")).is_in(["active", "released"]))
            .take(),
    )
}

fn course_permission() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "role_permissions"), "p")
            .and_where(Expr::col(("p", "permission")).eq("courses.manage"))
            .and_where(
                Expr::col(("p", "role")).in_subquery(
                    Query::select()
                        .column("role")
                        .from(("portal_publication", "roles"))
                        .take(),
                ),
            )
            .take(),
    )
}

fn lecturer_roster() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_lecturers"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("l", "lecturer_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"])),
            )
            .and_where(Expr::col(("l", "organisation_id")).equals(("j", "organisation_id")))
            .take(),
    )
}

pub(super) fn offer() -> SelectStatement {
    let proof = Query::select()
        .columns([("proof", "category"), ("proof", "sha256")])
        .from_subquery(evidence(), "proof")
        .and_where(material_pin().equals(("j", "id")))
        .and_where(Expr::col(("j", "stage")).eq("open"))
        .and_where(Expr::col(("j", "status")).eq("draft"))
        .and_where(Expr::col(("j", "archived_at")).is_null())
        .and_where(Expr::col(("j", "template_id")).is_not_null())
        .and_where(permitted_proof())
        .and_where(reviewed_plan())
        .and_where(course_permission())
        .take();

    Query::select()
        .columns([
            ("j", "status"),
            ("j", "lifecycle_version"),
            ("j", "company_internal"),
        ])
        .expr_as(Expr::col(("j", "capacity")).cast_as("integer"), "capacity")
        .expr_as(Expr::col(("j", "course_run_id")).is_not_null(), "linked")
        .expr_as(
            Expr::val(Option::<bool>::None).cast_as("boolean"),
            "company_origin",
        )
        .expr_as(
            Expr::col(("j", "archived_at"))
                .is_null()
                .and(Expr::col(("j", "template_id")).is_not_null())
                .and(course_permission()),
            "course_access",
        )
        .columns([("j", "description")])
        .expr_as(Expr::col(("t", "description")), "template_description")
        .columns([("t", "syllabus")])
        .expr_as(
            Expr::val(Option::<bool>::None).cast_as("boolean"),
            "building_block",
        )
        .expr_as(
            Expr::val(Option::<bool>::None).cast_as("boolean"),
            "material",
        )
        .expr_as(lecturer_roster(), "roster")
        .columns([
            ("j", "time_zone"),
            ("j", "rate_unit"),
            ("j", "delivery_type"),
        ])
        .expr_as(Expr::col(("j", "amount")).cast_as("text"), "amount")
        .expr_as(
            Expr::col(("j", "total_amount")).cast_as("text"),
            "total_amount",
        )
        .columns([("j", "currency")])
        .columns([("o", "pricing_mode")])
        .expr_as(
            Expr::col(("o", "gross_amount")).cast_as("text"),
            "gross_amount",
        )
        .expr_as(
            Expr::col(("o", "gross_total_amount")).cast_as("text"),
            "gross_total_amount",
        )
        .expr_as(
            Expr::col(("o", "regular_percent")).cast_as("text"),
            "regular_percent",
        )
        .expr_as(
            Expr::col(("o", "senior_percent")).cast_as("text"),
            "senior_percent",
        )
        .expr_as(
            Expr::col(("o", "platform_percent_override")).cast_as("text"),
            "platform_percent_override",
        )
        .expr_as(
            Expr::col(("o", "platform_share_fixed_total")).cast_as("text"),
            "platform_share_fixed_total",
        )
        .expr_as(
            Expr::col(("o", "platform_share_per_teaching_day")).cast_as("text"),
            "platform_share_per_teaching_day",
        )
        .expr_as(
            Expr::col(("o", "training_components")).cast_as("text"),
            "training_components",
        )
        .expr_as(
            Expr::col(("j", "claim_deadline")).cast_as("text"),
            "deadline",
        )
        .expr_as(
            Func::cust("pg_catalog.clock_timestamp").cast_as("text"),
            "observed",
        )
        .columns([("j", "creation_origin")])
        .expr_as(
            Expr::col(("t", "building_block_id")).is_not_null(),
            "has_block",
        )
        .expr_as(
            Expr::col(("t", "building_block_source_id")).is_not_null(),
            "has_source",
        )
        .columns([("proof", "category"), ("proof", "sha256")])
        .from_as(("portal_publication", "job"), "j")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("j", "template_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "job_commission_offers"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .join_lateral(JoinType::LeftJoin, proof, "proof", Expr::val(true))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn publication_offer_keeps_nullable_facts_and_actor_pinned_proof() {
        let sql = offer().to_string(PostgresQueryBuilder);
        assert!(sql.contains("company_origin"));
        assert!(sql.contains("building_block"));
        assert!(sql.contains("publication_materials"));
        assert!(sql.contains("job_before"));
        assert!(sql.contains("job_publication_plans"));
        assert!(sql.contains("courses.manage"));
        assert!(sql.contains("LEFT JOIN LATERAL"));
    }
}

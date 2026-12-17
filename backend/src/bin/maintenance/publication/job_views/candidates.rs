use sea_query::{
    BinOper, CommonTableExpression, Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType, WithClause,
};

fn ancestry() -> SelectStatement {
    let mut seed = Query::select()
        .column("id")
        .from(("portal_publication", "job"))
        .take();
    let recursive = Query::select()
        .column(("c", "job_id"))
        .from_as("ancestry", "a")
        .join_as(
            InnerJoin,
            ("private", "emergency_assignment_days"),
            "e",
            Expr::col(("e", "job_id")).eq(Expr::col(("a", "id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).eq(Expr::col(("e", "source_claim_id"))),
        )
        .take();
    seed.union(UnionType::Distinct, recursive).take()
}
fn blocked_orgs() -> SelectStatement {
    let mut seed = Query::select()
        .column("organisation_id")
        .from(("portal_publication", "job"))
        .take();
    let commission = Query::select()
        .column(("o", "organisation_id"))
        .from_as(("private", "job_commission_offers"), "o")
        .join_as(
            InnerJoin,
            ("portal_publication", "job"),
            "j",
            Expr::col(("j", "id")).eq(Expr::col(("o", "job_id"))),
        )
        .take();
    let clients = Query::select()
        .column(("r", "organisation_id"))
        .from_as("ancestry", "a")
        .join_as(
            InnerJoin,
            ("private", "client_course_requests"),
            "r",
            Expr::col(("r", "job_id")).eq(Expr::col(("a", "id"))),
        )
        .take();
    seed.union(UnionType::Distinct, commission)
        .union(UnionType::Distinct, clients)
        .take()
}

fn overlaps(table: &'static str, field: &'static str, additional: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", table), "w")
            .and_where(Expr::col(("w", field)).equals(("p", "id")))
            .and_where(additional)
            .and_where(Expr::col(("w", "starts_at")).lt(Expr::col(("s", "ends_at"))))
            .and_where(Expr::col(("s", "starts_at")).lt(Expr::col(("w", "ends_at"))))
            .take(),
    )
}

pub(super) fn candidates() -> SelectStatement {
    let mut ancestry_cte = CommonTableExpression::new()
        .table_name("ancestry")
        .query(ancestry())
        .to_owned();
    ancestry_cte.columns(["id"]);
    let mut blocked_cte = CommonTableExpression::new()
        .table_name("blocked_orgs")
        .query(blocked_orgs())
        .to_owned();
    blocked_cte.columns(["id"]);

    let senior = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "r")
            .and_where(Expr::col(("r", "user_id")).eq(Expr::col(("p", "id"))))
            .and_where(Expr::col(("r", "role")).eq("senior_lecturer"))
            .take(),
    );
    let exempt = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "lecturer_takeover_exemptions"), "e")
            .and_where(Expr::col(("e", "lecturer_id")).eq(Expr::col(("p", "id"))))
            .take(),
    );
    let cv = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "documents"), "d")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .eq(Expr::col(("d", "current_version_id")))
                    .and(Expr::col(("v", "document_id")).eq(Expr::col(("d", "id"))))
                    .and(Expr::col(("v", "status")).eq("clean")),
            )
            .and_where(Expr::col(("d", "owner_id")).eq(Expr::col(("p", "id"))))
            .and_where(Expr::col(("d", "kind")).eq("cv"))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .take(),
    );

    let role = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "r")
            .and_where(Expr::col(("r", "user_id")).eq(Expr::col(("p", "id"))))
            .and_where(Expr::col(("r", "role")).is_in(["lecturer", "senior_lecturer"]))
            .take(),
    );
    let invitation = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "job_publication_invitees"), "i")
            .and_where(Expr::col(("i", "job_id")).eq(Expr::col(("j", "id"))))
            .and_where(Expr::col(("i", "lecturer_id")).eq(Expr::col(("p", "id"))))
            .and_where(Expr::col(("i", "cancelled_at")).is_null())
            .take(),
    );
    let confirmed_claim = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "a")
            .and_where(Expr::col(("a", "job_id")).eq(Expr::col(("j", "id"))))
            .and_where(Expr::col(("a", "lecturer_id")).eq(Expr::col(("p", "id"))))
            .and_where(Expr::col(("a", "status")).eq("confirmed"))
            .take(),
    );
    let own_lecturer = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturers"), "l")
            .and_where(Expr::col(("l", "lecturer_id")).eq(Expr::col(("p", "id"))))
            .and_where(Expr::col(("l", "organisation_id")).eq(Expr::col(("j", "organisation_id"))))
            .take(),
    );
    let course_ok = Expr::col(("j", "course_run_id"))
        .is_null()
        .or(Expr::col(("j", "company_internal"))
            .or(Expr::col(("j", "own_lecturers_only")))
            .not())
        .or(own_lecturer);
    let blocked = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturer_blocks"), "b")
            .join_as(
                InnerJoin,
                "blocked_orgs",
                "o",
                Expr::col(("o", "id")).eq(Expr::col(("b", "organisation_id"))),
            )
            .and_where(Expr::col(("b", "blocked")))
            .and_where(Expr::col(("b", "lecturer_id")).eq(Expr::col(("p", "id"))))
            .take(),
    );
    let unavailable = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("portal_publication", "slots"), "s")
            .and_where(
                overlaps("personal_events", "user_id", Expr::val(true))
                    .or(overlaps(
                        "assignment_sessions",
                        "lecturer_id",
                        Expr::col(("w", "released_at")).is_null(),
                    ))
                    .or(overlaps(
                        "lecturer_availability",
                        "user_id",
                        Expr::col(("w", "kind")).eq("unavailable"),
                    )),
            )
            .take(),
    );

    let other_creator = Expr::col(("p", "id")).binary(
        BinOper::Custom("IS DISTINCT FROM"),
        Expr::col(("j", "created_by")),
    );
    let profile =
        Expr::col(("p", "active")).and(Expr::col(("j", "stage")).eq("open").or(other_creator));
    Query::select()
        .column(("p", "id"))
        .expr_as(senior, "senior")
        .columns([
            ("c", "mode"),
            ("c", "percent"),
            ("c", "daily_rate"),
            ("c", "currency"),
        ])
        .expr_as(exempt, "exempt")
        .expr_as(Expr::col(("prefs", "teaching_languages")), "languages")
        .expr_as(Expr::col(("m", "teaching_languages")), "required")
        .expr_as(
            Expr::col(("m", "qualification_topics")).cast_as("text[]"),
            "qualifications",
        )
        .expr_as(Expr::col(("m", "document_evidence_required")), "evidence")
        .column(("j", "teaching_language"))
        .expr_as(cv, "cv")
        .from_as(("portal_publication", "job"), "j")
        .join_as(InnerJoin, ("public", "profiles"), "p", profile)
        .join_as(
            LeftJoin,
            ("private", "lecturer_compensation"),
            "c",
            Expr::col(("c", "user_id")).eq(Expr::col(("p", "id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "lecturer_matching_preferences"),
            "prefs",
            Expr::col(("prefs", "user_id")).eq(Expr::col(("p", "id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "job_matching_requirements"),
            "m",
            Expr::col(("m", "job_id")).eq(Expr::col(("j", "id"))),
        )
        .and_where(Expr::col(("j", "stage")).eq("close").or(invitation))
        .and_where(role)
        .and_where(Expr::not(confirmed_claim))
        .and_where(course_ok)
        .and_where(Expr::not(blocked))
        .and_where(unavailable.not())
        .with_cte(
            WithClause::new()
                .recursive(true)
                .cte(ancestry_cte)
                .cte(blocked_cte)
                .to_owned(),
        )
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn candidates_keep_recursive_ancestry_and_eligibility_fences() {
        let sql = candidates().to_string(PostgresQueryBuilder);
        assert!(sql.starts_with("WITH RECURSIVE"));
        assert!(sql.contains("UNION"));
        assert!(sql.contains("blocked_orgs"));
        assert!(sql.contains("lecturer_availability"));
        assert!(sql.contains("assignment_sessions"));
        assert!(sql.contains("IS DISTINCT FROM"));
        assert!(sql.contains("qualification_topics"));
    }
}

//! Company lecturer blocks and recursive blocked-job propagation.
use super::scalar_uid;
use crate::commands::uid;
use crate::reader_scope::Source;
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType,
    WithClause,
};

fn exists(select: SelectStatement) -> Expr {
    Expr::exists(select)
}

pub(super) fn reader_company_blocks(_source: Source) -> SelectStatement {
    Query::select()
        .column("organisation_id")
        .from(("private", "company_lecturer_blocks"))
        .and_where(Expr::col("lecturer_id").eq(scalar_uid()))
        .and_where(Expr::col("blocked"))
        .take()
}

pub(super) fn reader_blocked_jobs(source: Source) -> SelectStatement {
    let mut anchor = Query::select()
        .column(("r", "job_id"))
        .from_as(("private", "client_course_requests"), "r")
        .join_as(
            JoinType::InnerJoin,
            source.table("reader_company_blocks"),
            "b",
            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
        )
        .and_where(Expr::col(("r", "job_id")).is_not_null())
        .take();
    let recursive = Query::select()
        .column(("e", "job_id"))
        .from_as("blocked", "b")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id")).equals(("b", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "emergency_assignment_days"),
            "e",
            Expr::col(("e", "source_claim_id")).equals(("c", "id")),
        )
        .take();
    let cte = CommonTableExpression::new()
        .table_name("blocked")
        .columns(["id"])
        .query(anchor.union(UnionType::Distinct, recursive).take())
        .to_owned();
    let with = WithClause::new().recursive(true).cte(cte).to_owned();

    let offer_ids = Query::select()
        .column(("o", "job_id"))
        .from_as(("private", "job_commission_offers"), "o")
        .join_as(
            JoinType::InnerJoin,
            source.table("reader_company_blocks"),
            "b",
            Expr::col(("b", "organisation_id")).equals(("o", "organisation_id")),
        )
        .take();
    let run_ids = Query::select()
        .column(("j", "id"))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            source.table("reader_company_blocks"),
            "b",
            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
        )
        .take();
    Query::select()
        .column("id")
        .from("blocked")
        .union(UnionType::All, offer_ids)
        .union(UnionType::All, run_ids)
        .with_cte(with)
        .take()
}

pub(super) fn reader_unblocked_jobs(source: Source) -> SelectStatement {
    let blocked = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(source.table("reader_blocked_jobs"), "b")
            .and_where(Expr::col(("b", "id")).equals(("j", "id")))
            .take(),
    );
    let confirmed = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "job_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take(),
    );
    let company_lecturer = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_lecturers"), "t")
            .and_where(Expr::col(("t", "organisation_id")).equals(("r", "organisation_id")))
            .and_where(Expr::col(("t", "lecturer_id")).eq(uid()))
            .take(),
    );
    let invitee = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "job_publication_invitees"), "v")
            .and_where(Expr::col(("v", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("v", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("v", "cancelled_at")).is_null())
            .and_where(
                Expr::from(Func::cust("statement_timestamp"))
                    .lt(Expr::col(("p", "selection_ends_at"))),
            )
            .take(),
    );
    let publication_hold = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "job_publication_plans"), "p")
            .and_where(Expr::col(("p", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("j", "status")).is_in(["published", "filled", "archived"]))
            .and_where(Expr::col(("p", "state")).is_in(["active", "expired"]))
            .and_where(
                Expr::col(("p", "audience"))
                    .eq("selected")
                    .or(Expr::col(("p", "audience")).eq("priority").and(
                        Expr::from(Func::cust("statement_timestamp"))
                            .lt(Expr::col(("p", "selection_ends_at"))),
                    )),
            )
            .and_where(invitee.not())
            .take(),
    );
    let audience = Expr::col(("r", "id"))
        .is_null()
        .or(Expr::col(("j", "company_internal"))
            .or(Expr::col(("r", "own_lecturers_only")))
            .not())
        .or(source.teaching_role().and(company_lecturer));
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "course_run_id"),
            ("j", "status"),
            ("j", "urgent_reopened_at"),
        ])
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .and_where(blocked.not())
        .and_where(confirmed.or(audience.and(publication_hold.not())))
        .take()
}

use crate::{RenderedProjection, commands::path};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use std::sync::LazyLock;
pub(super) static JOBS: LazyLock<RenderedProjection> = LazyLock::new(|| {
    let query = Query::select()
        .columns([("j", "id"), ("j", "title"), ("j", "created_at")])
        .expr_as(Expr::col(("o", "id")), "organisation_id")
        .expr_as(Expr::col(("o", "name")), "organisation_name")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_job_owners"),
            "w",
            Expr::col(("w", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("w", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("m", "organisation_id")),
        )
        .and_where(path().eq("/rpc/company_jobs_for_deletion"))
        .take();
    RenderedProjection::new("deletion_company_jobs", query)
});

//! Contact reassignment and download access are separate capabilities.
use crate::{
    Projection, RenderedProjection,
    commands::{path, setting_uuid, uid},
    deletion_review::{self, locks},
};
use sea_query::{Expr, ExprTrait, Func, JoinType, PostgresQueryBuilder, Query, SelectStatement};
use std::sync::LazyLock;

fn col(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn contract_access() -> SelectStatement {
    let organisation = || setting_uuid("luminovia.handover_org");
    let membership = Query::select()
        .expr(1)
        .from_as(("private", "dashboard_memberships"), "m")
        .and_where(col("m", "organisation_id").eq(organisation()))
        .take();
    let client = || col("p", "client");
    Query::select()
        .expr_as(organisation(), "id")
        .column(("p", "client"))
        .from_as(("private", "framework_permissions"), "p")
        .and_where(path().eq("/rpc/organisation_contract_download"))
        .and_where(
            client()
                .and(Expr::exists(membership))
                .or(client().not().and(col("p", "manage"))),
        )
        .take()
}
fn download() -> SelectStatement {
    let pending = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "op")
        .and_where(
            col("op", "kind")
                .eq("document")
                .and(col("op", "target_id").equals(("d", "id")))
                .or(col("op", "status")
                    .ne("completed")
                    .and(col("op", "target_id").is_in([
                        col("d", "owner_id"),
                        col("d", "uploaded_by"),
                        col("d", "job_id"),
                        col("d", "room_id"),
                        col("f", "organisation_id"),
                        col("d", "current_version_id"),
                    ]))),
        )
        .take();
    let fenced = Query::select()
        .expr(1)
        .from_as(("private", "deletion_storage_fences"), "fence")
        .and_where(col("fence", "path").equals(("v", "object_path")))
        .and_where(col("fence", "bucket").is_in(["portal-clean", "portal-quarantine"]))
        .take();
    Query::select()
        .column(("d", "id"))
        .expr_as(col("v", "id"), "version_id")
        .columns([("v", "sha256"), ("d", "original_name")])
        .from_as(("private", "handover_contract_access"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "organisation_contract_files"),
            "f",
            col("f", "organisation_id").equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            col("d", "id")
                .equals(("f", "document_id"))
                .and(col("d", "current_version_id").equals(("f", "version_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "id")
                .equals(("f", "version_id"))
                .and(col("v", "document_id").equals(("d", "id"))),
        )
        .and_where(col("d", "id").eq(setting_uuid("luminovia.handover_doc")))
        .and_where(col("a", "client").not().or(col("f", "shared_with_company")))
        .and_where(col("f", "retained_at").is_not_null())
        .and_where(col("d", "kind").eq("organisation_contract"))
        .and_where(col("d", "deleted_at").is_null())
        .and_where(col("d", "status").eq("clean"))
        .and_where(col("v", "status").eq("clean"))
        .and_where(col("v", "mime_type").eq("application/pdf"))
        .and_where(col("v", "version").eq(1))
        .and_where(col("v", "sha256").equals(("f", "expected_sha256")))
        .and_where(Expr::exists(pending).not())
        .and_where(Expr::exists(fenced).not())
        .take()
}
static ACCESS: LazyLock<RenderedProjection> =
    LazyLock::new(|| RenderedProjection::new("handover_contract_access", contract_access()));
static DOWNLOAD: LazyLock<RenderedProjection> =
    LazyLock::new(|| RenderedProjection::new("handover_download", download()));
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::built("handover_contract_access", &ACCESS),
    Projection::built("handover_download", &DOWNLOAD),
];

fn owned_plan(login: &str) -> SelectStatement {
    let allowed = Query::select()
        .expr(1)
        .from_as(("public", "user_roles"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "r",
            col("r", "role").equals(("u", "role")),
        )
        .and_where(col("u", "user_id").eq(uid()))
        .and_where(
            col("r", "permission")
                .eq("organisations.manage")
                .or(col("u", "role")
                    .is_in(["owner", "admin"])
                    .and(col("r", "permission").eq("users.manage"))),
        )
        .take();
    Query::select()
        .columns(["id", "expires_at", "target_id"])
        .from(("private", "deletion_plans"))
        .and_where(Expr::col("actor_id").eq(uid()))
        .and_where(Expr::col("kind").eq("organisation_contact"))
        .and_where(Expr::col("id").eq(setting_uuid("luminovia.handover_plan")))
        .and_where(Expr::exists(allowed))
        .and_where(
            Expr::custom_keyword("SESSION_USER").eq(Expr::val(login.to_owned()).cast_as("name")),
        )
        .and_where(path().eq("/rpc/reassign_organisation_contact"))
        .take()
}
fn settings<const N: usize>(table: &'static str, columns: [&'static str; N]) -> String {
    let live = Query::select()
        .column("target_id")
        .from(("private", "handover_owned_plan"))
        .and_where(Expr::col("expires_at").gt(Func::cust("pg_catalog.clock_timestamp")))
        .take();
    Query::select()
        .columns(columns)
        .from(("private", table))
        .and_where(Expr::col("contact_id").in_subquery(live))
        .to_string(PostgresQueryBuilder)
}

pub(super) fn install(out: &mut impl std::io::Write, login: &str) -> std::io::Result<()> {
    deletion_review::validate(login)?;
    let check = locks::role(login);
    let plan = owned_plan(login).to_string(PostgresQueryBuilder);
    let workspace = settings("course_workspace_settings", ["contact_id", "version"]);
    let dispatch = settings("company_dispatch_settings", ["contact_id"]);
    writeln!(
        out,
        r#"
{check};
 grant select,update(id) on public.organisation_contacts to "{login}";
 grant select on private.course_workspace_settings,private.company_dispatch_settings to "{login}";
 create or replace view private.handover_owned_plan with(security_barrier=true) as {plan};
 revoke all on private.handover_owned_plan from public,anon,authenticated,service_role;
 grant select,delete on private.handover_owned_plan to "{login}";
 create or replace view private.handover_workspace with(security_barrier=true) as {workspace};
 create or replace view private.handover_dispatch with(security_barrier=true) as {dispatch};
 revoke all on private.handover_workspace,private.handover_dispatch from public,anon,authenticated,service_role;
 grant select,update(contact_id,version) on private.handover_workspace to "{login}";
 grant select,update(contact_id) on private.handover_dispatch to "{login}";
"#
    )?;
    locks::handover(out, login)
}

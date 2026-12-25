//! Shared request briefs. Restrict exact document versions to own material
//! or versions already shared with the selected authorised request.
use super::{Projection, commands::Commands};
use crate::commands::{Definition, filtered_member, member, path, scalar_field, setting_uuid, uid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};
use std::io::{self, Write};

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("request_customers", request_customers()),
    built_view!("request_selection", request_selection()),
    built_view!("request_history", request_history()),
    built_view!("request_materials", request_materials()),
];

fn request_id() -> Expr {
    setting_uuid("luminovia.request_id")
}

fn request_customers() -> SelectStatement {
    let own_request = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "client_course_requests"), "q")
            .and_where(Expr::col(("q", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("q", "requested_by")).eq(uid()))
            .and_where(Expr::col(("q", "id")).eq(request_id()))
            .take(),
    );
    let allowed = Expr::col(("a", "gross"))
        .or(Expr::col(("m", "organisation_id")).is_not_null())
        .or(path()
            .eq("/rpc/publish_client_request")
            .and(scalar_field("pricing_capabilities", "price_own"))
            .and(own_request));
    Query::select()
        .column(("o", "id"))
        .column(("a", "gross"))
        .expr_as(Expr::col(("a", "id")), "actor")
        .expr_as(Expr::col(("m", "organisation_id")).is_not_null(), "member")
        .from_as(("public", "organisations"), "o")
        .join_as(
            CrossJoin,
            ("private", "analytics_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("o", "id")),
        )
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(allowed)
        .take()
}

fn request_selection() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "organisation_id"),
            ("r", "status"),
            ("r", "job_id"),
            ("r", "payload"),
            ("r", "portable_offer"),
            ("b", "version"),
            ("b", "content"),
            ("a", "member"),
            ("a", "gross"),
        ])
        .from_as(("private", "client_course_requests"), "r")
        .join_as(
            InnerJoin,
            ("private", "request_customers"),
            "a",
            Expr::col(("a", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "client_request_briefs"),
            "b",
            Expr::col(("b", "request_id")).equals(("r", "id")),
        )
        .and_where(Expr::col(("r", "id")).eq(request_id()))
        .take()
}

fn request_history() -> SelectStatement {
    Query::select()
        .columns([
            ("h", "id"),
            ("h", "event"),
            ("h", "snapshot"),
            ("h", "created_at"),
        ])
        .from_as(("private", "client_request_revisions"), "h")
        .join_as(
            InnerJoin,
            ("private", "request_selection"),
            "r",
            Expr::col(("r", "id")).equals(("h", "request_id")),
        )
        .take()
}

fn request_materials() -> SelectStatement {
    let shared_version = Expr::exists(
        Query::select()
            .expr(1)
            .from_function(
                Func::cust("pg_catalog.jsonb_array_elements")
                    .arg(Expr::col(("r", "content")).binary(PgBinOper::GetJsonField, "documents")),
                "ref",
            )
            .and_where(
                Expr::col("ref")
                    .binary(PgBinOper::CastJsonField, "version_id")
                    .eq(Expr::col(("v", "id")).cast_as("text")),
            )
            .take(),
    );
    let deleting = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(Expr::col(("op", "kind")).eq("document"))
            .and_where(Expr::col(("op", "target_id")).equals(("d", "id")))
            .take(),
    );
    let fenced = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "deletion_storage_fences"), "f")
            .and_where(Expr::col(("f", "path")).equals(("v", "object_path")))
            .and_where(Expr::col(("f", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
            .take(),
    );
    Query::select()
        .columns([
            ("v", "id"),
            ("v", "original_name"),
            ("v", "sha256"),
            ("d", "scope"),
        ])
        .expr_as(Expr::col(("d", "owner_id")).eq(uid()), "mine")
        .from_as(("public", "document_versions"), "v")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            CrossJoin,
            ("private", "request_selection"),
            "r",
            Expr::val(true),
        )
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(
            Expr::col(("d", "scope"))
                .eq("personal")
                .and(Expr::col(("d", "owner_id")).eq(uid()))
                .or(shared_version),
        )
        .and_where(deleting.not())
        .and_where(fenced.not())
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let routes = [
        "/rpc/company_import_course_json",
        "/rpc/company_import_course_json_batch_item",
        "/rpc/cancel_client_request",
        "/rpc/save_client_request_brief",
        "/rpc/create_client_request",
        "/rpc/create_client_request_with_brief",
        "/rpc/repeat_client_request",
        "/rpc/publish_client_request",
    ];
    let publication = path()
        .eq("/rpc/publish_client_request")
        .and(member("id", "request_selection", "id"))
        .and(
            scalar_field("pricing_capabilities", "gross").or(Expr::col("requested_by")
                .eq(uid())
                .and(scalar_field("pricing_capabilities", "price_own"))),
        );
    let posted = member("id", "request_write_publication", "job_id");
    let roster = member("organisation_id", "request_customers", "id").and(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "profiles"), "p")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"])),
            )
            .and_where(Expr::col(("p", "id")).equals(("company_lecturers", "lecturer_id")))
            .and_where(Expr::col(("p", "active")))
            .take(),
    ));
    let definitions: [Definition<Expr>; 13] = [
        (
            "publication",
            "id,job_id,status,creation_options,publication_options,published_platform_percent,requested_by,organisation_id",
            "private.client_course_requests",
            publication,
            "select,update(status,job_id,publication_options,published_platform_percent)",
        ),
        (
            "posted",
            "id,terms,requires_contract,claim_deadline",
            "public.jobs",
            posted,
            "select",
        ),
        (
            "commissions",
            "job_id,pricing_mode",
            "private.job_commission_offers",
            member("job_id", "request_write_publication", "job_id"),
            "select",
        ),
        (
            "submissions",
            "id,organisation_id,requested_by,client_id,payload,created_at",
            "private.client_course_requests",
            Expr::col("requested_by").eq(uid()).and(member(
                "organisation_id",
                "request_customers",
                "id",
            )),
            "select,insert(organisation_id,requested_by,client_id,payload)",
        ),
        (
            "recent",
            "id,client_id,created_at",
            "private.client_course_requests",
            Expr::col("requested_by").eq(uid()),
            "select",
        ),
        (
            "companies",
            "id",
            "public.organisations",
            Expr::col("archived_at")
                .is_null()
                .and(member("id", "request_customers", "id")),
            "select,update(id)",
        ),
        ("topics", "id", "public.topics", Expr::val(true), "select"),
        (
            "roster",
            "organisation_id",
            "private.company_lecturers",
            roster,
            "select",
        ),
        (
            "slots",
            "ends_at",
            "public.job_sessions",
            filtered_member("job_id", "request_selection", "job_id", Expr::col("member")),
            "select",
        ),
        (
            "requests",
            "id,status,job_id",
            "private.client_course_requests",
            Expr::col("id")
                .eq(setting_uuid("luminovia.request_id"))
                .and(member("organisation_id", "request_customers", "id")),
            "select,update(status)",
        ),
        (
            "briefs",
            "request_id,content,version,updated_at",
            "private.client_request_briefs",
            filtered_member(
                "request_id",
                "request_selection",
                "id",
                Expr::col("status")
                    .eq("submitted")
                    .and(Expr::col("job_id").is_null()),
            ),
            "select,insert,update(content,version,updated_at)",
        ),
        (
            "history",
            "request_id,actor_id,event,snapshot",
            "private.client_request_revisions",
            member("request_id", "request_selection", "id")
                .and(Expr::col("actor_id").eq(uid()))
                .and(Expr::col("event").is_in(["brief_saved", "cancelled", "published"])),
            "insert",
        ),
        (
            "audit",
            "resource_id,actor_id,action",
            "public.audit_events",
            member("resource_id", "request_selection", "id")
                .and(Expr::col("actor_id").eq(uid()))
                .and(Expr::col("action").is_in([
                    "client.request_cancelled",
                    "client.request_submitted",
                    "client.request_published",
                ])),
            "insert",
        ),
    ];
    c.install_built("request_write_", path().is_in(routes), &definitions)
}

#[test]
fn request_views_and_writes_preserve_request_and_material_scopes() {
    use sea_query::PostgresQueryBuilder;
    let customers = request_customers().to_string(PostgresQueryBuilder);
    let selection = request_selection().to_string(PostgresQueryBuilder);
    let history = request_history().to_string(PostgresQueryBuilder);
    let materials = request_materials().to_string(PostgresQueryBuilder);
    assert!(customers.contains("price_own"));
    assert!(customers.contains("request_id"));
    assert!(selection.contains("portable_offer"));
    assert!(history.contains("client_request_revisions"));
    assert!(materials.contains("jsonb_array_elements"));
    assert!(materials.contains("deletion_operations"));
    assert!(materials.contains("deletion_storage_fences"));
    assert!(materials.contains("portal-quarantine"));

    let mut output = Vec::new();
    let mut access = Commands::new(&mut output, Some("request_writer_fixture"));
    commands(&mut access).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("request_write_publication"));
    assert!(sql.contains("client.request_published"));
    assert!(sql.contains("select,insert(organisation_id,requested_by,client_id,payload)"));
}

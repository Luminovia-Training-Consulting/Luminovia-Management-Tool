//! Mutation views for bounded document reservation and upload operations.
use crate::commands::{Commands, Definition, distinct, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Query, SelectStatement, extension::postgres::PgExpr};
use std::io::{self, Write};

fn exists_from(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as((schema, table), alias)
        .take()
}

fn scope_route(route: &'static str) -> Expr {
    Expr::exists(
        exists_from("private", "reservation_actor", "a")
            .and_where(Expr::col(("a", "route")).eq(route))
            .take(),
    )
}

fn document_owner_or_uploader() -> Expr {
    Expr::col(("documents", "owner_id"))
        .equals(("a", "id"))
        .or(Expr::col(("documents", "uploaded_by")).equals(("a", "id")))
}

fn upload_roles_expr() -> Expr {
    Expr::exists(
        exists_from("private", "reservation_scope", "a")
            .and_where(Expr::col(("a", "route")).eq("/rpc/reserve_document"))
            .and_where(
                Expr::col(("a", "kind"))
                    .eq("invoice")
                    .and(Expr::col(("user_roles", "user_id")).equals(("a", "owner_id")))
                    .and(Expr::col(("user_roles", "role")).is_in(["lecturer", "senior_lecturer"]))
                    .or(Expr::col(("a", "kind"))
                        .eq("certificate")
                        .and(Expr::col(("a", "owner_id")).ne(Expr::col(("a", "id"))))
                        .and(
                            Expr::col(("user_roles", "user_id"))
                                .equals(("a", "id"))
                                .or(Expr::col(("user_roles", "user_id")).equals(("a", "owner_id"))),
                        )
                        .and(Expr::col(("user_roles", "role")).is_in([
                            "lecturer",
                            "senior_lecturer",
                            "admin",
                            "management",
                        ]))),
            )
            .take(),
    )
}

fn invoice_ids_subquery() -> SelectStatement {
    Query::select()
        .column(("a", "id"))
        .from_as(("private", "reservation_scope"), "a")
        .and_where(Expr::col(("a", "route")).eq("/rpc/reserve_document"))
        .and_where(Expr::col(("a", "kind")).eq("invoice"))
        .union(
            sea_query::UnionType::Distinct,
            Query::select()
                .column(("a", "owner_id"))
                .from_as(("private", "reservation_scope"), "a")
                .and_where(Expr::col(("a", "route")).eq("/rpc/reserve_document"))
                .and_where(Expr::col(("a", "kind")).eq("invoice"))
                .take(),
        )
        .take()
}

fn contract_company_expr() -> Expr {
    Expr::exists(
        exists_from("private", "reservation_contract_target", "t")
            .and_where(Expr::col(("t", "id")).equals(("organisations", "id")))
            .take(),
    )
    .and(
        Expr::exists(
            exists_from("private", "deletion_operations", "d")
                .and_where(Expr::col(("d", "kind")).eq("organisation"))
                .and_where(Expr::col(("d", "target_id")).equals(("organisations", "id")))
                .take(),
        )
        .not(),
    )
    .and(Expr::col(("organisations", "archived_at")).is_null())
}

fn install_actor_views(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let user = uid();
    let actor_permission = Expr::exists(exists_from("private", "reservation_actor", "a").take());
    let write_actor = Expr::col("id")
        .eq(user.clone())
        .and(Expr::col("active"))
        .and(Expr::exists(
            exists_from("private", "reservation_actor", "a")
                .and_where(Expr::col(("a", "route")).is_in([
                    "/rpc/reserve_organisation_contract",
                    "/rpc/reserve_learning_portfolio_evidence",
                ]))
                .take(),
        ));
    let first: [Definition<Expr>; 7] = [
        (
            "write_actor",
            "id",
            "public.profiles",
            write_actor,
            "select,update(id)",
        ),
        (
            "write_roles",
            "role",
            "public.user_roles",
            Expr::col("user_id")
                .eq(user.clone())
                .and(scope_route("/rpc/reserve_organisation_contract")),
            "select,update(role)",
        ),
        (
            "write_installation",
            "installation_id",
            "private.installation_identity",
            Expr::col("singleton")
                .and(Expr::col("edition").ne("internal"))
                .and(scope_route("/rpc/reserve_learning_portfolio_evidence")),
            "select,update(installation_id)",
        ),
        (
            "upload_roles",
            "user_id,role",
            "public.user_roles",
            upload_roles_expr(),
            "select",
        ),
        (
            "invoice_profiles",
            "id",
            "public.profiles",
            Expr::col("id")
                .in_subquery(invoice_ids_subquery())
                .and(Expr::col("active")),
            "select,update(id)",
        ),
        (
            "contract_membership",
            "organisation_id",
            "public.client_organisation_memberships",
            Expr::col("user_id")
                .eq(user)
                .and(Expr::col("removed_at").is_null())
                .and(
                    Expr::col("organisation_id").in_subquery(
                        Query::select()
                            .column("id")
                            .from(("private", "reservation_contract_target"))
                            .and_where(Expr::col("company_shared"))
                            .take(),
                    ),
                ),
            "select,update(organisation_id)",
        ),
        (
            "contract_company",
            "id",
            "public.organisations",
            contract_company_expr(),
            "select,update(id)",
        ),
    ];
    c.install_built("reservation_", actor_permission, &first)
}

fn replace_row_expr() -> Expr {
    Expr::exists(
        exists_from("private", "reservation_scope", "a")
            .and_where(Expr::col(("a", "replace_id")).equals(("documents", "id")))
            .and_where(Expr::col(("a", "owner_id")).equals(("documents", "owner_id")))
            .and_where(document_owner_or_uploader())
            .take(),
    )
    .and(Expr::exists(
        exists_from("private", "reservation_document_access", "visible")
            .and_where(Expr::col(("visible", "id")).equals(("documents", "id")))
            .take(),
    ))
}

// The version insert has the same session gate and the same authorized
// reservation row as the document write. Share every document predicate
// without expanding another writable view and its nested scope checks.
fn document_matches_scope() -> Expr {
    let a = |field: &'static str| Expr::col(("a", field));
    let d = |field: &'static str| Expr::col(("documents", field));
    a("document_id")
        .eq(d("id"))
        .and(a("owner_id").eq(d("owner_id")))
        .and(a("kind").eq(d("kind")))
        .and(a("scope").eq(d("scope")))
        .and(distinct(a("room_id"), d("room_id")).not())
        .and(distinct(a("job_id"), d("job_id")).not())
        .and(
            a("replace_id")
                .eq(d("id"))
                .and(document_owner_or_uploader())
                .or(a("replace_id")
                    .is_null()
                    .and(d("uploaded_by").eq(a("id")))
                    .and(d("client_id").eq(a("client_id")))
                    .and(d("message_only").eq(a("message_only")))),
        )
}

fn document_write_expr() -> Expr {
    Expr::exists(
        exists_from("private", "reservation_scope", "a")
            .and_where(document_matches_scope())
            .take(),
    )
}

fn version_write_expr() -> Expr {
    let version_object_path =
        Expr::col(("document_versions", "object_path")).eq(Expr::col(("a", "id"))
            .cast_as("text")
            .concatenate("/")
            .concatenate(Expr::col(("a", "document_id")).cast_as("text"))
            .concatenate("/")
            .concatenate(Expr::col(("a", "new_version")).cast_as("text")));
    Expr::exists(
        exists_from("private", "reservation_scope", "a")
            .join(
                sea_query::JoinType::InnerJoin,
                ("public", "documents"),
                document_matches_scope(),
            )
            .and_where(Expr::col(("a", "document_id")).equals(("document_versions", "document_id")))
            .and_where(Expr::col(("a", "new_version")).equals(("document_versions", "id")))
            .and_where(Expr::col(("a", "id")).equals(("document_versions", "uploaded_by")))
            .and_where(Expr::col(("a", "client_id")).equals(("document_versions", "client_id")))
            .and_where(
                Expr::col(("documents", "mime_type")).equals(("document_versions", "mime_type")),
            )
            .and_where(
                Expr::col(("documents", "size_bytes")).equals(("document_versions", "size_bytes")),
            )
            .and_where(version_object_path)
            .take(),
    )
}

fn contract_delegate_audit_expr(user: Expr) -> Expr {
    Expr::col("actor_id")
        .eq(user)
        .and(Expr::col("action").eq("document.contract_uploaded_on_behalf"))
        .and(Expr::exists(
            exists_from("private", "reservation_scope", "a")
                .and_where(Expr::col(("a", "route")).eq("/rpc/reserve_document"))
                .and_where(Expr::col(("a", "kind")).eq("contract"))
                .and_where(Expr::col(("a", "document_id")).equals(("audit_events", "resource_id")))
                .and_where(
                    Expr::col(("a", "new_version"))
                        .cast_as("text")
                        .eq(Expr::col(("audit_events", "details")).cast_json_field("version_id")),
                )
                .and_where(
                    Expr::col(("a", "owner_id")).cast_as("text").eq(Expr::col((
                        "audit_events",
                        "details",
                    ))
                    .cast_json_field("owner_id")),
                )
                .and_where(Expr::col(("a", "owner_id")).ne(Expr::col(("a", "id"))))
                .take(),
        ))
}

fn contract_binding_expr() -> Expr {
    Expr::exists(
        exists_from("private", "reservation_scope", "a")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "reservation_contract_target"),
                "o",
                Expr::col(("o", "company_shared")).equals(("a", "client")),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/reserve_organisation_contract"))
            .and_where(
                Expr::col(("a", "document_id"))
                    .equals(("organisation_contract_files", "document_id")),
            )
            .and_where(
                Expr::col(("a", "new_version"))
                    .equals(("organisation_contract_files", "version_id")),
            )
            .and_where(
                Expr::col(("o", "id")).equals(("organisation_contract_files", "organisation_id")),
            )
            .and_where(
                Expr::col(("a", "client"))
                    .equals(("organisation_contract_files", "shared_with_company")),
            )
            .take(),
    )
}

fn contract_document_expr() -> Expr {
    Expr::col(("documents", "kind"))
        .is_in(["contract", "organisation_contract"])
        .and(Expr::exists(
            exists_from("private", "reservation_scope", "a")
                .join_as(
                    sea_query::JoinType::InnerJoin,
                    ("private", "organisation_contract_files"),
                    "x",
                    Expr::col(("x", "document_id"))
                        .equals(("a", "document_id"))
                        .and(Expr::col(("x", "version_id")).equals(("a", "new_version"))),
                )
                .and_where(Expr::col(("a", "route")).eq("/rpc/reserve_organisation_contract"))
                .and_where(Expr::col(("documents", "id")).equals(("a", "document_id")))
                .and_where(
                    Expr::col(("documents", "current_version_id")).equals(("a", "new_version")),
                )
                .and_where(Expr::col(("documents", "owner_id")).equals(("a", "id")))
                .and_where(Expr::col(("documents", "uploaded_by")).equals(("a", "id")))
                .take(),
        ))
}

fn portfolio_binding_expr() -> Expr {
    Expr::exists(
        exists_from("private", "reservation_scope", "a")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("a", "new_version"))
                    .and(Expr::col(("v", "uploaded_by")).equals(("a", "id")))
                    .and(Expr::col(("v", "client_id")).equals(("a", "client_id"))),
            )
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id")).equals(("v", "document_id")),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/reserve_learning_portfolio_evidence"))
            .and_where(Expr::col(("learning_portfolio_uploads", "version_id")).equals(("v", "id")))
            .and_where(Expr::col(("d", "owner_id")).equals(("a", "id")))
            .and_where(Expr::col(("d", "kind")).eq("portfolio_evidence"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(
                Expr::exists(
                    exists_from("private", "learning_file_fences", "f")
                        .and_where(Expr::col(("f", "id")).equals(("d", "id")))
                        .take(),
                )
                .not(),
            )
            .take(),
    )
}

fn install_scope_views(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let user = uid();
    let write_audit = Expr::col("actor_id")
        .eq(user.clone())
        .and(Expr::col("action").eq("document.quarantined"))
        .and(
            Expr::col("resource_id").in_subquery(
                Query::select()
                    .column("document_id")
                    .from(("private", "reservation_scope"))
                    .and_where(Expr::col("new_version").is_not_null())
                    .take(),
            ),
        );
    let second: [Definition<Expr>; 6] = [
        (
            "write_limits",
            "singleton,owner_quota_bytes,total_quota_bytes",
            "private.document_storage_limits",
            Expr::col("singleton"),
            "select,update(singleton)",
        ),
        (
            "replace_row",
            "id,scope,kind,room_id,job_id,uploaded_by",
            "public.documents",
            replace_row_expr(),
            "select,update(id)",
        ),
        (
            "contract_delegate_audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            contract_delegate_audit_expr(user),
            "insert",
        ),
        (
            "contract_binding",
            "document_id,version_id,organisation_id,expected_sha256,shared_with_company",
            "private.organisation_contract_files",
            contract_binding_expr(),
            "insert",
        ),
        (
            "contract_document",
            "id,kind",
            "public.documents",
            contract_document_expr(),
            "select,update(kind)",
        ),
        (
            "portfolio_binding",
            "version_id,expected_sha256",
            "private.learning_portfolio_uploads",
            portfolio_binding_expr(),
            "select,insert",
        ),
    ];
    let scope = Expr::exists(exists_from("private", "reservation_scope", "a").take());
    c.install_built("reservation_", scope, &second)?;

    // Each of these row predicates already requires the exact document
    // in reservation_scope. Pin its key directly for the outer scan instead
    // of planning another uncorrelated EXISTS over the same scope.
    let writes: [(&str, Definition<Expr>); 3] = [
        (
            "id",
            (
                "write_document",
                "id,owner_id,uploaded_by,scope,kind,room_id,job_id,original_name,mime_type,size_bytes,client_id,message_only,status,current_version_id",
                "public.documents",
                document_write_expr(),
                "select,insert(id,owner_id,uploaded_by,scope,kind,room_id,job_id,original_name,mime_type,size_bytes,client_id,message_only),update(status,original_name,mime_type,size_bytes,current_version_id)",
            ),
        ),
        (
            "document_id",
            (
                "write_version",
                "id,document_id,version,object_path,original_name,mime_type,size_bytes,uploaded_by,client_id",
                "public.document_versions",
                version_write_expr(),
                "insert",
            ),
        ),
        (
            "resource_id",
            (
                "write_audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                write_audit,
                "insert",
            ),
        ),
    ];
    for (column, write) in writes {
        let target = Expr::col(column).eq(setting_uuid("luminovia.resv_document"));
        c.install_built("reservation_", target, &[write])?;
    }
    Ok(())
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    install_actor_views(c)?;
    install_scope_views(c)
}

#[test]
fn common_writes_expand_one_authorized_scope_and_pin_the_target() {
    let mut output = Vec::new();
    super::commands(&mut Commands::new(&mut output, Some("reader_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    for (name, key) in [
        ("document", "id"),
        ("version", "document_id"),
        ("audit", "resource_id"),
    ] {
        let view = sql
            .split_once(&format!(
                "create or replace view private.reservation_write_{name} "
            ))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        assert_eq!(
            view.matches(r#""private"."reservation_scope""#).count(),
            1,
            "{view}"
        );
        assert!(view.contains(&format!(r#"where session_user='reader_fixture'::name and ("{key}" = CAST(NULLIF(pg_catalog.current_setting('luminovia.resv_document', TRUE)"#)), "{view}");
        assert!(view.ends_with("with local check option"));
        if name == "audit" {
            assert!(view.contains("document.quarantined") && view.contains("auth.uid()"));
            continue;
        }
        for pin in [
            r#""a"."document_id" = "documents"."id""#,
            r#""a"."owner_id" = "documents"."owner_id""#,
            r#""a"."kind" = "documents"."kind""#,
            r#""a"."scope" = "documents"."scope""#,
            r#""a"."room_id" IS DISTINCT FROM "documents"."room_id""#,
            r#""a"."job_id" IS DISTINCT FROM "documents"."job_id""#,
            r#""a"."replace_id" = "documents"."id""#,
            r#""documents"."uploaded_by" = "a"."id""#,
            r#""documents"."client_id" = "a"."client_id""#,
            r#""documents"."message_only" = "a"."message_only""#,
        ] {
            assert!(view.contains(pin), "{pin} missing from {view}");
        }
        if name == "version" {
            assert!(!view.contains("reservation_write_document"));
            assert!(view.contains(r#"INNER JOIN "public"."documents""#));
            for field in ["mime_type", "size_bytes"] {
                assert!(view.contains(&format!(
                    r#""documents"."{field}" = "document_versions"."{field}""#
                )));
            }
        }
    }
}

#[test]
fn reservation_write_views_keep_null_safe_document_and_audit_pins() {
    let mut output = Vec::new();
    let mut commands = Commands::new(&mut output, Some("reader_fixture"));
    super::commands(&mut commands).unwrap();
    let sql = String::from_utf8(output).unwrap();
    for fragment in [
        "reservation_write_document",
        "IS DISTINCT FROM",
        "document.quarantined",
        "document.contract_uploaded_on_behalf",
        "version_id",
        "owner_id",
        "organisation_contract_files",
        "portfolio_evidence",
    ] {
        assert!(sql.as_str().contains(fragment), "missing {fragment}: {sql}");
    }
    assert!(sql.as_str().contains("select,insert(id,owner_id,uploaded_by,scope,kind,room_id,job_id,original_name,mime_type,size_bytes,client_id,message_only),update(status,original_name,mime_type,size_bytes,current_version_id)"));
}

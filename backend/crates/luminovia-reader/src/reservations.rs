//! Constrain each reservation to the authorized actor and exact request target.
//! The Rust allocator holds the global, actor and owner locks before quota reads.
use super::{Projection, commands::Commands};

mod access;
mod actor {
    use crate::{
        commands::{path, setting, setting_uuid},
        reader_scope::Source,
    };
    use sea_query::{
        Asterisk, CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
        UnionType, WithClause,
    };

    fn a(field: &'static str) -> Expr {
        Expr::col(("a", field))
    }

    pub(super) fn reservation_actor() -> SelectStatement {
        let now = || Func::cust("pg_catalog.statement_timestamp");
        let licensed = Expr::col(("i", "licensed_release"))
            .equals(("i", "installed_release"))
            .and(Expr::col(("i", "starts_at")).lte(now()))
            .and(Expr::col(("i", "expires_at")).gt(now()));
        let client = Query::select()
            .expr(1)
            .from("reader_roles")
            .and_where(Expr::col("role").eq("client"))
            .take();
        let mut actor = Query::select();
        actor
            .columns([("a", "id"), ("a", "operational"), ("a", "participant")])
            .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
            .expr_as(Func::coalesce([licensed, Expr::val(false)]), "licensed")
            .expr_as(path(), "route")
            .expr_as(Expr::exists(client), "client")
            .expr_as(Source::Local.teaching_role(), "teacher")
            .expr_as(Expr::val(None::<i32>).cast_as("integer"), "rank")
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                JoinType::CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            );
        for (permission, name) in [
            ("finance.manage", "finance"),
            ("users.manage", "users"),
            ("users.roles.manage", "roles"),
            ("contracts.manage", "contracts"),
            ("organisations.manage", "organisations"),
            ("qualifications.verify", "verify"),
            ("jobs.manage", "jobs"),
        ] {
            actor.expr_as(Source::Local.grant(permission), name);
        }
        let eligible = a("operational").or(a("participant"));
        let internal = a("internal").and(a("operational"));
        let licensed = a("internal").or(a("licensed"));
        let scope = internal
            .clone()
            .and(a("route").is_in([
                "/rpc/reserve_document",
                "/rpc/reserve_message_document",
                "/rpc/reserve_organisation_contract",
            ]))
            .or(internal
                .and(a("teacher"))
                .and(a("route").eq("/rpc/reserve_expense_receipt")))
            .or(a("internal")
                .and(eligible.clone())
                .and(a("route").eq("/rpc/reserve_course_chat_document")))
            .or(licensed
                .clone()
                .and(eligible.clone())
                .and(a("route").is_in([
                    "/rpc/reserve_learning_portfolio_evidence",
                    "/rpc/reserve_course_submission",
                    "/rpc/reserve_course_assignment_submission",
                    "/rpc/reserve_course_exam_submission",
                ])))
            .or(licensed.and(a("operational")).and(a("route").is_in([
                "/rpc/reserve_course_h5p_package",
                "/rpc/reserve_course_scorm_package",
            ])))
            .or(a("internal")
                .not()
                .and(a("licensed"))
                .and(eligible)
                .and(a("route").is_in([
                    "/rpc/reserve_academy_course_material",
                    "/rpc/reserve_academy_student_exam_pdf",
                    "/rpc/reserve_academy_answer_key_pdf",
                    "/rpc/reserve_academy_attendance_pdf",
                    "/rpc/reserve_academy_course_chat_file",
                ])));
        // Both projections are already restricted to the active caller. Share
        // them within this statement only, including when a write rechecks access.
        let rights = |name: &'static str, field: &'static str| {
            CommonTableExpression::new()
                .table_name(name)
                .materialized(true)
                .query(Query::select().column(field).from(("private", name)).take())
                .to_owned()
        };
        Query::select()
            .column(("a", Asterisk))
            .from_as("actor", "a")
            .and_where(scope)
            .with_cte(
                WithClause::new()
                    .cte(rights("reader_grants", "permission"))
                    .cte(rights("reader_roles", "role"))
                    .cte(
                        CommonTableExpression::new()
                            .table_name("actor")
                            .materialized(true)
                            .query(actor)
                            .to_owned(),
                    )
                    .to_owned(),
            )
            .take()
    }

    #[test]
    fn caller_grants_are_loaded_once_without_cross_request_caching() {
        let sql = reservation_actor().to_string(sea_query::PostgresQueryBuilder);
        for relation in ["reader_grants", "reader_roles"] {
            let source = format!(r#""private"."{relation}""#);
            assert_eq!(sql.matches(&source).count(), 1);
        }
        assert_eq!(sql.matches("MATERIALIZED").count(), 3);
        assert_eq!(sql.matches(r#"FROM "reader_grants""#).count(), 7);
        assert_eq!(sql.matches(r#"FROM "reader_roles""#).count(), 2);
    }

    pub(super) fn reservation_request() -> SelectStatement {
        Query::select()
            .column(("a", Asterisk))
            .expr_as(setting_uuid("luminovia.resv_owner"), "owner_id")
            .expr_as(setting("luminovia.resv_scope"), "scope")
            .expr_as(setting("luminovia.resv_kind"), "kind")
            .expr_as(setting_uuid("luminovia.resv_room"), "room_id")
            .expr_as(setting_uuid("luminovia.resv_job"), "job_id")
            .expr_as(setting_uuid("luminovia.resv_client"), "client_id")
            .expr_as(setting_uuid("luminovia.resv_replace"), "replace_id")
            .expr_as(setting_uuid("luminovia.resv_document"), "document_id")
            .expr_as(setting_uuid("luminovia.resv_version"), "new_version")
            .expr_as(
                Func::coalesce([
                    setting("luminovia.resv_message_only").eq("true"),
                    Expr::val(false),
                ]),
                "message_only",
            )
            .from_as(("private", "reservation_actor"), "a")
            .take()
    }

    pub(super) fn reservation_document_targets() -> SelectStatement {
        let replay = Query::select()
            .column(("v", "document_id"))
            .from_as(("private", "reservation_request"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "uploaded_by"))
                    .equals(("a", "id"))
                    .and(Expr::col(("v", "client_id")).equals(("a", "client_id"))),
            )
            .take();
        Query::select()
            .expr_as(a("replace_id"), "id")
            .from_as(("private", "reservation_request"), "a")
            .and_where(a("replace_id").is_not_null())
            .union(UnionType::Distinct, replay)
            .take()
    }
}
mod facts {
    use crate::commands::{setting_uuid, uid};
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{CrossJoin, InnerJoin, LeftJoin},
        Order, Query, SelectStatement,
    };

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn has(
        schema: &'static str,
        table: &'static str,
        alias: &'static str,
        condition: Expr,
    ) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as((schema, table), alias)
                .and_where(condition)
                .take(),
        )
    }
    fn fenced(id: Expr) -> Expr {
        has("private", "learning_file_fences", "f", c("f", "id").eq(id))
    }

    /// A negative answer rules out a replay without planning any access joins.
    /// The upload actor is always the authenticated caller, never the selected owner.
    pub(super) fn reservation_exists() -> SelectStatement {
        Query::select()
            .expr_as(
                has(
                    "public",
                    "document_versions",
                    "v",
                    c("v", "uploaded_by")
                        .eq(uid())
                        .and(c("v", "client_id").eq(setting_uuid("luminovia.resv_client"))),
                ),
                "present",
            )
            .take()
    }

    pub(super) fn reservation_prior() -> SelectStatement {
        // Both sets are bounded by the current request. Project their non-null
        // keys independently so replay does not plan correlated access subqueries.
        let room = Query::select()
            .column(("r", "id"))
            .from_as(("public", "chat_rooms"), "r")
            .join_as(
                InnerJoin,
                ("private", "reservation_room_access"),
                "visible",
                c("visible", "id").equals(("r", "id")),
            )
            .and_where(c("r", "kind").eq("participant_course"))
            .take();
        let own_room = c("a", "internal")
            .and(c("a", "participant"))
            .and(c("d", "uploaded_by").equals(("a", "id")))
            .and(c("d", "current_version_id").equals(("v", "id")))
            .and(c("v", "version").eq(1))
            .and(c("d", "scope").eq("room"))
            .and(c("d", "kind").eq("chat"))
            .and(c("d", "message_only"))
            .and(c("d", "room_id").is_not_null())
            .and(c("d", "room_id").in_subquery(room));
        let special = c("a", "kind")
            .is_in([
                "portfolio_evidence",
                "scorm_package",
                "h5p_package",
                "expense_receipt",
            ])
            .and(c("d", "kind").equals(("a", "kind")));
        let access = c("d", "id")
            .in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "reservation_document_access"))
                    .take(),
            )
            .or(c("d", "owner_id")
                .equals(("a", "id"))
                .and(c("d", "deleted_at").is_null())
                .and(fenced(c("d", "id")).not())
                .and(special.or(own_room)));
        Query::select()
            .expr_as(c("d", "id"), "document_id")
            .expr_as(c("v", "id"), "version_id")
            .columns([
                ("v", "version"),
                ("v", "object_path"),
                ("v", "status"),
                ("v", "original_name"),
                ("v", "mime_type"),
                ("v", "size_bytes"),
                ("d", "owner_id"),
                ("d", "kind"),
                ("d", "scope"),
                ("d", "room_id"),
                ("d", "job_id"),
                ("d", "message_only"),
            ])
            .expr_as(access, "accessible")
            .from_as(("private", "reservation_scope"), "a")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                c("v", "uploaded_by")
                    .equals(("a", "id"))
                    .and(c("v", "client_id").equals(("a", "client_id"))),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                c("d", "id").equals(("v", "document_id")),
            )
            .take()
    }

    #[test]
    fn replay_keeps_access_checks_bound_to_the_exact_actor_document_and_room() {
        let sql = reservation_prior().to_string(sea_query::PostgresQueryBuilder);
        for guard in [
            r#""v"."uploaded_by" = "a"."id""#,
            r#""v"."client_id" = "a"."client_id""#,
            r#""d"."id" IN (SELECT "id" FROM "private"."reservation_document_access""#,
            r#""d"."room_id" IS NOT NULL"#,
            r#""d"."room_id" IN (SELECT "r"."id""#,
            r#""private"."reservation_room_access""#,
            r#""r"."kind" = 'participant_course'"#,
            r#""private"."learning_file_fences""#,
        ] {
            assert!(sql.contains(guard), "{guard} missing from {sql}");
        }
    }

    #[test]
    fn reservation_probe_is_self_scoped_and_independent_of_access_joins() {
        let sql = reservation_exists().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.starts_with("SELECT EXISTS("), "{sql}");
        assert!(
            sql.contains(r#"FROM "public"."document_versions" AS "v""#),
            "{sql}"
        );
        assert!(
            sql.contains(r#""v"."uploaded_by" = (SELECT auth.uid())"#),
            "{sql}"
        );
        assert!(sql.contains(r#"AND "v"."client_id" = CAST(NULLIF(pg_catalog.current_setting('luminovia.resv_client', TRUE), '') AS uuid)"#), "{sql}");
        assert!(
            !sql.contains("JOIN") && !sql.contains("resv_owner"),
            "{sql}"
        );
    }

    pub(super) fn reservation_versions() -> SelectStatement {
        Query::select()
            .column(("v", "version"))
            .expr_as(
                has(
                    "private",
                    "organisation_contract_files",
                    "f",
                    c("f", "document_id").equals(("v", "document_id")),
                ),
                "contract_bound",
            )
            .from_as(("private", "reservation_scope"), "a")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                c("v", "document_id")
                    .equals(("a", "document_id"))
                    .and(c("v", "document_id").equals(("a", "replace_id"))),
            )
            .take()
    }

    pub(super) fn reservation_recent() -> SelectStatement {
        Query::select()
            .column(("v", "created_at"))
            .from_as(("private", "reservation_scope"), "a")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                c("v", "uploaded_by").equals(("a", "id")),
            )
            .order_by(("v", "created_at"), Order::Desc)
            .limit(10)
            .take()
    }

    pub(super) fn reservation_stored_sizes() -> SelectStatement {
        Query::select()
            .expr_as(c("v", "size_bytes").cast_as("bigint"), "size_bytes")
            .expr_as(
                c("d", "owner_id")
                    .is_not_null()
                    .and(c("d", "owner_id").equals(("a", "owner_id"))),
                "owned",
            )
            .from_as(("private", "reservation_scope"), "a")
            .join_as(
                CrossJoin,
                ("public", "document_versions"),
                "v",
                Expr::val(true),
            )
            .join_as(
                LeftJoin,
                ("public", "documents"),
                "d",
                c("d", "id").equals(("v", "document_id")),
            )
            .and_where(c("a", "owner_id").is_not_null())
            .take()
    }

    pub(super) fn reservation_usage() -> SelectStatement {
        let limit = Query::select()
            .expr(
                Func::cust("pg_catalog.jsonb_extract_path_text")
                    .arg(c("l", "terms"))
                    .arg("limits")
                    .arg("storage_bytes")
                    .cast_as("bigint"),
            )
            .from_as(("private", "installation_identity"), "i")
            .join_as(
                InnerJoin,
                ("private", "installation_verified_licence"),
                "l",
                c("l", "installation_id").equals(("i", "installation_id")),
            )
            .and_where(c("i", "singleton"))
            .and_where(c("i", "edition").ne("internal"))
            .take();
        let null = || Expr::val(None::<String>).cast_as("text");
        Query::select()
            .expr_as(null(), "owner_used")
            .expr_as(null(), "total_used")
            .expr_as(Expr::from(limit), "licensed_limit")
            .from_as(("private", "reservation_scope"), "a")
            .take()
    }

    pub(super) fn reservation_contract_prior() -> SelectStatement {
        let good = c("d", "kind")
            .eq("organisation_contract")
            .and(c("d", "current_version_id").equals(("p", "version_id")))
            .and(c("d", "deleted_at").is_null())
            .and(fenced(c("p", "document_id")).not());
        Query::select()
            .columns([
                ("p", "version_id"),
                ("x", "organisation_id"),
                ("x", "shared_with_company"),
                ("x", "expected_sha256"),
            ])
            .expr_as(good, "document_ok")
            .from_as(("private", "reservation_prior"), "p")
            .join_as(
                InnerJoin,
                ("private", "organisation_contract_files"),
                "x",
                c("x", "version_id")
                    .equals(("p", "version_id"))
                    .and(c("x", "document_id").equals(("p", "document_id"))),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                c("d", "id").equals(("p", "document_id")),
            )
            .and_where(has(
                "private",
                "reservation_scope",
                "a",
                c("a", "route").eq("/rpc/reserve_organisation_contract"),
            ))
            .take()
    }
}
mod write {
    //! Mutation views for bounded document reservation and upload operations.
    use crate::commands::{Commands, Definition, distinct, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, Query, SelectStatement, extension::postgres::PgExpr};
    use std::io::{self, Write};

    fn exists_from(
        schema: &'static str,
        table: &'static str,
        alias: &'static str,
    ) -> SelectStatement {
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
                        .and(
                            Expr::col(("user_roles", "role"))
                                .is_in(["lecturer", "senior_lecturer"]),
                        )
                        .or(Expr::col(("a", "kind"))
                            .eq("certificate")
                            .and(Expr::col(("a", "owner_id")).ne(Expr::col(("a", "id"))))
                            .and(
                                Expr::col(("user_roles", "user_id"))
                                    .equals(("a", "id"))
                                    .or(Expr::col(("user_roles", "user_id"))
                                        .equals(("a", "owner_id"))),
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
        let actor_permission =
            Expr::exists(exists_from("private", "reservation_actor", "a").take());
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
                .and_where(
                    Expr::col(("a", "document_id")).equals(("document_versions", "document_id")),
                )
                .and_where(Expr::col(("a", "new_version")).equals(("document_versions", "id")))
                .and_where(Expr::col(("a", "id")).equals(("document_versions", "uploaded_by")))
                .and_where(Expr::col(("a", "client_id")).equals(("document_versions", "client_id")))
                .and_where(
                    Expr::col(("documents", "mime_type"))
                        .equals(("document_versions", "mime_type")),
                )
                .and_where(
                    Expr::col(("documents", "size_bytes"))
                        .equals(("document_versions", "size_bytes")),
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
                    .and_where(
                        Expr::col(("a", "document_id")).equals(("audit_events", "resource_id")),
                    )
                    .and_where(
                        Expr::col(("a", "new_version"))
                            .cast_as("text")
                            .eq(Expr::col(("audit_events", "details"))
                                .cast_json_field("version_id")),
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
                    Expr::col(("o", "id"))
                        .equals(("organisation_contract_files", "organisation_id")),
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
                .and_where(
                    Expr::col(("learning_portfolio_uploads", "version_id")).equals(("v", "id")),
                )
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
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reservation_actor", actor::reservation_actor()),
    built_view!("reservation_request", actor::reservation_request()),
    built_view!(
        "reservation_document_targets",
        actor::reservation_document_targets()
    ),
    built_view!("reservation_room_access", access::reservation_room_access()),
    built_view!(
        "reservation_document_access",
        access::reservation_document_access()
    ),
    built_view!(
        "reservation_contract_target",
        access::reservation_contract_target()
    ),
    built_view!("reservation_scope", access::reservation_scope()),
    built_view!("reservation_room_target", access::reservation_room_target()),
    built_view!(
        "reservation_course_message_replacement",
        access::reservation_course_message_replacement()
    ),
    built_view!("reservation_exists", facts::reservation_exists()),
    built_view!("reservation_prior", facts::reservation_prior()),
    built_view!("reservation_versions", facts::reservation_versions()),
    built_view!("reservation_recent", facts::reservation_recent()),
    built_view!(
        "reservation_stored_sizes",
        facts::reservation_stored_sizes()
    ),
    built_view!("reservation_usage", facts::reservation_usage()),
    built_view!(
        "reservation_contract_prior",
        facts::reservation_contract_prior()
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)
}

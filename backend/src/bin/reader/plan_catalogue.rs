use super::{Projection, commands::Commands};
mod facts {
    //! Selected lecturer and idempotent course import facts.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn plan_cat_quote() -> SelectStatement {
        Query::select()
            .column(("p", "id"))
            .expr_as(Expr::col(("l", "version")).cast_as("int"), "version")
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "user_roles"), "u")
                        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                        .and_where(Expr::col(("u", "role")).eq("senior_lecturer"))
                        .take(),
                ),
                "senior",
            )
            .expr_as(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "company_lecturer_blocks"), "b")
                        .and_where(Expr::col(("b", "organisation_id")).equals(("a", "company")))
                        .and_where(Expr::col(("b", "lecturer_id")).equals(("p", "id")))
                        .and_where(Expr::col(("b", "blocked")))
                        .take(),
                ),
                "blocked",
            )
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_cat_actor"),
                "a",
                Expr::col(("a", "jobs")).and(Expr::col(("a", "courses"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "lecturer_compensation"),
                "l",
                Expr::col(("l", "user_id")).equals(("p", "id")),
            )
            .and_where(
                Expr::col(("p", "id")).eq(crate::commands::setting_uuid("luminovia.plan_lecturer")),
            )
            .and_where(Expr::col(("p", "active")))
            .take()
    }
    pub(super) fn plan_cat_previous() -> SelectStatement {
        let exists = |table: &'static str, field: &'static str| {
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", table), "x")
                    .and_where(Expr::col(("x", "id")).equals(("r", field)))
                    .take(),
            )
        };
        Query::select()
            .columns([("r", "request_digest"), ("r", "job_id")])
            .expr_as(
                Expr::col(("r", "template_id"))
                    .is_null()
                    .or(exists("course_templates", "template_id"))
                    .and(
                        Expr::col(("r", "course_run_id"))
                            .is_null()
                            .or(exists("course_runs", "course_run_id")),
                    )
                    .and(
                        Expr::col(("r", "job_id"))
                            .is_null()
                            .or(exists("jobs", "job_id")),
                    ),
                "available",
            )
            .columns([
                ("r", "template_id"),
                ("r", "course_run_id"),
                ("r", "published"),
            ])
            .expr_as(
                exists("course_templates", "template_id"),
                "template_present",
            )
            .expr_as(exists("course_runs", "course_run_id"), "run_present")
            .expr_as(exists("jobs", "job_id"), "job_present")
            .from_as(("private", "course_json_import_receipts"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_cat_actor"),
                "a",
                Expr::col(("a", "actor"))
                    .equals(("r", "actor_id"))
                    .and(Expr::col(("a", "request_id")).equals(("r", "request_id"))),
            )
            .and_where(
                Expr::col(("a", "management"))
                    .and(Expr::col(("a", "courses")))
                    .and(
                        Expr::col(("r", "job_id"))
                            .is_null()
                            .or(Expr::col(("a", "jobs"))),
                    ),
            )
            .take()
    }
    pub(super) fn plan_cat_assigned() -> SelectStatement {
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "course_run_id"),
                ("c", "lecturer_id"),
                ("p", "display_name"),
            ])
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id")).equals(("c", "lecturer_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "reader_job_owners"),
                "o",
                Expr::col(("o", "job_id")).equals(("j", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_cat_actor"),
                "a",
                Expr::col(("a", "company"))
                    .equals(("o", "organisation_id"))
                    .and(
                        Expr::col(("a", "management"))
                            .and(Expr::col(("a", "jobs")).and(Expr::col(("a", "courses")))),
                    ),
            )
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::col(("a", "request_id")).is_not_null())
            .take()
    }
}
mod import {
    use crate::commands::{Commands, member, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn exists(relation: (&'static str, &'static str), predicate: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(relation)
                .and_where(predicate)
                .take(),
        )
    }
    fn actor_gate() -> Expr {
        exists(
            ("private", "plan_cat_actor"),
            Expr::col("management")
                .and(Expr::col("courses"))
                .and(Expr::col("request_id").is_not_null()),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let runs = "plan_cat_runs";
        let versions = "plan_cat_versions";
        c.install_built(
            "plan_cat_",
            actor_gate(),
            &[
                (
                    "uploads",
                    "id,current_version_id,scope,job_id,client_id,uploaded_by",
                    "public.documents",
                    Expr::col("owner_id")
                        .eq(uid())
                        .and(Expr::col("status").eq("clean"))
                        .and(Expr::col("kind").eq("material"))
                        .and(Expr::col("deleted_at").is_null())
                        .and(
                            Expr::col("scope")
                                .eq("personal")
                                .and(Expr::col("job_id").is_null())
                                .or(Expr::col("scope")
                                    .is_in(["job_before", "job_after"])
                                    .and(member("job_id", "plan_cat_job", "id"))),
                        ),
                    "select,update(scope,job_id)",
                ),
                (
                    "versions",
                    "id,document_id,client_id,original_name,mime_type,sha256,size_bytes,version",
                    "public.document_versions",
                    crate::portable::import_version(),
                    "select,update(id)",
                ),
                (
                    "staged",
                    "id",
                    "public.document_versions",
                    Expr::col("uploaded_by")
                        .eq(uid())
                        .and(Expr::col("version").eq(1))
                        .and(
                            Expr::exists(
                                Query::select()
                                    .expr(Expr::val(1))
                                    .from_as(("public", "document_versions"), "other")
                                    .and_where(
                                        Expr::col(("other", "document_id"))
                                            .equals(("document_versions", "document_id")),
                                    )
                                    .and_where(
                                        Expr::col(("other", "id"))
                                            .ne(Expr::col(("document_versions", "id"))),
                                    )
                                    .take(),
                            )
                            .not(),
                        )
                        .and(
                            exists(
                                ("private", "course_resources"),
                                Expr::col("version_id").equals(("document_versions", "id")),
                            )
                            .not(),
                        ),
                    "select",
                ),
                (
                    "resources",
                    "id,run_id,version_id,audience,category,created_by,ownership_kind",
                    "private.course_resources",
                    Expr::col("created_by")
                        .eq(uid())
                        .and(Expr::col("ownership_kind").eq("staff"))
                        .and(member("version_id", versions, "id"))
                        .and(member("run_id", runs, "id"))
                        .and(
                            Expr::col("category").eq("material").or(exists(
                                ("private", "company_premium_settings"),
                                Expr::col("enabled").and(Expr::col("activation")).and(
                                    Expr::col("organisation_id")
                                        .eq(scalar_field("plan_cat_actor", "company")),
                                ),
                            )),
                        ),
                    "select,insert(run_id,version_id,audience,category,created_by,ownership_kind)",
                ),
                (
                    "files_audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").eq("course.resource_share"))
                        .and(member("resource_id", "plan_cat_resources", "id")),
                    "insert",
                ),
            ],
        )?;

        let quote = "plan_cat_quote";
        let company = scalar_field("plan_cat_actor", "company");
        let job = scalar_field("plan_cat_actor", "job");
        let scoped_job = Expr::col("job_id").in_subquery(
            Query::select()
                .column("id")
                .from(("private", "plan_cat_records"))
                .and_where(Expr::col("id").eq(job))
                .take(),
        );
        // Internal records carry no personal payout. The separate revenue
        // ledger owns the platform price, even when the lecturer is an admin.
        let no_payout = Expr::col("amount")
            .eq(0)
            .and(Expr::col("total_amount").eq(0))
            .and(Expr::col("currency").eq("EUR"))
            .and(Expr::col("rate_unit").eq("fixed_total"));
        c.install_built(
        "plan_cat_",
        exists(
            ("private", "plan_cat_actor"),
            Expr::col("management")
                .and(Expr::col("jobs"))
                .and(Expr::col("courses")),
        ),
        &[
            (
                "roster",
                "lecturer_id",
                "private.company_lecturers",
                Expr::col("organisation_id")
                    .eq(company)
                    .and(member("lecturer_id", quote, "id")),
                "select",
            ),
            (
                "contracts",
                "id,user_id,version,parent_contract_id,effective_from,expires_at,revoked_at,status",
                "public.contracts",
                member("user_id", quote, "id"),
                "select",
            ),
            (
                "exempt",
                "lecturer_id",
                "private.lecturer_takeover_exemptions",
                member("lecturer_id", quote, "id"),
                "select",
            ),
            (
                "cv",
                "owner_id",
                "public.documents",
                member("owner_id", quote, "id")
                    .and(Expr::col("kind").eq("cv"))
                    .and(Expr::col("scope").eq("personal"))
                    .and(Expr::col("status").eq("clean"))
                    .and(Expr::col("deleted_at").is_null())
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("public", "document_versions"), "v")
                            .and_where(
                                Expr::col(("v", "id")).equals(("documents", "current_version_id")),
                            )
                            .and_where(Expr::col(("v", "document_id")).equals(("documents", "id")))
                            .and_where(Expr::col(("v", "status")).eq("clean"))
                            .take(),
                    )),
                "select",
            ),
            (
                "events",
                "starts_at,ends_at",
                "public.personal_events",
                member("user_id", quote, "id"),
                "select",
            ),
            (
                "records",
                "id,course_run_id,title,description,customer_name,delivery_type,\
                location,time_zone,status,amount,currency,rate_unit,total_amount,\
                terms,terms_version,requires_contract,created_by,company_internal",
                "public.jobs",
                member("course_run_id", runs, "id")
                    .and(Expr::col("created_by").eq(uid()))
                    .and(Expr::col("status").eq("filled"))
                    .and(Expr::col("company_internal"))
                    .and(no_payout.clone())
                    .and(Expr::col("requires_contract").eq(false)),
                "select,insert(course_run_id,title,description,customer_name,delivery_type,\
                location,time_zone,status,amount,currency,rate_unit,total_amount,\
                terms,requires_contract,created_by,company_internal)",
            ),
            (
                "slots",
                "job_id,course_session_id,starts_at,ends_at",
                "public.job_sessions",
                scoped_job
                    .clone()
                    .and(member("course_session_id", "plan_cat_sessions", "id")),
                "select,insert",
            ),
            (
                "requirements",
                "job_id,topic_id",
                "public.job_requirements",
                scoped_job
                    .clone()
                    .and(member("topic_id", "plan_cat_topics", "id")),
                "insert",
            ),
            (
                "claims",
                "id,job_id,lecturer_id,idempotency_key,amount,total_amount,currency,\
                rate_unit,terms,terms_version",
                "public.job_claims",
                scoped_job
                    .and(member("lecturer_id", quote, "id"))
                    .and(no_payout),
                "select,insert(job_id,lecturer_id,idempotency_key,amount,total_amount,\
                currency,rate_unit,terms,terms_version)",
            ),
            (
                "assignments",
                "claim_id,lecturer_id,starts_at,ends_at",
                "public.assignment_sessions",
                member("claim_id", "plan_cat_claims", "id").and(member("lecturer_id", quote, "id")),
                "insert",
            ),
            (
                "record_audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(Expr::col("action").eq("course.json.staffing_recorded"))
                    .and(member("resource_id", "plan_cat_claims", "id")),
                "insert",
            ),
        ],
    )
    }
}
mod scope {
    //! Actor and planning scope projections.
    use crate::commands::{path, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    use crate::reader_scope::grant;

    fn management() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").is_in(["admin", "management"]))
                .take(),
        )
    }

    pub(super) fn plan_cat_actor() -> SelectStatement {
        Query::select()
            .expr_as(uid(), "actor")
            .expr_as(grant("jobs.manage"), "jobs")
            .expr_as(grant("courses.manage"), "courses")
            .expr_as(grant("organisations.manage"), "companies")
            .expr_as(management(), "management")
            .expr_as(setting_uuid("luminovia.plan_company"), "company")
            .expr_as(setting_uuid("luminovia.plan_job"), "job")
            .expr_as(setting_uuid("luminovia.plan_key"), "request_id")
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").eq("internal"))
            .and_where(path().eq("/rpc/platform_json_plan"))
            .and_where(crate::plan::authorized_role())
            .take()
    }

    pub(super) fn plan_cat_job() -> SelectStatement {
        let commissioned = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "job_commission_offers"), "o")
                .and_where(Expr::col(("o", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("o", "pricing_mode")).eq("role_split"))
                .take(),
        );
        let owner = Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_job_owners"), "x")
                .and_where(Expr::col(("x", "job_id")).equals(("j", "id")))
                .and_where(Expr::col(("x", "organisation_id")).equals(("a", "company")))
                .take(),
        );
        Query::select()
            .columns([
                ("j", "id"),
                ("j", "status"),
                ("j", "delivery_type"),
                ("j", "lifecycle_version"),
                ("j", "terms_version"),
            ])
            .expr_as(commissioned, "commissioned")
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_cat_actor"),
                "a",
                Expr::col(("a", "jobs"))
                    .and(Expr::col(("j", "id")).equals(("a", "job")))
                    .and(owner),
            )
            .take()
    }

    pub(super) fn plan_cat_busy() -> SelectStatement {
        Query::select()
            .column(("j", "course_run_id"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "plan_cat_actor"),
                "a",
                Expr::col(("a", "jobs")).and(Expr::col(("a", "courses"))),
            )
            .and_where(Expr::col(("j", "course_run_id")).eq(setting_uuid("luminovia.plan_run")))
            .and_where(Expr::col(("j", "status")).is_in(["draft", "published", "filled"]))
            .take()
    }
}
mod write {
    use crate::commands::{Commands, distinct, member, scalar_field, setting_uuid, uid};
    use sea_query::{BinOper, Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
    fn actor_rows() -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "plan_cat_actor"))
            .take()
    }
    fn courses() -> Expr {
        Expr::col("courses")
    }
    fn actor(field: &'static str, filter: Option<Expr>) -> Expr {
        let mut q = Query::select();
        q.column(field).from(("private", "plan_cat_actor"));
        if let Some(filter) = filter {
            q.and_where(filter);
        }
        Expr::from(q)
    }
    fn actor_expr(expr: Expr) -> Expr {
        Expr::from(
            Query::select()
                .expr(expr)
                .from(("private", "plan_cat_actor"))
                .take(),
        )
    }
    fn receipt_col(name: &'static str) -> Expr {
        Expr::col(("course_json_import_receipts", name))
    }
    fn owned_receipt_link(table: &'static str, key: &'static str, owner: &'static str) -> Expr {
        receipt_col(key).is_null().or(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", table), "x")
                .and_where(Expr::col(("x", "id")).eq(receipt_col(key)))
                .and_where(Expr::col(("x", owner)).eq(scalar_field("plan_cat_actor", "company")))
                .take(),
        ))
    }
    fn receipt() -> Expr {
        Expr::col("actor_id")
            .eq(uid())
            .and(
                Expr::col("request_id").eq(actor(
                    "request_id",
                    Some(
                        courses()
                            .and(Expr::col("jobs"))
                            .and(Expr::col("management")),
                    ),
                )),
            )
            .and(member("job_id", "plan_cat_job", "id"))
            .and(owned_receipt_link(
                "course_templates",
                "template_id",
                "owner_organisation_id",
            ))
            .and(owned_receipt_link(
                "course_runs",
                "course_run_id",
                "organisation_id",
            ))
    }
    fn draft_receipt() -> Expr {
        let run = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_runs"), "r")
            .and_where(Expr::col(("r", "id")).eq(receipt_col("course_run_id")))
            .and_where(Expr::col(("r", "template_id")).equals(("t", "id")))
            .and_where(
                distinct(
                    Expr::col(("r", "organisation_id")),
                    Expr::col(("a", "company")),
                )
                .not(),
            )
            .and_where(Expr::col(("r", "published")).not())
            .take();
        let template = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "plan_cat_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).eq(receipt_col("template_id")).and(
                    distinct(
                        Expr::col(("t", "owner_organisation_id")),
                        Expr::col(("a", "company")),
                    )
                    .not(),
                ),
            )
            .and_where(Expr::col(("a", "courses")))
            .and_where(Expr::col(("a", "management")))
            .and_where(Expr::col(("a", "request_id")).eq(receipt_col("request_id")))
            .and_where(receipt_col("course_run_id").is_null().or(Expr::exists(run)))
            .take();
        Expr::col("actor_id")
            .eq(uid())
            .and(Expr::col("job_id").is_null())
            .and(Expr::col("published").binary(BinOper::Is, Expr::val(false)))
            .and(Expr::exists(template))
    }
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "plan_cat_",
            Expr::exists(actor_rows()),
            &[
                (
                    "account",
                    "id",
                    "public.profiles",
                    Expr::col("active").and(Expr::col("id").eq(uid())),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "role,user_id",
                    "public.user_roles",
                    Expr::col("user_id").eq(uid()),
                    "select,update(user_id)",
                ),
                (
                    "company",
                    "id,name",
                    "public.organisations",
                    Expr::col("archived_at")
                        .is_null()
                        .and(Expr::col("id").eq(actor("company", Some(courses())))),
                    "select,update(id)",
                ),
                (
                    "templates",
                    "id,title,description",
                    "public.course_templates",
                    Expr::col("archived_at")
                        .is_null()
                        .and(scalar_field("plan_cat_actor", "courses")),
                    "select,update(id)",
                ),
                (
                    "runs",
                    "id,template_id,delivery_type,venue,time_zone,published",
                    "public.course_runs",
                    Expr::col("archived_at")
                        .is_null()
                        .and(Expr::exists(
                            actor_rows()
                                .and_where(courses())
                                .and_where(Expr::col("jobs").or(Expr::col("management")))
                                .and_where(
                                    distinct(
                                        Expr::col(("course_runs", "organisation_id")),
                                        Expr::col("company"),
                                    )
                                    .not(),
                                )
                                .take(),
                        ))
                        .and(Expr::col("id").eq(setting_uuid("luminovia.plan_run"))),
                    "select,update(id,published)",
                ),
                (
                    "sessions",
                    "id,course_run_id,starts_at,ends_at",
                    "public.course_sessions",
                    member("course_run_id", "plan_cat_runs", "id"),
                    "select",
                ),
                (
                    "staffing",
                    "transaction_id,course_run_id,lecturer_id",
                    "private.course_json_staffing_context",
                    Expr::col("transaction_id")
                        .eq(Func::cust("pg_current_xact_id_if_assigned"))
                        .and(member("course_run_id", "plan_cat_runs", "id"))
                        .and(member("lecturer_id", "plan_cat_quote", "id")),
                    "select,insert,delete",
                ),
                (
                    "topics",
                    "id,kind,label_de,label_en",
                    "public.topics",
                    Expr::col("archived_at").is_null().and(actor_expr(
                        courses().and(Expr::col("jobs").or(Expr::col("management"))),
                    )),
                    "select,update(id)",
                ),
                (
                    "lecturers",
                    "id,display_name",
                    "public.profiles",
                    Expr::col("active")
                        .and(Expr::exists(
                            Query::select()
                                .expr(Expr::val(1))
                                .from_as(("public", "user_roles"), "r")
                                .and_where(Expr::col(("r", "user_id")).equals(("profiles", "id")))
                                .and_where(
                                    Expr::col(("r", "role")).is_in(["lecturer", "senior_lecturer"]),
                                )
                                .take(),
                        ))
                        .and(actor_expr(courses().and(Expr::col("jobs")))),
                    "select,update(id)",
                ),
                (
                    "receipts",
                    "actor_id,request_id,request_digest,template_id,course_run_id,job_id,published",
                    "private.course_json_import_receipts",
                    receipt(),
                    "insert",
                ),
                (
                    "draft_receipts",
                    "actor_id,request_id,request_digest,template_id,course_run_id,job_id,published",
                    "private.course_json_import_receipts",
                    draft_receipt(),
                    "insert",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").eq("course.json.imported"))
                        .and(
                            Expr::col("resource_id").in_subquery(
                                Query::select()
                                    .expr(Func::coalesce([
                                        Expr::col("job_id"),
                                        Expr::col("course_run_id"),
                                        Expr::col("template_id"),
                                    ]))
                                    .from(("private", "plan_cat_previous"))
                                    .and_where(Expr::col("available"))
                                    .take(),
                            ),
                        ),
                    "insert",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("plan_cat_actor", scope::plan_cat_actor()),
    built_view!("plan_cat_job", scope::plan_cat_job()),
    built_view!("plan_cat_busy", scope::plan_cat_busy()),
    built_view!("plan_cat_quote", facts::plan_cat_quote()),
    built_view!("plan_cat_previous", facts::plan_cat_previous()),
    built_view!("plan_cat_assigned", facts::plan_cat_assigned()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write::commands(c)?;
    import::commands(c)
}

#[test]
fn import_receipt_writes_scope_drafts_and_recorded_jobs_separately() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("plan_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    let body = |view| {
        sql.split_once(&format!("create or replace view private.{view} "))
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0
    };
    let recorded = body("plan_cat_receipts");
    assert!(recorded.contains(r#""private"."plan_cat_job""#));
    assert!(recorded.contains(r#""owner_organisation_id""#));
    let draft = body("plan_cat_draft_receipts");
    assert!(draft.contains(r#""job_id" IS NULL"#));
    assert!(draft.contains(r#""r"."template_id" = "t"."id""#));
    assert!(draft.contains(r#"NOT "r"."published""#));
}

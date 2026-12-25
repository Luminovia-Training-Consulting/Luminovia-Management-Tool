use super::{Projection, commands::Commands};
mod evidence {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn receivable_numbers() -> SelectStatement {
        Query::select()
            .column(("i", "number"))
            .from_as(("private", "accounting_customer_invoices"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "receivable_actor"),
                "a",
                Expr::col(("a", "org")).equals(("i", "organisation_id")),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/submit_company_invoice_intake"))
            .take()
    }
    pub(super) fn receivable_original() -> SelectStatement {
        Query::select()
            .column(("i", "document_sha256"))
            .from_as(("private", "accounting_customer_invoices"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_invoices"),
                "x",
                Expr::col(("x", "organisation_id")).equals(("i", "organisation_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "receivable_actor"),
                "a",
                Expr::col(("a", "key")).equals(("x", "id")),
            )
            .and_where(Expr::col(("a", "route")).eq("/rpc/register_customer_credit_note"))
            .take()
    }
    pub(super) fn receivable_proof() -> SelectStatement {
        let anti = |schema: &'static str,
                    table: &'static str,
                    alias: &'static str,
                    field: &'static str,
                    outer: Expr| {
            Expr::not(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as((schema, table), alias)
                    .and_where(Expr::col((alias, field)).eq(outer))
                    .take(),
            ))
        };
        let single_version = Expr::not(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("public", "document_versions"), "u")
                .and_where(Expr::col(("u", "document_id")).equals(("d", "id")))
                .and_where(Expr::col(("u", "id")).ne(Expr::col(("v", "id"))))
                .take(),
        ));
        let intake = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_invoice_intakes"), "i")
            .and_where(Expr::col(("i", "id")).equals(("a", "key")))
            .and_where(Expr::col(("i", "status")).eq("approving"))
            .and_where(Expr::col(("i", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("i", "document_version_id")).equals(("v", "id")))
            .take();
        let credit_note = Expr::col(("a", "route")).eq("/rpc/register_customer_credit_note");
        // A credit note cannot reuse another workflow's supporting document.
        let unlinked = [
            ("public", "invoices", "document_version_id"),
            ("public", "contracts", "document_version_id"),
            ("private", "qualification_evidence", "document_version_id"),
            ("private", "course_exam_documents", "version_id"),
            ("private", "course_attendance_evidence", "version_id"),
        ]
        .into_iter()
        .fold(
            Expr::not(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "messages"), "m")
                    .and_where(Expr::col(("m", "document_id")).equals(("d", "id")))
                    .and_where(Expr::col(("m", "deleted_at")).is_null())
                    .take(),
            )),
            |allowed, (schema, table, field)| {
                allowed.and(anti(
                    schema,
                    table,
                    "related",
                    field,
                    Expr::col(("v", "id")),
                ))
            },
        );
        Query::select()
            .columns([("d", "id")])
            .expr_as(Expr::col(("v", "id")), "version_id")
            .column(("v", "sha256"))
            .from_as(("private", "receivable_actor"), "a")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("a", "version_key")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                    .and(Expr::col(("d", "unfenced")).eq(true)),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "meta",
                Expr::col(("meta", "id")).equals(("d", "id")),
            )
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
            .and_where(Expr::col(("v", "sha256")).is_not_null())
            .and_where(single_version)
            .and_where(anti(
                "private",
                "course_resources",
                "x",
                "version_id",
                Expr::col(("v", "id")),
            ))
            .and_where(anti(
                "private",
                "wiki_revision_attachments",
                "x",
                "version_id",
                Expr::col(("v", "id")),
            ))
            .and_where(
                Expr::col(("a", "route"))
                    .eq("/rpc/review_company_invoice_intake")
                    .and(Expr::exists(intake))
                    .or(Expr::col(("a", "route"))
                        .is_in([
                            "/rpc/register_customer_invoice",
                            "/rpc/register_customer_credit_note",
                            "/rpc/submit_company_invoice_intake",
                        ])
                        .and(Expr::col(("d", "owner_id")).equals(("a", "id")))
                        .and(Expr::col(("d", "uploaded_by")).equals(("a", "id")))),
            )
            .and_where(
                Expr::not(credit_note).or(Expr::col(("v", "uploaded_by"))
                    .equals(("a", "id"))
                    .and(Expr::col(("meta", "mime_type")).eq("application/pdf"))
                    .and(unlinked)),
            )
            .take()
    }
}
mod intakes {
    //! Company invoice intake and linked claim projections.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn receivable_replacements() -> SelectStatement {
        Query::select()
            .column(("l", "claim_id"))
            .expr_as(Expr::col(("b", "claim_id")), "other")
            .expr_as(Expr::col(("l", "accepted_at")), "first_at")
            .expr_as(Expr::col(("b", "accepted_at")), "second_at")
            .expr_as(Expr::col(("s", "claim_id")), "source")
            .columns([("s", "starts_at"), ("s", "released_at")])
            .from_as(("private", "receivable_ledger"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("private", "claim_revenue_ledger"),
                "b",
                Expr::col(("b", "job_id"))
                    .equals(("l", "job_id"))
                    .and(Expr::col(("l", "claim_id")).ne(Expr::col(("b", "claim_id")))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .is_in([Expr::col(("l", "claim_id")), Expr::col(("b", "claim_id"))])
                    .and(Expr::col(("c", "status")).eq("cancelled")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                Expr::col(("s", "claim_id")).equals(("c", "id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "receivable_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("l", "capacity")).eq(1))
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "accounting_customer_items"), "i")
                        .and_where(Expr::col(("i", "claim_id")).equals(("b", "claim_id")))
                        .take(),
                )
                .or(Expr::col(("a", "route"))
                    .is_in([
                        "/rpc/register_customer_invoice",
                        "/rpc/submit_company_invoice_intake",
                        "/rpc/review_company_invoice_intake",
                    ])
                    .and(Expr::col(("b", "claim_id")).eq(
                        sea_query::extension::postgres::PgFunc::any(Expr::col(("a", "selected"))),
                    ))),
            )
            .take()
    }

    pub(super) fn receivable_intakes() -> SelectStatement {
        let route = Expr::col(("a", "route"));
        Query::select()
            .columns([("i", "id"), ("i", "organisation_id")])
            .expr_as(Expr::col(("o", "name")), "organisation_name")
            .columns([
                ("i", "number"),
                ("i", "issued_on"),
                ("i", "due_on"),
                ("i", "currency"),
            ])
            .expr_as(
                Expr::col(("i", "total_amount")).cast_as("text"),
                "total_amount",
            )
            .expr_as(
                Expr::col(("i", "accepted_amount")).cast_as("text"),
                "accepted_amount",
            )
            .columns([
                ("i", "difference_reason"),
                ("i", "review_reason"),
                ("i", "document_id"),
                ("i", "document_version_id"),
            ])
            .expr_as(Expr::col(("v", "original_name")), "pdf_name")
            .columns([
                ("i", "status"),
                ("i", "version"),
                ("i", "submitted_at"),
                ("i", "reviewed_at"),
                ("i", "invoice_id"),
            ])
            .from_as(("private", "company_invoice_intakes"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("i", "organisation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("i", "document_version_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "receivable_actor"),
                "a",
                Expr::val(true),
            )
            .and_where(Expr::col(("i", "status")).ne("approving"))
            .and_where(
                route
                    .clone()
                    .eq("/rpc/company_invoice_intakes")
                    .and(
                        Expr::col(("a", "org"))
                            .equals(("i", "organisation_id"))
                            .or(Expr::col(("a", "org"))
                                .is_null()
                                .and(Expr::col(("a", "reviewer")))),
                    )
                    .or(route
                        .clone()
                        .eq("/rpc/submit_company_invoice_intake")
                        .and(Expr::col(("i", "submitted_by")).equals(("a", "id")))
                        .and(Expr::col(("i", "organisation_id")).equals(("a", "org"))))
                    .or(route
                        .eq("/rpc/review_company_invoice_intake")
                        .and(Expr::col(("i", "id")).equals(("a", "key")))),
            )
            .take()
    }

    pub(super) fn receivable_pending() -> SelectStatement {
        Query::select()
            .columns([
                ("r", "intake_id"),
                ("r", "claim_id"),
                ("l", "job_id"),
                ("j", "title"),
            ])
            .expr_as(
                Expr::col(("l", "gross_total_amount")).cast_as("text"),
                "accepted_charge",
            )
            .from_as(("private", "receivable_intakes"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_invoice_intake_claims"),
                "r",
                Expr::col(("r", "intake_id")).equals(("i", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "claim_revenue_ledger"),
                "l",
                Expr::col(("l", "claim_id")).equals(("r", "claim_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("l", "job_id")),
            )
            .and_where(Expr::col(("i", "status")).eq("pending"))
            .take()
    }

    pub(super) fn receivable_approved() -> SelectStatement {
        Query::select()
            .columns([("i", "id"), ("x", "claim_references")])
            .from_as(("private", "receivable_intakes"), "i")
            .join_as(
                JoinType::InnerJoin,
                ("private", "accounting_customer_invoices"),
                "x",
                Expr::col(("x", "id")).equals(("i", "invoice_id")),
            )
            .and_where(Expr::col(("i", "status")).eq("approved"))
            .take()
    }
}
mod scope {
    //! Actor, ledger, and released-claim projections for customer receivables.
    use crate::commands::{path, setting_uuid, setting_uuid_array};
    use crate::reader_scope::grant;
    use sea_query::extension::postgres::PgFunc;
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn management() -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "reader_roles"))
                .and_where(Expr::col("role").eq("management"))
                .take(),
        )
        .and(grant("organisations.manage"))
    }

    pub(super) fn receivable_actor() -> SelectStatement {
        let jobs_review = Expr::col(("a", "jobs")).and(management());
        let reviewer = Expr::col(("a", "gross")).or(jobs_review);
        let gross_routes = Expr::col(("k", "route")).is_in([
            "/rpc/accounting_customer_claims",
            "/rpc/register_customer_invoice",
            "/rpc/register_customer_credit_note",
            "/rpc/record_customer_invoice_payment",
            "/rpc/reverse_customer_invoice_payment",
            "/rpc/record_customer_invoice_refund",
            "/rpc/reverse_customer_invoice_refund",
            "/rpc/apply_customer_invoice_credit_note",
            "/rpc/reverse_customer_invoice_credit_note",
        ]);
        let intake_routes = Expr::col(("k", "route")).eq("/rpc/company_invoice_intakes");
        let intake_member = Expr::col(("k", "org")).in_subquery(
            Query::select()
                .column("organisation_id")
                .from(("private", "dashboard_memberships"))
                .take(),
        );
        let review_routes = Expr::col(("k", "route")).is_in([
            "/rpc/company_invoice_intakes",
            "/rpc/review_company_invoice_intake",
        ]);
        Query::select()
            .columns([("a", "id"), ("a", "gross")])
            .columns([
                ("k", "org"),
                ("k", "key"),
                ("k", "route"),
                ("k", "version_key"),
                ("k", "selected"),
            ])
            .expr_as(reviewer.clone(), "reviewer")
            .from_as(("private", "analytics_actor"), "a")
            .join_subquery(
                JoinType::InnerJoin,
                Query::select()
                    .expr_as(path(), "route")
                    .expr_as(setting_uuid("luminovia.bill_org"), "org")
                    .expr_as(setting_uuid("luminovia.bill_key"), "key")
                    .expr_as(setting_uuid("luminovia.bill_version"), "version_key")
                    .expr_as(setting_uuid_array("luminovia.bill_selected"), "selected")
                    .take(),
                "k",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "gross"))
                    .and(gross_routes)
                    .or(intake_routes.and(intake_member))
                    .or(review_routes.and(reviewer)),
            )
            .take()
    }

    pub(super) fn receivable_ledger() -> SelectStatement {
        let route = Expr::col(("a", "route"));
        let selected = Expr::col(("l", "claim_id")).eq(PgFunc::any(Expr::col(("a", "selected"))));
        let review_intake = route
            .clone()
            .eq("/rpc/review_company_invoice_intake")
            .and(Expr::col(("r", "intake_id")).equals(("a", "key")));
        let selection_routes = route.eq("/rpc/register_customer_invoice").or(review_intake);
        Query::select()
            .columns([
                ("l", "claim_id"),
                ("l", "job_id"),
                ("j", "title"),
                ("l", "organisation_id"),
            ])
            .expr_as(Expr::col(("o", "name")), "organisation_name")
            .columns([
                ("l", "currency"),
                ("l", "gross_total_amount"),
                ("l", "accepted_at"),
                ("j", "capacity"),
            ])
            .expr_as(Expr::col(("x", "claim_id")).is_not_null(), "billed")
            .expr_as(Expr::col(("r", "intake_id")), "reserved")
            .from_as(("private", "claim_revenue_ledger"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("l", "job_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("l", "organisation_id")),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "receivable_actor"),
                "a",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "accounting_customer_items"),
                "x",
                Expr::col(("x", "claim_id")).equals(("l", "claim_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "company_invoice_intake_claims"),
                "r",
                Expr::col(("r", "claim_id")).equals(("l", "claim_id")),
            )
            .and_where(
                Expr::col(("a", "route"))
                    .eq("/rpc/accounting_customer_claims")
                    .or(selected.and(selection_routes)),
            )
            .take()
    }

    pub(super) fn receivable_releases() -> SelectStatement {
        Query::select()
            .columns([("d", "source_claim_id"), ("d", "released_gross")])
            .from_as(("private", "emergency_assignment_days"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "receivable_ledger"),
                "l",
                Expr::col(("l", "claim_id")).equals(("d", "source_claim_id")),
            )
            .take()
    }
}
mod write_mutate {
    use crate::commands::{Commands, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};
    fn actor_route(routes: &[&str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "receivable_actor"))
                .and_where(Expr::col("route").is_in(routes.iter().copied()))
                .take(),
        )
    }
    fn route_field(field: &'static str, route: &'static str) -> Expr {
        Expr::from(
            Query::select()
                .column(field)
                .from(("private", "receivable_actor"))
                .and_where(Expr::col("route").eq(route))
                .take(),
        )
    }
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "receivable_",
            actor_route(&[
                "/rpc/register_customer_invoice",
                "/rpc/register_customer_credit_note",
                "/rpc/submit_company_invoice_intake",
                "/rpc/review_company_invoice_intake",
            ]),
            &[
                (
                    "jobs",
                    "id",
                    "public.jobs",
                    member("id", "receivable_ledger", "job_id"),
                    "select,update(id)",
                ),
                (
                    "claims",
                    "id",
                    "public.job_claims",
                    member("id", "receivable_ledger", "claim_id"),
                    "select,update(id)",
                ),
                (
                    "documents",
                    "id",
                    "public.documents",
                    member("id", "receivable_proof", "id"),
                    "select,update(id)",
                ),
                (
                    "versions",
                    "id",
                    "public.document_versions",
                    member("id", "receivable_proof", "version_id"),
                    "select,update(id)",
                ),
                (
                    "classify",
                    "id,kind",
                    "public.documents",
                    member("id", "receivable_proof", "id")
                        .and(path().ne("/rpc/submit_company_invoice_intake")),
                    "select,update(kind)",
                ),
            ],
        )?;
        c.install_built("receivable_", actor_route(&["/rpc/register_customer_invoice","/rpc/review_company_invoice_intake"]), &[
("new","id,organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256","private.accounting_customer_invoices",Expr::col("registered_by").eq(uid()).and(Expr::col("document_version_id").eq(scalar_field("receivable_actor","version_key"))),"select(id),insert(organisation_id,registered_by,number,issued_on,due_on,currency,total_amount,accepted_charge_total,difference_reason,claim_references,document_id,document_version_id,document_sha256)"),
("items","claim_id,invoice_id","private.accounting_customer_items",member("claim_id","receivable_ledger","claim_id").and(member("invoice_id","receivable_new","id")),"insert"),
])?;
        c.install_built(
        "receivable_",
        actor_route(&[
            "/rpc/submit_company_invoice_intake",
            "/rpc/review_company_invoice_intake",
        ]),
        &[
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").eq(scalar_field("receivable_actor", "org"))),
                "select,update(id)",
            ),
            (
                "membership",
                "organisation_id",
                "public.client_organisation_memberships",
                Expr::col("user_id").eq(uid()).and(
                    Expr::col("removed_at").is_null().and(
                        Expr::col("organisation_id")
                            .eq(route_field("org", "/rpc/submit_company_invoice_intake")),
                    ),
                ),
                "select,update(organisation_id)",
            ),
            (
                "submissions",
                "id,organisation_id,submitted_by,submission_key,submission_fingerprint,\
                number,issued_on,due_on,currency,total_amount,accepted_amount,difference_reason,\
                document_id,document_version_id",
                "private.company_invoice_intakes",
                Expr::col("submitted_by").eq(uid()).and(
                    Expr::col("organisation_id")
                        .eq(route_field("org", "/rpc/submit_company_invoice_intake")),
                ),
                "select,insert(organisation_id,submitted_by,submission_key,submission_fingerprint,\
                number,issued_on,due_on,currency,total_amount,accepted_amount,difference_reason,\
                document_id,document_version_id)",
            ),
            (
                "reserve",
                "claim_id,intake_id",
                "private.company_invoice_intake_claims",
                member("claim_id", "receivable_ledger", "claim_id").and(member(
                    "intake_id",
                    "receivable_submissions",
                    "id",
                )),
                "insert",
            ),
            (
                "review",
                "id,organisation_id,version,status,number,issued_on,due_on,currency,\
                total_amount,accepted_amount,document_id,document_version_id,reviewed_at,\
                reviewed_by,review_key,review_fingerprint,review_reason,invoice_id",
                "private.company_invoice_intakes",
                Expr::col("id").eq(route_field("key", "/rpc/review_company_invoice_intake")),
                "select,update(version,status,document_id,document_version_id,reviewed_at,\
                reviewed_by,review_key,review_fingerprint,review_reason,invoice_id)",
            ),
            (
                "release",
                "claim_id,intake_id",
                "private.company_invoice_intake_claims",
                Expr::col("intake_id").eq(route_field("key", "/rpc/review_company_invoice_intake")),
                "select,delete",
            ),
        ],
    )
    }
}
mod write_read {
    use crate::commands::{Commands, member, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn actor_gate(routes: &[&str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "receivable_actor"))
                .and_where(Expr::col("route").is_not_in(routes.iter().copied()))
                .take(),
        )
    }

    fn actor_key(routes: &[&str]) -> Expr {
        Expr::from(
            Query::select()
                .column("key")
                .from(("private", "receivable_actor"))
                .and_where(Expr::col("route").is_in(routes.iter().copied()))
                .take(),
        )
    }

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        c.install_built(
            "receivable_",
            actor_gate(&[
                "/rpc/accounting_customer_claims",
                "/rpc/company_invoice_intake_candidates",
                "/rpc/company_invoice_intake_candidates_page",
                "/rpc/company_invoice_intakes",
            ]),
            &[
                (
                    "actor_lock",
                    "id",
                    "public.profiles",
                    Expr::col("id").eq(uid()).and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").is_in([
                            "accounting.customer_invoice_registered",
                            "accounting.customer_credit_note_registered",
                            "accounting.customer_credit_note_applied",
                            "accounting.customer_credit_application_reversed",
                            "accounting.customer_payment_recorded",
                            "accounting.customer_payment_reversed",
                            "accounting.customer_refund_recorded",
                            "accounting.customer_refund_reversed",
                            "accounting.company_invoice_submitted",
                            "accounting.company_invoice_approved",
                            "accounting.company_invoice_rejected",
                        ])),
                    "insert",
                ),
            ],
        )?;

        c.install_built(
            "receivable_",
            actor_gate(&[
                "/rpc/accounting_customer_claims",
                "/rpc/company_invoice_intake_candidates",
                "/rpc/company_invoice_intake_candidates_page",
                "/rpc/company_invoice_intakes",
                "/rpc/submit_company_invoice_intake",
            ]),
            &[
                (
                    "operations",
                    "actor_id,request_id,payload,result",
                    "private.accounting_operations",
                    Expr::col("actor_id").eq(uid()),
                    "select,insert",
                ),
                (
                    "invoice_lock",
                    "id,organisation_id,total_amount,currency,issued_on",
                    "private.accounting_customer_invoices",
                    Expr::col("id").eq(Expr::from(
                        Query::select()
                            .column("key")
                            .from(("private", "receivable_actor"))
                            .and_where(Expr::col("gross"))
                            .take(),
                    )),
                    "select,update(id)",
                ),
                (
                    "notes",
                    "id,invoice_id,amount",
                    "private.accounting_customer_credit_notes",
                    member("invoice_id", "receivable_invoice_lock", "id"),
                    "select",
                ),
            ],
        )?;

        c.install_built(
        "receivable_",
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "receivable_actor"))
                .and_where(Expr::col("gross"))
                .take(),
        ),
        &[
            (
                "payments",
                "id,invoice_id,amount,paid_at,reference,reverses_id,recorded_by",
                "private.accounting_customer_payments",
                Expr::col("recorded_by").eq(uid()).and(
                    Expr::col("invoice_id").eq(actor_key(&[
                        "/rpc/record_customer_invoice_payment",
                        "/rpc/reverse_customer_invoice_payment",
                    ])),
                ),
                "select,insert(invoice_id,amount,paid_at,reference,reverses_id,recorded_by)",
            ),
            (
                "refunds",
                "id,invoice_id,amount,refunded_at,reference,reverses_id,recorded_by",
                "private.accounting_customer_refunds",
                Expr::col("recorded_by").eq(uid()).and(
                    Expr::col("invoice_id").eq(actor_key(&[
                        "/rpc/record_customer_invoice_refund",
                        "/rpc/reverse_customer_invoice_refund",
                    ])),
                ),
                "select,insert(invoice_id,amount,refunded_at,reference,reverses_id,recorded_by)",
            ),
            (
                "applications",
                "id,invoice_id,credit_note_id,reverses_id,reason,recorded_by",
                "private.accounting_customer_credit_applications",
                Expr::col("recorded_by").eq(uid()).and(
                    Expr::col("invoice_id").eq(actor_key(&[
                        "/rpc/apply_customer_invoice_credit_note",
                        "/rpc/reverse_customer_invoice_credit_note",
                    ])),
                ).and(member("credit_note_id","receivable_notes","id")),
                "select,insert(invoice_id,credit_note_id,reverses_id,reason,recorded_by)",
            ),
            (
                "credit",
                "id,invoice_id,organisation_id,registered_by,reference,issued_on,currency,amount,reason,document_id,document_version_id,document_sha256",
                "private.accounting_customer_credit_notes",
                Expr::col("registered_by").eq(uid()).and(
                    Expr::tuple([Expr::col("invoice_id"), Expr::col("document_version_id")])
                        .in_subquery(Query::select()
                            .columns(["key", "version_key"])
                            .from(("private", "receivable_actor"))
                            .and_where(Expr::col("route").eq("/rpc/register_customer_credit_note"))
                            .take()),
                ),
                "select(id),insert(invoice_id,organisation_id,registered_by,reference,issued_on,currency,amount,reason,document_id,document_version_id,document_sha256)",
            ),
        ],
    )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("receivable_actor", scope::receivable_actor()),
    built_view!("receivable_ledger", scope::receivable_ledger()),
    built_view!("receivable_releases", scope::receivable_releases()),
    built_view!(
        "receivable_replacements",
        intakes::receivable_replacements()
    ),
    built_view!("receivable_intakes", intakes::receivable_intakes()),
    built_view!("receivable_pending", intakes::receivable_pending()),
    built_view!("receivable_approved", intakes::receivable_approved()),
    built_view!("receivable_numbers", evidence::receivable_numbers()),
    built_view!("receivable_original", evidence::receivable_original()),
    built_view!("receivable_proof", evidence::receivable_proof()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    write_read::commands(c)?;
    write_mutate::commands(c)
}

#[test]
fn receivable_commands_keep_credit_proof_and_review_scope() {
    let mut output = Vec::new();
    commands(&mut Commands::new(&mut output, Some("receivable_fixture"))).unwrap();
    let sql = String::from_utf8(output).unwrap();
    assert!(sql.contains("private.receivable_credit"));
    assert!(sql.contains(r#""version_key""#));
    assert!(sql.contains("/rpc/register_customer_credit_note"));
    assert!(sql.contains("grant select,delete on private.receivable_release to authenticated"));
}

#[test]
fn receivable_actor_normalizes_cleared_session_keys_and_proof_tracks_shared_files() {
    use sea_query::PostgresQueryBuilder;
    let actor = scope::receivable_actor().to_string(PostgresQueryBuilder);
    for pin in ["bill_org", "bill_key", "bill_version", "bill_selected"] {
        assert!(
            actor.contains(&format!(
                "NULLIF(pg_catalog.current_setting('luminovia.{pin}', TRUE), '')"
            )),
            "{pin}"
        );
    }
    let proof = evidence::receivable_proof().to_string(PostgresQueryBuilder);
    for related in [
        "messages",
        "invoices",
        "contracts",
        "qualification_evidence",
        "course_exam_documents",
        "course_attendance_evidence",
        "course_resources",
        "wiki_revision_attachments",
    ] {
        assert!(proof.contains(&format!("\"{related}\"")), "{related}");
    }
    assert!(proof.contains(r#""u"."id" <> "v"."id""#));
    assert!(proof.contains(r#""i"."status" = 'approving'"#));
    assert!(proof.contains(r#""m"."deleted_at" IS NULL"#));
}

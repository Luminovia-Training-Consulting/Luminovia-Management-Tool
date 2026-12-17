//! Scoped account settings and white-label facts. Licence and actor checks
//! are independent of identifiers provided through the HTTP API.
use super::Projection;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

#[path = "academy_profile/personal.rs"]
mod personal;
#[path = "academy_profile/reads.rs"]
mod reads;
#[path = "academy_profile/write.rs"]
mod write;

pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("academy_personal_actor", personal::academy_personal_actor()),
    built_view!(
        "academy_personal_current",
        personal::academy_personal_current()
    ),
    built_view!("academy_exam_target", reads::academy_exam_target()),
    built_view!("academy_exam_candidates", academy_exam_candidates()),
    built_view!("academy_support_actor", reads::academy_support_actor()),
    built_view!(
        "academy_support_recipient_lookup",
        reads::academy_support_recipient_lookup()
    ),
    built_view!("academy_support_visible", reads::academy_support_visible()),
    built_view!(
        "academy_support_audit_reads",
        reads::academy_support_audit_reads()
    ),
    built_view!(
        "academy_support_course_facts",
        reads::academy_support_course_facts()
    ),
    built_view!(
        "academy_support_sessions",
        reads::academy_support_sessions()
    ),
    built_view!("academy_brand_admin", reads::academy_brand_admin()),
    built_view!(
        "academy_customer_subject",
        reads::academy_customer_subject()
    ),
    built_view!(
        "academy_customer_contact",
        reads::academy_customer_contact()
    ),
];

fn academy_exam_candidates() -> SelectStatement {
    let anti = |schema: &'static str, table: &'static str, alias: &'static str, predicate: Expr| {
        Expr::not(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as((schema, table), alias)
                .and_where(predicate)
                .take(),
        ))
    };
    let intake = anti(
        "private",
        "academy_course_material_intake",
        "x",
        Expr::col(("x", "version_id")).equals(("v", "id")).and(
            Expr::col(("x", "run_id"))
                .ne(Expr::col(("a", "id")))
                .or(Expr::col(("x", "purpose")).is_in(["exam_staff", "attendance_evidence"])),
        ),
    );
    let resource = Expr::not(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_resources"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "q",
                Expr::col(("q", "id")).equals(("r", "version_id")),
            )
            .and_where(Expr::col(("q", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("r", "removed_at")).is_null())
            .take(),
    ));
    let exam = Expr::not(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "q",
                Expr::col(("q", "id")).equals(("e", "version_id")),
            )
            .and_where(Expr::col(("q", "document_id")).equals(("d", "id")))
            .and_where(
                Expr::col(("e", "run_id"))
                    .ne(Expr::col(("a", "id")))
                    .or(Expr::col(("e", "audience")).ne("students")),
            )
            .take(),
    ));
    let current_exam = anti(
        "private",
        "course_exam_documents",
        "e",
        Expr::col(("e", "run_id"))
            .equals(("a", "id"))
            .and(Expr::col(("e", "version_id")).equals(("v", "id")))
            .and(Expr::col(("e", "removed_at")).is_null()),
    );
    let scanner = Expr::from(
        sea_query::Func::cust("pg_catalog.btrim").arg(Expr::col(("v", "scanner_version"))),
    );
    Query::select()
        .columns([("v", "id")])
        .expr_as(Expr::col(("v", "original_name")), "name")
        .columns([("v", "version"), ("v", "created_at")])
        .from_as(("private", "academy_exam_target"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "uploaded_by")).equals(("a", "actor_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).binary(
            sea_query::extension::postgres::PgBinOper::Regex,
            "^[0-9a-f]{64}$",
        ))
        .and_where(Expr::from(sea_query::Func::cust("NULLIF").arg(scanner).arg("")).is_not_null())
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("d", "owner_id")).equals(("a", "actor_id")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("a", "actor_id")))
        .and_where(anti(
            "private",
            "learning_file_fences",
            "f",
            Expr::col(("f", "id")).equals(("d", "id")),
        ))
        .and_where(anti(
            "private",
            "support_attachments",
            "x",
            Expr::col(("x", "document_id")).equals(("d", "id")),
        ))
        .and_where(anti(
            "private",
            "accounting_customer_invoices",
            "x",
            Expr::col(("x", "document_id")).equals(("d", "id")),
        ))
        .and_where(anti(
            "private",
            "accounting_customer_credit_notes",
            "x",
            Expr::col(("x", "document_id")).equals(("d", "id")),
        ))
        .and_where(intake)
        .and_where(resource)
        .and_where(exam)
        .and_where(current_exam)
        .take()
}

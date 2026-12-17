//! Shared outline projection for alert and readiness consumers.

use crate::training_dao::Scope;
use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

fn exists(table: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", table))
            .and_where(predicate)
            .take(),
    )
}

fn exam_reference(table: &'static str, purpose: Option<Expr>) -> Expr {
    let mut query = Query::select();
    query
        .expr(Expr::val(1))
        .from_as(("private", table), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "dv",
            Expr::col(("dv", "id")).equals(("x", "version_id")),
        )
        .and_where(Expr::col(("dv", "document_id")).equals(("d", "id")));
    if let Some(purpose) = purpose {
        query.and_where(purpose);
    }
    Expr::exists(query)
}

pub(crate) fn deletion_operation() -> Expr {
    let kind = || Expr::col(("op", "kind"));
    let target = || Expr::col(("op", "target_id"));
    let document = kind().eq("document").and(target().equals(("d", "id")));
    let account = kind().eq("account").and(target().is_in([
        Expr::col(("d", "owner_id")),
        Expr::col(("d", "uploaded_by")),
    ]));
    let job = kind().eq("job").and(target().equals(("d", "job_id")));
    let chat = kind()
        .eq("chat_room")
        .and(target().equals(("d", "room_id")));
    let incomplete = Expr::col(("op", "status"))
        .ne("completed")
        .and(account.or(job).or(chat));

    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "op")
            .and_where(document.or(incomplete))
            .take(),
    )
}

pub(crate) fn storage_fence() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "dv")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_storage_fences"),
                "fence",
                Expr::col(("fence", "path"))
                    .equals(("dv", "object_path"))
                    .and(
                        Expr::col(("fence", "bucket")).is_in(["portal-clean", "portal-quarantine"]),
                    ),
            )
            .and_where(Expr::col(("dv", "document_id")).equals(("d", "id")))
            .take(),
    )
}

pub(crate) fn outside_exam_and_attendance() -> Expr {
    let exam = exam_reference("course_exam_documents", None);
    let intake = exam_reference(
        "academy_course_material_intake",
        Some(Expr::col(("x", "purpose")).is_in([
            "student_exam",
            "exam_staff",
            "attendance_evidence",
        ])),
    );

    exam.not().and(intake.not())
}

pub(crate) fn training_outlines(scope: Scope) -> SelectStatement {
    let internal = exists("installation_identity", Expr::col("edition").eq("internal"));
    let mut query = scope.run();
    query
        .column(("t", "lecturer_id"))
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_teaching_outlines"),
            "t",
            Expr::col(("t", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("t", "version_id"))
                .and(Expr::col(("v", "uploaded_by")).equals(("t", "lecturer_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "scope")).eq("personal"))
                .and(Expr::col(("d", "kind")).eq("material")),
        )
        .and_where(Expr::col(("d", "owner_id")).equals(("t", "lecturer_id")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("t", "lecturer_id")))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and_where(deletion_operation().not())
        .and_where(storage_fence().not())
        .and_where(
            exists(
                "company_invoice_intakes",
                Expr::col("document_id")
                    .equals(("d", "id"))
                    .and(Expr::col("status").eq("pending")),
            )
            .not(),
        );
    for table in [
        "support_attachments",
        "accounting_customer_invoices",
        "accounting_customer_credit_notes",
    ] {
        query.and_where(exists(table, Expr::col("document_id").equals(("d", "id"))).not());
    }
    query.and_where(internal.or(outside_exam_and_attendance()));
    query
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;

    #[test]
    fn outlines_share_the_same_guards_in_both_scopes() {
        let alerts = training_outlines(Scope::Alerts).to_string(PostgresQueryBuilder);
        let readiness = training_outlines(Scope::Readiness).to_string(PostgresQueryBuilder);
        assert!(alerts.starts_with(
            r#"SELECT "r"."id" AS "run_id", "t"."lecturer_id" FROM "portal_alerts"."target" AS "r""#
        ));
        assert_eq!(
            alerts.replace(
                r#""portal_alerts"."target""#,
                r#""private"."readiness_runs""#
            ),
            readiness,
        );
        for guard in [
            r#""v"."sha256" ~ '^[0-9a-f]{64}$'"#,
            r#""op"."kind" = 'document' AND "op"."target_id" = "d"."id""#,
            r#""op"."status" <> 'completed'"#,
            r#""op"."target_id" IN ("d"."owner_id", "d"."uploaded_by")"#,
            r#""fence"."bucket" IN ('portal-clean', 'portal-quarantine')"#,
            r#""edition" = 'internal'"#,
            r#""x"."purpose" IN ('student_exam', 'exam_staff', 'attendance_evidence')"#,
        ] {
            assert!(
                readiness.contains(guard),
                "{guard} missing from {readiness}"
            );
        }
        let normalized = readiness.replace("NOT (EXISTS", "NOT EXISTS");
        assert_eq!(normalized.matches("NOT EXISTS").count(), 8);
    }
}

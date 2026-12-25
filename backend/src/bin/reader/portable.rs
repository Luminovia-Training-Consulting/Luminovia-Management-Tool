use super::{Projection, exchange::staff_jobs};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};
use sea_query::{
    Func,
    JoinType::{InnerJoin, LeftJoin},
    UnionType,
    extension::postgres::PgBinOper,
};

fn staff() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "exchange_scope"))
            .and_where(Expr::col("staff"))
            .take(),
    )
}

fn platform_enabled() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "platform_lms_settings"))
            .and_where(Expr::col("singleton"))
            .and_where(Expr::col("enabled"))
            .take(),
    )
}

fn clean_files() -> SelectStatement {
    let attendance = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_attendance_evidence"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take(),
    );
    let exam = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id")).equals(("d", "id")),
        )
        .and_where(staff())
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(attendance.not())
        .and_where(exam.not())
        .and_where(crate::file_receipts::outside_support_and_billing())
        .and_where(crate::outline_dao::deletion_operation().not())
        .and_where(crate::outline_dao::storage_fence().not())
        .take()
}

// A portable package may carry the operator's own scanned attachment even
// while the installation pauses the learning workspace. Never reuse this
// exception for browsing courses or for another uploader's documents.
fn verified_upload() -> Expr {
    use crate::commands::uid;
    Expr::col(("d", "owner_id"))
        .eq(uid())
        .and(Expr::col(("d", "uploaded_by")).eq(uid()))
        .and(Expr::col(("v", "uploaded_by")).eq(uid()))
        .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
        .and(Expr::col(("d", "status")).eq("clean"))
        .and(Expr::col(("d", "room_id")).is_null())
        .and(Expr::col(("d", "message_only")).not())
        .and(Expr::col(("v", "sha256")).is_not_null())
        .and(crate::file_receipts::current())
}

fn portable_clean_files() -> SelectStatement {
    let own_package = crate::commands::path()
        .eq("/rpc/course_json_export")
        .and(verified_upload())
        .and(
            Expr::col(("d", "scope"))
                .eq("personal")
                .and(Expr::col(("d", "job_id")).is_null())
                .or(Expr::col(("d", "scope"))
                    .is_in(["job_before", "job_after"])
                    .and(Expr::col(("d", "job_id")).is_not_null())),
        );
    clean_files()
        .columns([
            ("d", "id"),
            ("d", "current_version_id"),
            ("d", "job_id"),
            ("d", "scope"),
        ])
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([("v", "original_name"), ("v", "sha256"), ("v", "size_bytes")])
        .and_where(platform_enabled().or(own_package))
        .take()
}

// Only the two command views use this predicate. Ordinary JSON imports run
// under the platform plan route, priced imports under their direct RPCs.
// The command locks the submitted versions and verifies each exact SHA-256.
// The export route has a separate read-only predicate above.
pub(super) fn import_version() -> Expr {
    use crate::commands::{path, uid};
    let own_upload = path()
        .is_in([
            "/rpc/platform_json_plan",
            "/rpc/import_course_json",
            "/rpc/import_course_json_batch_item",
        ])
        .and(Expr::col(("d", "job_id")).is_null())
        .and(verified_upload());
    let file = clean_files()
        .expr(1)
        .and_where(Expr::col(("v", "id")).equals(("document_versions", "id")))
        .and_where(Expr::col(("d", "current_version_id")).equals(("v", "id")))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(platform_enabled().or(own_upload))
        .take();
    Expr::col("uploaded_by").eq(uid()).and(Expr::exists(file))
}
// Explicit portable fields. In particular, never select credentials, meeting
// links, arbitrary venue details, audit bodies or settlement history.
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("portable_templates", templates()),
    built_view!("portable_runs", delivery(false)),
    built_view!("portable_course_slots", delivery(true)),
    built_view!("portable_jobs", jobs()),
    built_view!("portable_claims", claims()),
    built_view!("portable_intervals", intervals()),
    built_view!("portable_topics", topics()),
    built_view!("portable_clean_files", portable_clean_files()),
    built_view!("portable_course_files", course_files()),
    built_view!("portable_job_files", job_files()),
];

fn templates() -> SelectStatement {
    Query::select()
        .columns(
            [
                "id",
                "title",
                "description",
                "syllabus",
                "prerequisites",
                "exam_required",
            ]
            .map(|c| ("t", c)),
        )
        .column(("o", "name"))
        .columns([("b", "amount"), ("b", "currency"), ("b", "rate_unit")])
        .from_as(("public", "course_templates"), "t")
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("t", "owner_organisation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_template_planning_budgets"),
            "b",
            Expr::col(("b", "template_id")).equals(("t", "id")),
        )
        .and_where(staff())
        .take()
}

fn text(field: (&'static str, &'static str), key: &'static str) -> Expr {
    Expr::col(field).binary(PgBinOper::CastJsonField, key)
}

// Preserve the distinction between an absent venue and a present but unresolved venue.
fn delivery(session: bool) -> SelectStatement {
    let mut q = Query::select();
    let config = if session {
        q.columns(["id", "course_run_id", "starts_at", "ends_at"].map(|k| ("s", k)))
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id")).equals(("s", "course_run_id")),
            )
            .join_as(
                LeftJoin,
                ("private", "training_session_delivery"),
                "d",
                Expr::col(("d", "course_session_id")).equals(("s", "id")),
            );
        ("d", "config")
    } else {
        q.columns(
            [
                "id",
                "template_id",
                "venue",
                "delivery_type",
                "time_zone",
                "teaching_language",
            ]
            .map(|k| ("r", k)),
        )
        .columns([("e", "required"), ("o", "name"), ("d", "overrides_enabled")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            LeftJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("r", "organisation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_exam_settings"),
            "e",
            Expr::col(("e", "run_id")).equals(("r", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "training_course_delivery"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("r", "id")),
        );
        ("d", "defaults")
    };
    q.expr_as(text(config, "mode"), "mode")
        .expr_as(text(config, "meeting_platform"), "platform")
        .expr_as(
            Func::cust("jsonb_exists")
                .arg(Expr::col(config))
                .arg("venue_id"),
            "has_venue",
        )
        .expr_as(text(("v", "details"), "name"), "venue_name")
        .join_as(
            LeftJoin,
            ("private", "training_venues"),
            "v",
            Expr::col(("v", "id"))
                .cast_as("text")
                .eq(text(config, "venue_id"))
                .and(Expr::col(("v", "organisation_id")).equals(("r", "organisation_id")))
                .and(Expr::col(("v", "archived_at")).is_null()),
        )
        .and_where(staff())
        .take()
}

fn jobs() -> SelectStatement {
    let capacity = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "job_lifecycle_requests"), "lr")
        .and_where(Expr::col(("lr", "result")).equals(("j", "id")))
        .and_where(text(("lr", "payload"), "action").eq("create_capacity_job"))
        .take();
    let standalone = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "audit_events"), "a")
        .and_where(Expr::col(("a", "resource_id")).equals(("j", "id")))
        .and_where(Expr::col(("a", "action")).is_in(["job.created.draft", "job.created.published"]))
        .take();
    let mut offer = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "job_commission_offers"), "o")
        .and_where(Expr::col(("o", "job_id")).equals(("j", "id")))
        .take();
    Query::select()
        .columns(
            [
                "id",
                "course_run_id",
                "title",
                "description",
                "customer_name",
                "delivery_type",
                "time_zone",
                "location",
                "terms",
                "requires_contract",
                "claim_deadline",
                "status",
                "currency",
                "rate_unit",
                "amount",
                "total_amount",
                "company_internal",
            ]
            .map(|k| ("j", k)),
        )
        .column(("r", "own_lecturers_only"))
        .expr_as(Expr::exists(capacity), "capacity_source")
        .expr_as(Expr::exists(standalone), "standalone")
        .expr_as(Expr::exists(offer.clone()), "quoted")
        .expr_as(
            Expr::exists(
                offer
                    .and_where(Expr::col(("o", "training_components")).is_not_null())
                    .take(),
            ),
            "has_components",
        )
        .from_as(("public", "jobs"), "j")
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .and_where(staff_jobs())
        .take()
}

fn claims() -> SelectStatement {
    let recorded = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "audit_events"), "a")
        .and_where(Expr::col(("a", "resource_id")).equals(("c", "id")))
        .and_where(Expr::col(("a", "action")).eq("course.json.staffing_recorded"))
        .take();
    Query::select()
        .columns([("c", "id"), ("c", "job_id"), ("t", "display_name")])
        .expr_as(Expr::exists(recorded), "recorded")
        .from_as(("public", "job_claims"), "c")
        .join_as(
            LeftJoin,
            ("private", "exchange_teachers"),
            "t",
            Expr::col(("t", "id")).equals(("c", "lecturer_id")),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(staff_jobs())
        .take()
}

fn null_id() -> Expr {
    Expr::val(None::<String>).cast_as("uuid")
}
fn intervals() -> SelectStatement {
    let fields = [("s", "id"), ("s", "starts_at"), ("s", "ends_at")];
    let assigned = Query::select()
        .expr(null_id())
        .column(("s", "claim_id"))
        .columns(fields)
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "portable_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take();
    Query::select()
        .column(("s", "job_id"))
        .expr_as(null_id(), "claim_id")
        .columns(fields)
        .from_as(("public", "job_sessions"), "s")
        .and_where(staff_jobs())
        .union(UnionType::All, assigned)
        .take()
}
fn topics() -> SelectStatement {
    let fields = [
        ("t", "id"),
        ("t", "kind"),
        ("t", "label_de"),
        ("t", "label_en"),
    ];
    let linked = Expr::col(("t", "id")).equals(("l", "topic_id"));
    let required = Query::select()
        .expr(null_id())
        .column(("l", "job_id"))
        .columns(fields)
        .from_as(("public", "job_requirements"), "l")
        .join_as(InnerJoin, ("public", "topics"), "t", linked.clone())
        .and_where(staff_jobs())
        .take();
    Query::select()
        .column(("l", "template_id"))
        .expr_as(null_id(), "job_id")
        .columns(fields)
        .from_as(("public", "course_template_topics"), "l")
        .join_as(InnerJoin, ("public", "topics"), "t", linked)
        .and_where(staff())
        .union(UnionType::All, required)
        .take()
}
fn course_files() -> SelectStatement {
    use crate::commands::uid;
    // When the LMS is paused only return documents of an import by this
    // operator. A pinned document/version is read through the regular files
    // service, which independently authorizes access and verifies its bytes.
    let imported = Expr::col(("r", "created_by"))
        .eq(uid())
        .and(Expr::col(("r", "ownership_kind")).eq("staff"))
        .and(Expr::col(("r", "category")).eq("material"))
        .and(Expr::col(("f", "scope")).eq("personal"))
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "course_json_import_receipts"), "receipt")
                .and_where(Expr::col(("receipt", "actor_id")).eq(uid()))
                .and_where(Expr::col(("receipt", "course_run_id")).equals(("r", "run_id")))
                .take(),
        ));
    let premium = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_premium_settings"), "p")
        .and_where(Expr::col(("p", "organisation_id")).equals(("o", "id")))
        .and_where(Expr::col(("p", "enabled")))
        .and_where(Expr::col(("p", "activation")))
        .take();
    let evidence = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_attendance_evidence"), "e")
        .and_where(Expr::col(("e", "resource_id")).equals(("r", "id")))
        .take();
    let deleting = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "deletion_operations"), "op")
        .and_where(Expr::col(("op", "status")).ne("completed"))
        .and_where(
            Expr::col(("op", "target_id")).is_in(
                [
                    ("r", "created_by"),
                    ("r", "run_id"),
                    ("c", "template_id"),
                    ("c", "organisation_id"),
                    ("r", "id"),
                ]
                .map(Expr::col),
            ),
        )
        .take();
    Query::select()
        .expr_as(
            Expr::case(platform_enabled(), Expr::col(("r", "id"))).finally(Expr::col(("f", "id"))),
            "id",
        )
        .columns([
            ("r", "run_id"),
            ("r", "category"),
            ("r", "audience"),
            ("f", "original_name"),
            ("f", "sha256"),
            ("f", "size_bytes"),
        ])
        .expr_as(
            Expr::case(platform_enabled().not(), Expr::col(("f", "version_id"))).finally(null_id()),
            "version_id",
        )
        .from_as(("private", "course_resources"), "r")
        .join_as(
            InnerJoin,
            ("private", "portable_clean_files"),
            "f",
            Expr::col(("f", "version_id")).equals(("r", "version_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "c",
            Expr::col(("c", "id"))
                .equals(("r", "run_id"))
                .and(Expr::col(("c", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("c", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(Expr::col(("r", "removed_at")).is_null())
        .and_where(platform_enabled().or(imported))
        .and_where(
            Expr::col(("r", "category"))
                .eq("material")
                .or(Expr::col(("r", "category"))
                    .eq("report")
                    .and(Expr::exists(premium))),
        )
        .and_where(Expr::exists(evidence).not())
        .and_where(Expr::exists(deleting).not())
        .take()
}
fn job_files() -> SelectStatement {
    let invoice = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_invoice_intakes"), "x")
        .and_where(Expr::col(("x", "document_id")).equals(("f", "id")))
        .take();
    Query::select()
        .columns(
            [
                "id",
                "job_id",
                "version_id",
                "scope",
                "original_name",
                "sha256",
                "size_bytes",
            ]
            .map(|k| ("f", k)),
        )
        .from_as(("private", "portable_clean_files"), "f")
        .join_as(
            InnerJoin,
            ("private", "reader_visible_jobs"),
            "j",
            Expr::col(("j", "id")).equals(("f", "job_id")),
        )
        .and_where(Expr::col(("f", "scope")).is_in(["job_before", "job_after"]))
        .and_where(Expr::col(("f", "current_version_id")).equals(("f", "version_id")))
        .and_where(staff_jobs())
        .and_where(Expr::exists(invoice).not())
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn venue_fields_are_scoped_for_runs_and_overrides() {
        for session in [true, false] {
            let sql = delivery(session).to_string(PostgresQueryBuilder);
            for fragment in [
                r#""v"."organisation_id" = "r"."organisation_id""#,
                r#""v"."archived_at" IS NULL"#,
                "'venue_id'",
                "'name'",
            ] {
                assert!(sql.contains(fragment), "{sql}");
            }
            assert!(!sql.contains("meeting_url"));
        }
    }
    #[test]
    fn lms_off_round_trip_is_limited_to_reviewed_routes_and_owned_uploads() {
        let export = portable_clean_files().to_string(PostgresQueryBuilder);
        let import = Query::select()
            .expr(import_version())
            .to_string(PostgresQueryBuilder);
        for route in [
            "/rpc/platform_json_plan",
            "/rpc/import_course_json",
            "/rpc/import_course_json_batch_item",
        ] {
            assert!(import.contains(route), "{import}");
            assert!(!export.contains(route));
        }
        assert!(export.contains("/rpc/course_json_export"));
        assert!(!import.contains("/rpc/course_json_export"));
        let files = course_files().to_string(PostgresQueryBuilder);
        for term in [
            "course_json_import_receipts",
            r#""receipt"."actor_id" = (SELECT auth.uid())"#,
            r#""receipt"."course_run_id" = "r"."run_id""#,
            r#""r"."created_by" = (SELECT auth.uid())"#,
            r#""r"."ownership_kind" = 'staff'"#,
            r#""f"."scope" = 'personal'"#,
            r#""f"."version_id" ELSE"#,
        ] {
            assert!(files.contains(term), "{files}");
        }
        for sql in [&export, &import] {
            for term in [
                "platform_lms_settings",
                "exchange_scope",
                "staff",
                "course_attendance_evidence",
                "course_exam_documents",
                "support_attachments",
                "accounting_customer_invoices",
                r#""d"."kind" = 'material'"#,
                r#""d"."deleted_at" IS NULL"#,
                r#""v"."status" = 'clean'"#,
                r#""v"."uploaded_by" = (SELECT auth.uid())"#,
                r#""d"."owner_id" = (SELECT auth.uid())"#,
                r#""d"."uploaded_by" = (SELECT auth.uid())"#,
                r#""d"."current_version_id" = "v"."id""#,
                r#""d"."room_id" IS NULL"#,
                r#""d"."message_only""#,
                r#""v"."scanner_version""#,
            ] {
                assert!(sql.contains(term), "{sql}");
            }
        }
        for term in [
            r#""d"."owner_id" = (SELECT auth.uid())"#,
            r#""d"."uploaded_by" = (SELECT auth.uid())"#,
            r#""uploaded_by" = (SELECT auth.uid())"#,
            r#""d"."scope" = 'personal'"#,
            r#""v"."id" = "document_versions"."id""#,
            r#""d"."current_version_id" = "v"."id""#,
            r#""d"."status" = 'clean'"#,
            r#""d"."job_id" IS NULL"#,
            r#""d"."room_id" IS NULL"#,
            r#""d"."message_only""#,
            r#""v"."sha256" IS NOT NULL"#,
            r#""v"."scanner_version""#,
        ] {
            assert!(import.contains(term), "{import}");
        }
    }

    #[test]
    fn exports_exclude_attendance_and_invoices() {
        let course = course_files().to_string(PostgresQueryBuilder);
        for term in [
            "course_attendance_evidence",
            "deletion_operations",
            "company_premium_settings",
            "activation",
        ] {
            assert!(course.contains(term));
        }
        let job = job_files().to_string(PostgresQueryBuilder);
        assert!(job.contains("company_invoice_intakes"));
        assert!(job.contains(r#""f"."current_version_id" = "f"."version_id""#));
    }
}

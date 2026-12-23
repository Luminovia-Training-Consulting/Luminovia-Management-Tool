//! Registry-specific rules take precedence over personal and job ownership.
use crate::{commands::setting_uuid, file_receipts::unfenced, reader_scope::grant};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement, UnionType,
};

fn actor(field: &'static str) -> Expr {
    Expr::col(("a", field))
}
fn doc(field: &'static str) -> Expr {
    Expr::col(("d", field))
}
fn linked(table: &'static str) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", table))
            .and_where(Expr::col("document_id").eq(doc("id")))
            .take(),
    )
}
fn listed(value: Expr, table: &'static str, column: &'static str) -> Expr {
    value.in_subquery(
        Query::select()
            .column(column)
            .from(("private", table))
            .take(),
    )
}

pub(super) fn book_documents() -> SelectStatement {
    let invoice = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "book_invoices"), "i")
        .and_where(Expr::col(("i", "document_version_id")).equals(("v", "id")))
        .and_where(Expr::col(("i", "user_id")).eq(doc("owner_id")))
        .take();
    Query::select()
        .columns([("v", "id"), ("v", "document_id")])
        .from_as(("public", "document_versions"), "v")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            doc("id")
                .equals(("v", "document_id"))
                .and(doc("deleted_at").is_null())
                .and(doc("kind").eq("invoice"))
                .and(doc("scope").eq("personal")),
        )
        .and_where(Expr::exists(invoice))
        .and_where(unfenced())
        .and_where(linked("support_attachments").not())
        .and_where(linked("accounting_customer_invoices").not())
        .and_where(linked("accounting_customer_credit_notes").not())
        .and_where(linked("company_invoice_intakes").not())
        .take()
}

fn intake_access() -> Expr {
    let management = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("management"))
            .take(),
    );
    let permitted = actor("gross")
        .or(actor("jobs")
            .and(management)
            .and(grant("organisations.manage")))
        .or(listed(
            Expr::col(("x", "organisation_id")),
            "dashboard_memberships",
            "organisation_id",
        ));
    let intake = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "company_invoice_intakes"), "x")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("x", "document_version_id"))
                .and(Expr::col(("v", "document_id")).equals(("x", "document_id"))),
        )
        .and_where(Expr::col(("x", "document_id")).eq(doc("id")))
        .and_where(Expr::col(("x", "status")).is_in(["pending", "approved"]))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(doc("current_version_id").equals(("v", "id")))
        .and_where(permitted)
        .take();
    doc("status").eq("clean").and(Expr::exists(intake))
}

fn support_access() -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "support_attachments"), "x")
            .join_as(
                InnerJoin,
                ("private", "support_tickets"),
                "t",
                Expr::col(("t", "id")).equals(("x", "ticket_id")),
            )
            .and_where(Expr::col(("x", "document_id")).eq(doc("id")))
            .and_where(
                actor("support").or(Expr::col(("x", "internal"))
                    .not()
                    .and(Expr::col(("t", "requester_id")).eq(actor("id")))),
            )
            .take(),
    )
}

fn job_access() -> Expr {
    let confirmed = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .and_where(Expr::col(("c", "job_id")).eq(doc("job_id")))
        .and_where(Expr::col(("c", "lecturer_id")).eq(actor("id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .take();
    let published = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("j", "id")).eq(doc("job_id")))
        .and_where(Expr::col(("j", "status")).eq("published"))
        .take();
    actor("jobs").or(Expr::exists(confirmed)).or(doc("scope")
        .eq("job_before")
        .and(actor("teacher"))
        .and(Expr::exists(published)))
}

fn booked_lecturer_document(kind: &'static str) -> Expr {
    let client = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("client"))
            .take(),
    );
    let clean_current_version = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "v")
            .and_where(Expr::col(("v", "id")).eq(doc("current_version_id")))
            .and_where(Expr::col(("v", "document_id")).eq(doc("id")))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .take(),
    );
    let blocked = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_lecturer_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("m", "organisation_id")))
            .and_where(Expr::col(("b", "lecturer_id")).equals(("c", "lecturer_id")))
            .and_where(Expr::col(("b", "blocked")))
            .take(),
    );
    let archived_run = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_runs"), "r")
            .and_where(Expr::col(("r", "id")).equals(("j", "course_run_id")))
            .and_where(Expr::col(("r", "archived_at")).is_not_null())
            .take(),
    );
    let active_booking = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id"))
                .equals(("c", "job_id"))
                .and(Expr::col(("j", "status")).ne("archived")),
        )
        .join_as(
            InnerJoin,
            ("private", "reader_job_owners"),
            "o",
            Expr::col(("o", "job_id")).equals(("j", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("o", "organisation_id")),
        )
        .and_where(Expr::col(("c", "lecturer_id")).eq(doc("owner_id")))
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(archived_run.not())
        .and_where(blocked.not())
        .take();
    doc("kind")
        .eq(kind)
        .and(doc("status").eq("clean"))
        .and(doc("current_version_id").is_not_null())
        .and(actor("route").is_in(["/rpc/document_index", "/rpc/file_delivery_metadata"]))
        .and(
            actor("route")
                .ne("/rpc/file_delivery_metadata")
                .or(actor("version_key").is_null())
                .or(actor("version_key").eq(doc("current_version_id"))),
        )
        .and(clean_current_version)
        .and(client)
        .and(Expr::exists(active_booking))
}

fn booked_lecturer_cv() -> Expr {
    booked_lecturer_document("cv")
}

fn booked_lecturer_certificate() -> Expr {
    booked_lecturer_document("certificate")
}

fn standard_access() -> Expr {
    let personal = doc("owner_id")
        .eq(actor("id"))
        .or(doc("kind").eq("cv").and(actor("users")))
        .or(booked_lecturer_cv())
        .or(booked_lecturer_certificate())
        .or(doc("kind").eq("contract").and(grant("contracts.read")))
        .or(doc("kind").eq("invoice").and(grant("finance.manage")));
    let room = listed(doc("room_id"), "reader_task_rooms", "id");
    let scope: Expr = Expr::case(linked("support_attachments"), support_access())
        .case(doc("scope").eq("room"), room.clone())
        .case(doc("scope").eq("personal"), personal)
        .finally(job_access())
        .into();
    let message = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "messages"), "m")
        .and_where(Expr::col(("m", "document_id")).eq(doc("id")))
        .and_where(Expr::col(("m", "room_id")).eq(doc("room_id")))
        .and_where(Expr::col(("m", "deleted_at")).is_null())
        .take();
    let chat = doc("scope")
        .eq("room")
        .and(doc("kind").eq("chat"))
        .and(room)
        .and(doc("owner_id").eq(actor("id")).or(Expr::exists(message)));
    let contract = doc("scope")
        .ne("personal")
        .or(doc("kind").ne("contract"))
        .or(doc("owner_id").eq(actor("id")))
        .or(doc("uploaded_by")
            .eq(actor("id"))
            .and(grant("contracts.manage")));
    doc("scope")
        .is_not_in(["job_before", "job_after"])
        .or(actor("jobs"))
        .or(actor("teacher"))
        .and(contract)
        .and(doc("message_only").not().or(chat))
        .and(scope)
}

fn visibility() -> Expr {
    let invoice = doc("status").eq("clean").and(doc("kind").eq("invoice"));
    let customer = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "accounting_customer_invoices"), "i")
        .and_where(Expr::col(("i", "document_id")).eq(doc("id")))
        .and_where(actor("gross").or(listed(
            Expr::col(("i", "organisation_id")),
            "dashboard_memberships",
            "organisation_id",
        )))
        .take();
    let hidden_job = doc("kind")
        .eq("material")
        .and(doc("scope").is_in(["job_before", "job_after"]))
        .and(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "reader_visible_jobs"))
                    .and_where(Expr::col("id").eq(doc("job_id")))
                    .take(),
            )
            .not(),
        );
    let certificate = doc("scope")
        .eq("personal")
        .and(doc("kind").eq("certificate"))
        .and(listed(doc("owner_id"), "filing_certificate_targets", "id"));
    Expr::case(
        linked("accounting_customer_credit_notes"),
        actor("gross").and(invoice.clone()),
    )
    .case(linked("company_invoice_intakes"), intake_access())
    .case(
        linked("accounting_customer_invoices"),
        invoice.and(Expr::exists(customer)),
    )
    .case(hidden_job, false)
    .case(certificate, true)
    .finally(standard_access())
    .into()
}

pub(super) fn filing_visible() -> SelectStatement {
    let all = actor("route").is_in([
        "/rpc/document_index",
        "/rpc/document_discovery",
        "/rpc/unified_search",
        "/rpc/export_chat_archive",
        "/rpc/read_chat_archive",
    ]);
    let selected = actor("route")
        .is_in([
            "/rpc/rename_document",
            "/rpc/save_document_organisation",
            "/rpc/file_delivery_metadata",
        ])
        .and(doc("id").eq(actor("target")));
    Query::select()
        .columns(
            [
                "id",
                "owner_id",
                "uploaded_by",
                "scope",
                "kind",
                "room_id",
                "job_id",
                "original_name",
                "mime_type",
                "size_bytes",
                "status",
                "current_version_id",
                "created_at",
                "deleted_at",
                "client_id",
                "message_only",
            ]
            .map(|c| ("d", c)),
        )
        .from_as(("private", "filing_actor"), "a")
        .join_as(CrossJoin, ("public", "documents"), "d", Expr::val(true))
        .and_where(
            actor("internal")
                .or(actor("route").is_in(["/rpc/file_delivery_metadata", "/rpc/document_index"])),
        )
        .and_where(all.or(selected))
        .and_where(doc("deleted_at").is_null())
        .and_where(doc("kind").is_in([
            "material",
            "chat",
            "cv",
            "certificate",
            "contract",
            "invoice",
            "avatar",
        ]))
        .and_where(unfenced())
        .and_where(visibility())
        .take()
}

fn matching_link(table: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as(("private", table), "l")
        .and_where(Expr::col(("l", "document_version_id")).equals(("cur", "id")))
        .and_where(Expr::col(("l", "sha256")).equals(("cur", "sha256")))
        .take()
}

pub(super) fn filing_shared() -> SelectStatement {
    let links = matching_link("training_block_document_links");
    let management = actor("jobs").and(grant("courses.manage")).and(
        Expr::exists(matching_link("training_block_internal_documents"))
            .or(Expr::exists(links.clone())),
    );
    let mut released = links;
    released
        .join_as(
            InnerJoin,
            ("private", "reader_visible_jobs"),
            "j",
            Expr::col(("j", "id")).equals(("l", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "job_id"))
                .equals(("l", "job_id"))
                .and(Expr::col(("c", "lecturer_id")).eq(actor("id")))
                .and(Expr::col(("c", "status")).eq("confirmed")),
        )
        .and_where(Expr::col(("l", "release_to_lecturers")));
    let current = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "document_versions"), "cur")
        .and_where(Expr::col(("cur", "id")).eq(doc("current_version_id")))
        .and_where(Expr::col(("cur", "document_id")).eq(doc("id")))
        .and_where(Expr::col(("cur", "status")).eq("clean"))
        .and_where(management.or(actor("teacher").and(Expr::exists(released))))
        .take();
    Query::select()
        .column(("d", "id"))
        .from_as(("private", "filing_actor"), "a")
        .join_as(CrossJoin, ("public", "documents"), "d", Expr::val(true))
        .and_where(
            actor("route").eq("/rpc/document_index").or(actor("route")
                .eq("/rpc/file_delivery_metadata")
                .and(actor("target").eq(doc("id")))),
        )
        .and_where(doc("deleted_at").is_null())
        .and_where(unfenced())
        .and_where(actor("internal"))
        .and_where(doc("scope").eq("personal"))
        .and_where(doc("kind").eq("material"))
        .and_where(doc("status").eq("clean"))
        .and_where(Expr::exists(current))
        .take()
}

// A requested revision supplies its own status, digest and storage path.
pub(super) fn filing_delivery() -> SelectStatement {
    let fields = ["id", "original_name", "mime_type", "size_bytes", "status"];
    let revision = Query::select()
        .columns(fields.map(|c| ("v", c)))
        .columns([("v", "object_path"), ("v", "sha256")])
        .from_as(("public", "document_versions"), "v")
        .and_where(Expr::col(("v", "document_id")).eq(doc("id")))
        .and_where(Expr::col(("v", "id")).eq(actor("version_key")))
        .take();
    let item = Query::select()
        .columns(fields.map(|c| ("d", c)))
        .expr_as(Expr::val(None::<String>).cast_as("text"), "object_path")
        .expr_as(Expr::val(None::<String>).cast_as("text"), "sha256")
        .and_where(actor("version_key").is_null())
        .union(UnionType::All, revision)
        .take();
    // Both access views are already target-scoped on this route. Keep the
    // subplans independent of the outer document and its lateral revision.
    let visible = |table: &'static str| {
        doc("id").in_subquery(
            Query::select()
                .column("id")
                .from(("private", table))
                .and_where(Expr::col("id").eq(setting_uuid("luminovia.filing_target")))
                .take(),
        )
    };
    let shared = visible("filing_shared").and(
        actor("version_key")
            .is_null()
            .or(actor("version_key").eq(doc("current_version_id"))),
    );
    Query::select()
        .column(("item", "id"))
        .columns(
            [
                "owner_id",
                "scope",
                "kind",
                "room_id",
                "job_id",
                "current_version_id",
            ]
            .map(|c| ("d", c)),
        )
        .columns(
            [
                "original_name",
                "mime_type",
                "size_bytes",
                "status",
                "object_path",
                "sha256",
            ]
            .map(|c| ("item", c)),
        )
        .from_as(("private", "filing_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            doc("id").eq(actor("target")),
        )
        .join_lateral(InnerJoin, item, "item", Expr::val(true))
        .and_where(actor("route").eq("/rpc/file_delivery_metadata"))
        .and_where(doc("deleted_at").is_null())
        .and_where(unfenced())
        .and_where(visible("filing_visible").or(shared))
        .take()
}

/// Read the revision only through the authorized document. Both shared
/// files and booked lecturer CVs/certificates permit exactly the current revision.
/// Never join a historical version or disclose its storage path through the upload view.
pub(super) fn filing_upload_state() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "id"),
            ("d", "owner_id"),
            ("d", "scope"),
            ("d", "kind"),
            ("d", "room_id"),
            ("d", "job_id"),
            ("d", "current_version_id"),
            ("d", "original_name"),
            ("d", "mime_type"),
            ("d", "size_bytes"),
            ("d", "status"),
        ])
        .expr_as(Expr::col(("v", "status")), "version_status")
        .column(("v", "sha256"))
        .from_as(("private", "filing_delivery"), "d")
        .join_as(
            LeftJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id"))
                .eq(doc("id"))
                .and(Expr::col(("v", "id")).eq(doc("current_version_id"))),
        )
        .and_where(setting_uuid("luminovia.filing_version").is_null())
        .and_where(doc("id").eq(setting_uuid("luminovia.filing_target")))
        .take()
}

#[test]
fn upload_state_reuses_authorized_document_and_only_its_current_revision() {
    let sql = filing_upload_state().to_string(sea_query::PostgresQueryBuilder);
    for pin in [
        r#"FROM "private"."filing_delivery" AS "d""#,
        r#""v"."document_id" = "d"."id""#,
        r#""v"."id" = "d"."current_version_id""#,
        "luminovia.filing_target",
        "luminovia.filing_version",
        "IS NULL",
    ] {
        assert!(sql.contains(pin), "{sql}");
    }
    assert!(!sql.contains("object_path"), "{sql}");
    let delivery = filing_delivery().to_string(sea_query::PostgresQueryBuilder);
    for view in ["filing_shared", "filing_visible"] {
        assert!(
            delivery.contains(&format!(r#"IN (SELECT "id" FROM "private"."{view}""#)),
            "{delivery}"
        );
    }
}

#[test]
fn filing_visible_scopes_booked_company_cv_access() {
    let sql = filing_visible().to_string(sea_query::PostgresQueryBuilder);
    for marker in [
        r#""d"."kind" = 'cv'"#,
        r#""d"."kind" = 'certificate'"#,
        "filing_certificate_targets",
        "reader_job_owners",
        "dashboard_memberships",
        "company_lecturer_blocks",
        "course_runs",
        "archived_at",
        "current_version_id",
        "version_key",
        "/rpc/file_delivery_metadata",
    ] {
        assert!(sql.contains(marker), "missing {marker} in {sql}");
    }
    let (cert_branch, cert_result) = sql
        .split("WHEN ")
        .find(|part| part.contains("filing_certificate_targets"))
        .and_then(|part| part.split_once(" THEN "))
        .expect("certificate visibility branch");
    assert!(
        cert_branch.contains(r#""d"."scope" = 'personal'"#)
            && cert_branch.contains(r#""d"."kind" = 'certificate'"#)
            && cert_branch.contains("filing_certificate_targets"),
        "{cert_branch}"
    );
    assert!(!cert_branch.contains("uploaded_by"), "{cert_branch}");
    assert!(
        cert_result
            .trim_start()
            .to_ascii_uppercase()
            .starts_with("TRUE"),
        "{cert_result}"
    );
    assert_eq!(sql.matches("company_lecturer_blocks").count(), 2, "{sql}");
}

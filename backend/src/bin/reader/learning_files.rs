//! Course file visibility is independent of knowing a version or resource ID.
//! Intermediate document and course facts are only consumed through narrower views.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn learning_file_documents() -> SelectStatement {
    let invoice = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "company_invoice_intakes"))
            .and_where(Expr::col("document_id").equals(("d", "id")))
            .take(),
    );
    Query::select()
        .columns([
            ("d", "id"),
            ("d", "owner_id"),
            ("d", "kind"),
            ("d", "uploaded_by"),
            ("d", "scope"),
            ("d", "deleted_at"),
            ("d", "status"),
            ("d", "current_version_id"),
            ("d", "original_name"),
        ])
        .expr_as(crate::file_receipts::unfenced(), "unfenced")
        .expr_as(
            Expr::col(("d", "message_only")).not().and(invoice.not()),
            "restorable",
        )
        .from_as(("public", "documents"), "d")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(crate::file_receipts::outside_support_and_billing())
        .and_where(
            Expr::col(("i", "edition"))
                .eq("internal")
                .or(crate::outline_dao::outside_exam_and_attendance()),
        )
        .take()
}
mod content {
    //! Visible learning files and versioned metadata projections.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn learning_file_visible() -> SelectStatement {
        Query::select()
            .column(("r", sea_query::Asterisk))
            .from_as(("private", "learning_file_resources"), "r")
            .and_where(Expr::col(("r", "premium")).or(
                Expr::col(("r", "standard_file")).and(Expr::col(("r", "category")).eq("material")),
            ))
            .take()
    }
    pub(super) fn learning_file_history() -> SelectStatement {
        Query::select()
            .columns([
                ("m", "resource_id"),
                ("m", "revision"),
                ("m", "content"),
                ("m", "changed_at"),
            ])
            .from_as(("private", "course_material_metadata_revisions"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_visible"),
                "r",
                Expr::col(("r", "id")).equals(("m", "resource_id")),
            )
            .and_where(Expr::col(("r", "manager")).or(Expr::col(("r", "teacher"))))
            .take()
    }
    pub(super) fn learning_file_revisions() -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("m", "revision")])
            .from_as(("private", "learning_file_visible"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_material_metadata_revisions"),
                "m",
                Expr::col(("m", "resource_id")).equals(("r", "id")),
            )
            .take()
    }
    pub(super) fn learning_file_metadata() -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("m", "revision"), ("m", "content")])
            .from_as(("private", "learning_file_visible"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_material_metadata_revisions"),
                "m",
                Expr::col(("m", "resource_id")).equals(("r", "id")),
            )
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "course_material_metadata_revisions"), "newer")
                        .and_where(Expr::col(("newer", "resource_id")).equals(("r", "id")))
                        .and_where(
                            Expr::col(("newer", "revision")).gt(Expr::col(("m", "revision"))),
                        )
                        .take(),
                )
                .not(),
            )
            .take()
    }
    pub(super) fn learning_file_pin_versions() -> SelectStatement {
        Query::select()
            .columns([("p", "run_id"), ("p", "revision")])
            .from_as(("private", "learning_file_publishers"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "lms_course_competency_pins"),
                "p",
                Expr::col(("p", "run_id")).equals(("c", "id")),
            )
            .and_where(Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))))
            .take()
    }
    pub(super) fn learning_file_pinned_framework() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "run_id"),
                ("p", "revision"),
                ("p", "framework_id"),
                ("p", "framework_revision"),
            ])
            .expr_as(
                Expr::col(("d", "content")).binary(
                    sea_query::extension::postgres::PgBinOper::GetJsonField,
                    "competencies",
                ),
                "competencies",
            )
            .from_as(("private", "learning_file_publishers"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("private", "lms_course_competency_pins"),
                "p",
                Expr::col(("p", "run_id")).equals(("c", "id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "lms_competency_framework_revisions"),
                "d",
                Expr::col(("d", "framework_id"))
                    .equals(("p", "framework_id"))
                    .and(Expr::col(("d", "revision")).equals(("p", "framework_revision"))),
            )
            .and_where(Expr::col(("c", "manager")).or(Expr::col(("c", "teacher"))))
            .take()
    }
}
#[path = "learning_files/lock.rs"]
mod lock;
mod resources {
    use crate::commands::uid;
    use sea_query::JoinType::InnerJoin;
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    fn col(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    pub(super) fn learning_file_fences() -> SelectStatement {
        let target = col("op", "target_id");
        let kind = col("op", "kind");
        let operations = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(
                kind.clone()
                    .eq("document")
                    .and(target.clone().equals(("d", "id")))
                    .or(col("op", "status").ne("completed").and(
                        kind.clone()
                            .eq("account")
                            .and(
                                target
                                    .clone()
                                    .is_in([col("d", "owner_id"), col("d", "uploaded_by")]),
                            )
                            .or(kind
                                .clone()
                                .eq("job")
                                .and(target.clone().equals(("d", "job_id"))))
                            .or(kind.eq("chat_room").and(target.equals(("d", "room_id")))),
                    )),
            )
            .take();
        let storage = Query::select()
            .expr(1)
            .from_as(("public", "document_versions"), "dv")
            .join_as(
                InnerJoin,
                ("private", "deletion_storage_fences"),
                "fence",
                col("fence", "path")
                    .equals(("dv", "object_path"))
                    .and(col("fence", "bucket").is_in(["portal-clean", "portal-quarantine"])),
            )
            .and_where(col("dv", "document_id").equals(("d", "id")))
            .take();
        Query::select()
            .column(("d", "id"))
            .from_as(("public", "documents"), "d")
            .and_where(Expr::exists(operations).or(Expr::exists(storage)))
            .take()
    }
    pub(super) fn learning_file_resources() -> SelectStatement {
        let evidence = Query::select()
            .expr(1)
            .from_as(("private", "course_attendance_evidence"), "e")
            .and_where(
                col("e", "version_id")
                    .equals(("v", "id"))
                    .or(col("e", "resource_id").equals(("r", "id"))),
            )
            .take();
        let exam = Query::select()
            .expr(1)
            .from_as(("private", "course_exam_documents"), "e")
            .and_where(col("e", "version_id").equals(("v", "id")))
            .take();
        let deletion = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(col("op", "status").ne("completed"))
            .and_where(col("op", "target_id").is_in([
                col("r", "id"),
                col("r", "run_id"),
                col("r", "version_id"),
                col("r", "created_by"),
                col("c", "organisation_id"),
            ]))
            .take();
        let material = col("d", "kind").eq("material");
        let standard = material
            .clone()
            .and(col("v", "status").eq("clean"))
            .and(col("d", "deleted_at").is_null())
            .and(Expr::exists(evidence).not())
            .and(Expr::exists(exam).not());
        let owned = col("d", "owner_id")
            .eq(uid())
            .and(col("d", "uploaded_by").eq(uid()))
            .and(col("v", "uploaded_by").eq(uid()))
            .and(col("d", "scope").eq("personal"))
            .and(material);
        let scanner: Expr = Func::cust("nullif")
            .arg(Func::cust("btrim").arg(col("v", "scanner_version")))
            .arg("")
            .into();
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "run_id"),
                ("r", "category"),
                ("r", "audience"),
                ("r", "ownership_kind"),
            ])
            .expr_as(col("r", "created_by").eq(uid()), "mine")
            .columns([
                ("c", "title"),
                ("c", "organisation_id"),
                ("c", "organisation_name"),
                ("c", "edition"),
                ("c", "manager"),
                ("c", "teacher"),
                ("c", "client"),
                ("c", "premium"),
                ("c", "writable"),
            ])
            .expr_as(col("v", "id"), "version_id")
            .columns([("v", "original_name"), ("v", "version")])
            .expr_as(col("v", "status").cast_as("text"), "status")
            .expr_as(col("v", "sha256").is_not_null(), "hashed")
            .expr_as(
                col("v", "sha256").binary(PgBinOper::Regex, "^[0-9a-f]{64}$"),
                "valid_hash",
            )
            .expr_as(scanner.is_not_null(), "scanned")
            .columns([("d", "deleted_at"), ("d", "unfenced")])
            .expr_as(owned, "owned")
            .expr_as(standard, "standard_file")
            .from_as(("private", "course_resources"), "r")
            .join_as(
                InnerJoin,
                ("private", "learning_file_context"),
                "c",
                col("c", "id").equals(("r", "run_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                col("v", "id").equals(("r", "version_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                col("d", "id").equals(("v", "document_id")),
            )
            .and_where(col("r", "removed_at").is_null())
            .and_where(col("d", "unfenced"))
            .and_where(Expr::exists(deletion).not())
            .and_where(
                col("c", "manager")
                    .or(col("c", "teacher"))
                    .or(col("c", "client").and(col("r", "audience").is_in(["all", "client"])))
                    .or(col("c", "learner")
                        .and(col("r", "audience").is_in(["all", "participants"]))),
            )
            .take()
    }

    pub(super) fn learning_file_publishers() -> SelectStatement {
        Query::select()
            .columns([
                "id",
                "organisation_id",
                "title",
                "edition",
                "installed_release",
                "writable",
                "premium",
                "manager",
                "client",
                "teacher",
            ])
            .from(("private", "learning_file_context"))
            .and_where(
                Expr::col("manager")
                    .or(Expr::col("teacher"))
                    .or(Expr::col("client")),
            )
            .take()
    }
}
mod retained {
    use crate::commands::{path, selected_uuid, setting_uuid, uid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement, UnionType};

    pub(super) fn learning_file_retained_scope() -> SelectStatement {
        let premium = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "company_premium_settings"), "p")
            .and_where(Expr::col(("p", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("p", "enabled")).eq(true))
            .and_where(Expr::col(("p", "activation")).eq(true))
            .take();
        let admin = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").eq("admin"))
            .take();
        let internal = Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_installation"))
            .and_where(Expr::col("edition").eq("internal"))
            .and_where(Expr::col("enabled").eq(true))
            .take();
        Query::select()
            .expr(Expr::col(("r", "id")))
            .expr_as(Expr::col(("o", "id")), "org")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id")).equals(("r", "organisation_id")),
            )
            .and_where(Expr::col(("r", "id")).eq(setting_uuid("luminovia.material_run")))
            .and_where(Expr::col(("o", "id")).eq(setting_uuid("luminovia.material_org")))
            .and_where(path().eq("/rpc/inspect_retained_course_files"))
            .and_where(Expr::exists(admin))
            .and_where(Expr::exists(internal))
            .and_where(
                Expr::col(("o", "archived_at"))
                    .is_not_null()
                    .or(Expr::not(Expr::exists(premium))),
            )
            .take()
    }
    pub(super) fn learning_file_retained() -> SelectStatement {
        let mut resources = Query::select()
            .expr_as(Expr::val("material"), "kind")
            .columns(["id", "run_id", "version_id", "audience"])
            .expr_as(Expr::col("removed_at").is_not_null(), "withdrawn")
            .from(("private", "course_resources"))
            .and_where(Expr::col("category").eq("material"))
            .take();
        let exams = Query::select()
            .expr_as(Expr::val("exam"), "kind")
            .columns(["id", "run_id", "version_id", "audience"])
            .expr(Expr::col("removed_at").is_not_null())
            .from(("private", "course_exam_documents"))
            .take();
        let files = resources.union(UnionType::All, exams).take();
        let fence = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_file_fences"), "b")
            .and_where(Expr::col(("b", "id")).equals(("d", "id")))
            .take();
        Query::select()
            .columns([("f", "kind"), ("f", "id")])
            .expr_as(Expr::col(("v", "id")), "version_id")
            .columns([
                ("v", "version"),
                ("v", "original_name"),
                ("f", "audience"),
                ("f", "withdrawn"),
            ])
            .from_subquery(files, "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_retained_scope"),
                "s",
                Expr::col(("s", "id")).equals(("f", "run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("f", "version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "deleted_at")).is_null()),
            )
            .and_where(Expr::not(Expr::exists(fence)))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
            .and_where(Expr::col(("v", "size_bytes")).between(1, 104857600))
            .and_where(
                Expr::col(("f", "kind"))
                    .ne("exam")
                    .or(Expr::col(("v", "mime_type")).eq("application/pdf")),
            )
            .take()
    }
    pub(super) fn learning_file_writer() -> SelectStatement {
        Query::select()
            .column(("a", sea_query::Asterisk))
            .from_as(("private", "learning_file_publishers"), "a")
            .and_where(Expr::col(("a", "writable")))
            .and_where(selected_uuid(
                Expr::col(("a", "id")),
                "luminovia.material_runs",
            ))
            .and_where(
                path()
                    .eq("/rpc/academy_course_material_action")
                    .and(Expr::col(("a", "edition")).ne("internal"))
                    .or(path()
                        .is_in([
                            "/rpc/set_course_material_metadata",
                            "/rpc/reuse_course_material",
                        ])
                        .and(Expr::col(("a", "manager")).or(Expr::col(("a", "teacher"))))),
            )
            .take()
    }
    pub(super) fn learning_file_withdraw_standard() -> SelectStatement {
        let evidence = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_attendance_evidence"), "e")
            .and_where(
                Expr::col(("e", "resource_id"))
                    .equals(("r", "id"))
                    .or(Expr::col(("e", "version_id")).equals(("v", "id"))),
            )
            .take();
        let exam = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take();
        Query::select()
            .column(("r", "id"))
            .from_as(("private", "course_resources"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_writer"),
                "a",
                Expr::col(("a", "id")).equals(("r", "run_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id")).equals(("r", "version_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "learning_file_documents"),
                "d",
                Expr::col(("d", "id")).equals(("v", "document_id")),
            )
            .and_where(Expr::col(("r", "id")).eq(setting_uuid("luminovia.material_resource")))
            .and_where(Expr::col(("r", "created_by")).eq(uid()))
            .and_where(Expr::col(("r", "removed_at")).is_null())
            .and_where(Expr::col(("r", "category")).eq("material"))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::not(Expr::exists(evidence)))
            .and_where(Expr::not(Expr::exists(exam)))
            .take()
    }
    pub(super) fn learning_file_version() -> SelectStatement {
        let v = |field| Expr::col(("v", field));
        let a = |field| Expr::col(("a", field));
        let d = |field| Expr::col(("d", field));
        let version = |relation| {
            Query::select()
                .expr(1)
                .from_as(("private", relation), "x")
                .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
                .take()
        };
        let standard = Expr::exists(version("course_attendance_evidence"))
            .not()
            .and(Expr::exists(version("course_exam_documents")).not());
        let visible = version("learning_file_visible")
            .and_where(Expr::col(("x", "run_id")).equals(("a", "id")))
            .and_where(Expr::col(("x", "manager")).or(Expr::col(("x", "teacher"))))
            .take();
        let hash = v("sha256").binary(PgBinOper::Regex, "^[0-9a-f]{64}$");
        let internal = a("edition").eq("internal");
        let scanner: Expr = Func::cust("nullif")
            .arg(Func::cust("btrim").arg(v("scanner_version")))
            .arg("")
            .into();
        let metadata = path()
            .eq("/rpc/set_course_material_metadata")
            .and(Expr::exists(visible))
            .and(internal.clone().or(hash.clone()));
        let recorded = version("academy_course_material_intake")
            .and_where(Expr::col(("x", "run_id")).equals(("a", "id")))
            .and_where(Expr::col(("x", "purpose")).eq("material"))
            .and_where(Expr::col(("x", "release_commit")).equals(("a", "installed_release")))
            .and_where(Expr::col(("x", "expected_sha256")).equals(("v", "sha256")))
            .take();
        let eligible_intake = path()
            .eq("/rpc/reuse_course_material")
            .or(a("teacher").and(Expr::exists(version("academy_course_material_intake")).not()))
            .or(Expr::exists(recorded));
        let personal = d("kind")
            .eq("material")
            .and(d("scope").eq("personal"))
            .and(d("owner_id").eq(uid()))
            .and(d("uploaded_by").eq(uid()))
            .and(v("uploaded_by").eq(uid()))
            .and(hash)
            .and(internal.or(scanner.is_not_null()))
            .and(eligible_intake);
        let allowed = Query::select()
            .expr(1)
            .from_as(("private", "learning_file_writer"), "a")
            .and_where(metadata.or(personal))
            .take();
        Query::select()
            .column(("v", "id"))
            .expr_as(d("id"), "document_id")
            .expr_as(standard, "standard_file")
            .from_as(("private", "learning_file_documents"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                v("document_id").equals(("d", "id")),
            )
            .and_where(v("id").eq(setting_uuid("luminovia.material_version")))
            .and_where(d("unfenced"))
            .and_where(d("deleted_at").is_null())
            .and_where(v("status").eq("clean"))
            .and_where(Expr::exists(allowed))
            .take()
    }
}
mod scope {
    use crate::{
        commands::{scalar_field, uid},
        reader_scope::{grant, material_learner, material_teacher, operational},
    };
    use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

    pub(super) fn learning_file_personal() -> SelectStatement {
        Query::select()
            .columns(["id", "original_name", "deleted_at", "restorable"].map(|f| ("d", f)))
            .from_as(("private", "learning_file_documents"), "d")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("d", "current_version_id"))
                    .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
            )
            .and_where(Expr::col(("d", "owner_id")).eq(uid()))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("d", "status")).eq("clean"))
            .and_where(Expr::col(("d", "unfenced")))
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).is_not_null())
            .and_where(operational())
            .and_where(scalar_field("reader_installation", "edition").eq("internal"))
            .take()
    }

    fn run_in(relation: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", relation), "visible")
                .and_where(Expr::col(("visible", "id")).equals(("r", "id")))
                .take(),
        )
    }
    pub(super) fn learning_file_context() -> SelectStatement {
        let internal = Expr::col(("i", "edition")).eq("internal");
        let now = Expr::from(Func::cust("pg_catalog.statement_timestamp"));
        let writable = internal
            .clone()
            .or(now.clone().lt(Expr::col(("i", "expires_at"))));
        let premium = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_premium_settings"), "p")
                .and_where(Expr::col(("p", "organisation_id")).equals(("o", "id")))
                .and_where(Expr::col(("p", "enabled")))
                .and_where(Expr::col(("p", "activation")))
                .take(),
        );
        let modules = Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
        let client = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_lms_clients"), "x")
                .and_where(Expr::col(("x", "organisation_id")).equals(("o", "id")))
                .take(),
        );
        let licence = internal
            .clone()
            .not()
            .and(Expr::col(("i", "installed_release")).equals(("i", "licensed_release")))
            .and(Expr::col(("i", "starts_at")).lte(now.clone()))
            .and(now.lt(Expr::col(("i", "grace_until"))));
        Query::select()
            .columns([
                ("r", "id"),
                ("r", "organisation_id"),
                ("t", "title"),
                ("i", "edition"),
                ("i", "installed_release"),
            ])
            .expr_as(
                Expr::case(run_in("reader_customer_runs"), Expr::col(("o", "name"))),
                "organisation_name",
            )
            .expr_as(writable, "writable")
            .expr_as(
                Expr::case(internal.clone(), premium)
                    .finally(Func::coalesce([modules, Expr::val(false)])),
                "premium",
            )
            .expr_as(grant("courses.manage"), "manager")
            .expr_as(client, "client")
            .expr_as(material_learner(), "learner")
            .expr_as(material_teacher(), "teacher")
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                InnerJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(run_in("reader_fenced_runs").not())
            .and_where(internal.and(Expr::col(("i", "enabled"))).or(licence))
            .take()
    }
}
mod write {
    use crate::commands::{Commands, member, path, scalar_field, setting, setting_uuid, uid};
    use sea_query::JoinType::InnerJoin;
    use sea_query::{Expr, ExprTrait, Query};

    fn writer(routes: [&'static str; 2]) -> Expr {
        path().is_in(routes).and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "learning_file_writer"))
                .take(),
        ))
    }
    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let run_access = || member("run_id", "learning_file_writer", "id");
        let shares = Expr::col("run_id")
            .eq(setting_uuid("luminovia.material_run"))
            .and(run_access())
            .and(Expr::col("version_id").eq(scalar_field("learning_file_version", "id")))
            .and(Expr::col("audience").eq(setting("luminovia.material_audience")));
        let personal_versions = Query::select()
            .column(("v", "id"))
            .from_as(("public", "document_versions"), "v")
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id")).equals(("v", "document_id")),
            )
            .and_where(Expr::col(("d", "owner_id")).eq(uid()))
            .and_where(Expr::col(("d", "uploaded_by")).eq(uid()))
            .and_where(Expr::col(("v", "uploaded_by")).eq(uid()))
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .take();
        let withdraw = path()
            .eq("/rpc/academy_course_material_action")
            .and(run_access())
            .and(Expr::col("id").eq(setting_uuid("luminovia.material_resource")))
            .and(Expr::col("created_by").eq(uid()))
            .and(Expr::col("version_id").in_subquery(personal_versions));
        let audit = Expr::col("actor_id").eq(uid()).and(
            Expr::col("action")
                .eq("course.resource_share")
                .and(member("resource_id", "material_publish_shares", "id"))
                .or(Expr::col("action").eq("course.resource_remove").and(member(
                    "resource_id",
                    "material_publish_withdraw",
                    "id",
                ))),
        );
        c.install_built(
            "material_publish_",
            writer([
                "/rpc/academy_course_material_action",
                "/rpc/reuse_course_material",
            ]),
            &[
                (
                    "shares",
                    "id,run_id,version_id,audience,category,ownership_kind,created_by,removed_at",
                    "private.course_resources",
                    shares,
                    "select,insert,update(category,removed_at)",
                ),
                (
                    "withdraw",
                    "id,version_id,run_id,ownership_kind,category,removed_at",
                    "private.course_resources",
                    withdraw,
                    "select,update(removed_at)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    audit,
                    "insert",
                ),
            ],
        )?;
        c.install_built(
            "material_edit_",
            writer([
                "/rpc/set_course_material_metadata",
                "/rpc/reuse_course_material",
            ]),
            &[
                (
                    "revisions",
                    "resource_id,revision,content,changed_by",
                    "private.course_material_metadata_revisions",
                    Expr::col("changed_by").eq(uid()).and(member(
                        "resource_id",
                        "material_lock_source",
                        "id",
                    )),
                    "insert",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(Expr::col("action").eq("course.material_metadata_revised"))
                        .and(member("resource_id", "material_lock_source", "id")),
                    "insert",
                ),
            ],
        )
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("learning_file_fences", resources::learning_file_fences()),
    built_view!("learning_file_documents", learning_file_documents()),
    built_view!("learning_file_personal", scope::learning_file_personal()),
    built_view!("learning_file_context", scope::learning_file_context()),
    built_view!(
        "learning_file_publishers",
        resources::learning_file_publishers()
    ),
    built_view!(
        "learning_file_resources",
        resources::learning_file_resources()
    ),
    built_view!("learning_file_visible", content::learning_file_visible()),
    built_view!("learning_file_history", content::learning_file_history()),
    built_view!(
        "learning_file_revisions",
        content::learning_file_revisions()
    ),
    built_view!("learning_file_metadata", content::learning_file_metadata()),
    built_view!(
        "learning_file_pin_versions",
        content::learning_file_pin_versions()
    ),
    built_view!(
        "learning_file_pinned_framework",
        content::learning_file_pinned_framework()
    ),
    built_view!(
        "learning_file_retained_scope",
        retained::learning_file_retained_scope()
    ),
    built_view!("learning_file_retained", retained::learning_file_retained()),
    built_view!("learning_file_writer", retained::learning_file_writer()),
    built_view!(
        "learning_file_withdraw_standard",
        retained::learning_file_withdraw_standard()
    ),
    built_view!("learning_file_version", retained::learning_file_version()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    lock::commands(c)?;
    write::commands(c)
}

#[test]
fn learning_file_versions_keep_authorization_and_historical_fences() {
    use sea_query::PostgresQueryBuilder;
    let version = retained::learning_file_version().to_string(PostgresQueryBuilder);
    assert!(version.contains(r#""private"."learning_file_writer""#));
    assert!(version.contains(r#""x"."expected_sha256" = "v"."sha256""#));
    assert!(version.contains(r#""d"."unfenced""#));
    let fences = resources::learning_file_fences().to_string(PostgresQueryBuilder);
    assert!(fences.contains(r#""fence"."path" = "dv"."object_path""#));
    assert!(fences.contains(r#""dv"."document_id" = "d"."id""#));
}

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

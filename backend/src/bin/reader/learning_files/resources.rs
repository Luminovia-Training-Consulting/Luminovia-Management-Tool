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
                .or(col("c", "learner").and(col("r", "audience").is_in(["all", "participants"]))),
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

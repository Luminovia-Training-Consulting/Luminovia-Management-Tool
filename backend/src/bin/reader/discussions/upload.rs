use crate::commands::uid;
use sea_query::{
    Expr, ExprTrait, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn discussion_upload() -> SelectStatement {
    let intake = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "academy_course_material_intake"), "x")
            .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
            .and_where(Expr::col(("x", "room_id")).equals(("r", "id")))
            .and_where(Expr::col(("x", "run_id")).equals(("r", "course_run_id")))
            .and_where(Expr::col(("x", "purpose")).eq("course_chat"))
            .and_where(Expr::col(("x", "expected_sha256")).equals(("v", "sha256")))
            .and_where(Expr::col(("x", "release_commit")).equals(("r", "installed_release")))
            .take(),
    );
    let receipt = super::file_receipt().or(Expr::col(("r", "edition"))
        .is_in(["customer-managed", "customer-self-hosted"])
        .and(super::academy_receipt()));
    let fences = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_file_fences"), "f")
            .and_where(Expr::col(("f", "id")).equals(("d", "id")))
            .take(),
    );
    Query::select()
        .column(("d", "id"))
        .expr_as(Expr::col(("v", "id")), "version_id")
        .from_as(("private", "discussion_poster"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("r", "doc_key"))
                .and(Expr::col(("d", "room_id")).equals(("r", "id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("r", "version_key"))
                .and(Expr::col(("v", "document_id")).equals(("d", "id")))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("v", "version")).eq(1)),
        )
        .and_where(Expr::col(("r", "route")).eq("/rpc/send_course_chat_attachment"))
        .and_where(Expr::col(("d", "owner_id")).eq(uid()))
        .and_where(Expr::col(("d", "uploaded_by")).eq(uid()))
        .and_where(Expr::col(("d", "scope")).eq("room"))
        .and_where(Expr::col(("d", "kind")).eq("chat"))
        .and_where(Expr::col(("d", "message_only")))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(fences.not())
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(
            Expr::col(("r", "internal")).or(Expr::col(("v", "uploaded_by"))
                .eq(uid())
                .and(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
                .and(receipt)
                .and(intake)),
        )
        .take()
}

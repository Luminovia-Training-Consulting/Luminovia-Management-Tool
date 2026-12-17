use crate::commands::uid;
use sea_query::{
    BinOper, Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};
fn x(name: &'static str) -> Expr {
    Expr::col(("x", name))
}
fn f(name: &'static str) -> Expr {
    Expr::col(("f", name))
}
fn c(name: &'static str) -> Expr {
    Expr::col(("c", name))
}
fn d(name: &'static str) -> Expr {
    Expr::col(("d", name))
}
fn v(name: &'static str) -> Expr {
    Expr::col(("v", name))
}
fn referenced(table: &'static str, field: &'static str, value: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", table))
            .and_where(Expr::col(field).eq(value))
            .take(),
    )
}
fn ordinary_version() -> Expr {
    referenced("course_attendance_evidence", "version_id", v("id"))
        .not()
        .and(referenced("course_exam_documents", "version_id", v("id")).not())
}

pub(super) fn reader_ws_files() -> SelectStatement {
    let acknowledged = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_resource_acknowledgements"), "a")
            .and_where(Expr::col(("a", "resource_id")).eq(x("id")))
            .and_where(Expr::col(("a", "user_id")).eq(uid()))
            .take(),
    );
    let permitted = c("staff")
        .or(x("audience").eq("all"))
        .or(c("client").and(x("audience").eq("client")))
        .or(c("learner").and(x("audience").eq("participants")));
    let own_material = c("teacher")
        .and(x("created_by").eq(uid()))
        .and(d("scope").eq("personal"))
        .and(d("kind").eq("material"))
        .and(d("owner_id").eq(uid()))
        .and(d("uploaded_by").eq(uid()))
        .and(v("uploaded_by").eq(uid()));
    let academy_owner = x("created_by").eq(uid()).and(
        c("manager")
            .or(c("client").and(x("ownership_kind").eq("company")))
            .or(c("teacher").and(x("ownership_kind").eq("lecturer"))),
    );
    let deletion_scope = Expr::exists(
        Query::select()
            .expr(1)
            .from_function(
                Func::cust("pg_catalog.jsonb_array_elements").arg(Expr::col(("op", "scope"))),
                "e",
            )
            .and_where(
                Expr::col("e")
                    .binary(PgBinOper::CastJsonField, "table")
                    .eq("private.course_resources"),
            )
            .take(),
    );
    let removal = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(Expr::col(("op", "status")).ne("completed"))
            .and_where(
                Expr::col(("op", "target_id"))
                    .is_in([
                        x("id"),
                        v("id"),
                        c("id"),
                        d("id"),
                        d("owner_id"),
                        d("uploaded_by"),
                        c("organisation_id"),
                        x("created_by"),
                    ])
                    .or(deletion_scope),
            )
            .take(),
    );
    Query::select()
        .columns([
            ("x", "id"),
            ("x", "run_id"),
            ("x", "ownership_kind"),
            ("x", "category"),
            ("x", "audience"),
            ("x", "created_at"),
        ])
        .expr_as(v("id"), "version_id")
        .expr_as(v("original_name"), "name")
        .columns([("v", "version"), ("v", "sha256")])
        .expr_as(acknowledged, "acknowledged")
        .expr_as(
            referenced("course_attendance_evidence", "resource_id", x("id")),
            "evidence",
        )
        .columns([
            ("c", "internal"),
            ("c", "client"),
            ("c", "manager"),
            ("c", "premium"),
            ("c", "standard"),
            ("d", "unfenced"),
        ])
        .expr_as(permitted, "permitted")
        .expr_as(own_material, "own_material")
        .expr_as(academy_owner, "academy_owner")
        .expr_as(
            d("kind").eq("material").and(ordinary_version()),
            "standard_file",
        )
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("private", "course_resources"),
            "x",
            x("run_id").eq(c("id")).and(x("removed_at").is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            v("id").eq(x("version_id")).and(v("status").eq("clean")),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_file_documents"),
            "d",
            d("id").eq(v("document_id")).and(d("deleted_at").is_null()),
        )
        .and_where(c("standard"))
        .and_where(removal.not())
        .take()
}

pub(super) fn ws_files() -> SelectStatement {
    let version = Query::select()
        .columns([("f", "version_id"), ("f", "sha256")])
        .and_where(f("permitted"))
        .take();
    let removable = f("sha256").is_not_null().and(f("unfenced"));
    let hidden_company = f("internal")
        .and(f("client"))
        .and(f("ownership_kind").eq("company"))
        .and(f("audience").is_in(["staff", "participants"]))
        .and(
            f("category")
                .eq("material")
                .or(f("category").eq("report").and(f("premium"))),
        )
        .and(f("standard_file"))
        .and(f("evidence").not())
        .and(removable.clone());
    let manage = Expr::col(("h", "manage"));
    let can_remove = f("evidence").not().and(
        f("internal")
            .binary(BinOper::Custom("IS"), false)
            .and(f("academy_owner"))
            .or(f("internal").binary(BinOper::Custom("IS NOT"), false).and(
                f("manager")
                    .or(f("own_material"))
                    .or(manage.clone())
                    .or(f("client")
                        .and(f("audience").is_in(["client", "all"]))
                        .and(removable)),
            )),
    );
    Query::select()
        .columns([
            ("f", "id"),
            ("f", "name"),
            ("visible", "version_id"),
            ("f", "version"),
            ("visible", "sha256"),
            ("f", "ownership_kind"),
            ("f", "category"),
            ("f", "audience"),
        ])
        .expr_as(f("permitted").and(f("acknowledged")), "acknowledged")
        .column(("f", "created_at"))
        .expr_as(f("permitted").not(), "hidden")
        .expr_as(can_remove, "can_remove")
        .from_as(("private", "reader_ws_files"), "f")
        .join_lateral(LeftJoin, version, "visible", Expr::val(true))
        .join_lateral(
            InnerJoin,
            Query::select().expr_as(hidden_company, "manage").take(),
            "h",
            Expr::val(true),
        )
        .and_where(
            f("permitted")
                .and(f("premium").or(f("category").eq("material").and(f("standard_file"))))
                .or(manage),
        )
        .take()
}

fn run_job() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("doc", "job_id")))
            .and_where(Expr::col(("j", "course_run_id")).eq(c("id")))
            .take(),
    )
}
fn own_document(alias: &'static str) -> Expr {
    Expr::col((alias, "scope"))
        .eq("personal")
        .and(Expr::col((alias, "owner_id")).eq(uid()))
}
fn live_material() -> Expr {
    d("kind")
        .eq("material")
        .and(d("deleted_at").is_null())
        .and(v("status").eq("clean"))
}

pub(super) fn ws_share() -> SelectStatement {
    let installed = Expr::from(
        Query::select()
            .expr(Expr::col("edition").ne("internal").or(Expr::col("enabled")))
            .from(("private", "reader_installation"))
            .take(),
    );
    Query::select()
        .column(("v", "id"))
        .expr_as(v("original_name"), "name")
        .column(("v", "version"))
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "doc",
            own_document("doc").or(run_job()),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_file_documents"),
            "d",
            d("id").equals(("doc", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            v("document_id").eq(d("id")),
        )
        .and_where(c("manager"))
        .and_where(live_material())
        .and_where(c("premium").or(installed.and(d("unfenced")).and(ordinary_version())))
        .take()
}

pub(super) fn ws_share_source() -> SelectStatement {
    Query::select()
        .column(("v", "id"))
        .expr_as(d("id"), "document_id")
        .from_as(("private", "ws_writer"), "c")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            v("id").eq(c("version_key")),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_file_documents"),
            "d",
            d("id").eq(v("document_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "doc",
            Expr::col(("doc", "id")).eq(d("id")),
        )
        .and_where(c("staff").or(c("client")))
        .and_where(c("operation").eq("resource_share"))
        .and_where(live_material())
        .and_where(v("sha256").is_not_null())
        .and_where(own_document("d").or(c("manager").and(run_job())))
        .and_where(c("premium").or(ordinary_version()))
        .take()
}

#[test]
fn management_does_not_expose_hidden_file_digest() {
    let sql = ws_files().to_string(sea_query::PostgresQueryBuilder);
    assert!(
        sql.contains(r#"LATERAL (SELECT "f"."version_id", "f"."sha256" WHERE "f"."permitted")"#)
    );
    assert!(sql.contains(r#""f"."internal" IS NOT FALSE"#));
}

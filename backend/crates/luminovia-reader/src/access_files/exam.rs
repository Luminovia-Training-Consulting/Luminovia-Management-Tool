use crate::commands::setting;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

fn now() -> Expr {
    Func::cust("pg_catalog.statement_timestamp").into()
}

fn pin(name: &'static str, ty: &'static str) -> Expr {
    Expr::from(Func::cust("NULLIF").arg(setting(name)).arg("")).cast_as(ty)
}

fn exam_route() -> Expr {
    Expr::col(("a", "route"))
        .eq("/rpc/course_document_access")
        .and(Expr::col(("a", "kind")).eq("exam"))
}

fn allowance(mut query: SelectStatement) -> SelectStatement {
    query
        .from_as(("private", "access_file_keys"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_documents"),
            "e",
            Expr::col(("e", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("e", "removed_at")).is_null())
                .and(Expr::col(("e", "audience")).eq("students")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id")).equals(("e", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_settings"),
            "s",
            Expr::col(("s", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("s", "required"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_timed_exams"),
            "t",
            Expr::col(("t", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("t", "published_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_time_revisions"),
            "allowance",
            Expr::col(("allowance", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("allowance", "participant_id")).equals(("a", "id"))),
        )
        .and_where(Expr::col(("c", "learner")))
        .and_where(Expr::col(("c", "premium")))
        .and_where(Expr::col(("t", "starts_at")).lte(now()))
        .and_where(exam_route());
    query
}

pub(super) fn access_file_exam_revisions() -> SelectStatement {
    allowance(Query::select().column(("allowance", "revision")).take())
}

pub(super) fn access_file_exam_window() -> SelectStatement {
    let newer = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_exam_time_revisions"), "newer")
        .and_where(Expr::col(("newer", "run_id")).equals(("c", "id")))
        .and_where(Expr::col(("newer", "participant_id")).equals(("a", "id")))
        .and_where(Expr::col(("newer", "revision")).gt(Expr::col(("allowance", "revision"))))
        .take();
    allowance(
        Query::select()
            .column(("c", "id"))
            .expr_as(Expr::col(("a", "id")), "actor")
            .columns([
                ("t", "version"),
                ("t", "ends_at"),
                ("allowance", "revision"),
            ])
            .expr_as(
                Expr::col(("allowance", "extra_minutes")).cast_as("integer"),
                "extra_minutes",
            )
            .take(),
    )
    .and_where(Expr::col(("allowance", "revision")).eq(pin("luminovia.exam_revision", "integer")))
    .and_where(Expr::exists(newer).not())
    .and_where(Expr::col(("allowance", "extra_minutes")).gt(0))
    .take()
}

fn selection() -> Expr {
    let permitted = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "access_file_exam_window"), "win")
            .and_where(Expr::col(("win", "id")).equals(("c", "id")))
            .and_where(Expr::col(("win", "actor")).equals(("a", "id")))
            .and_where(Expr::col(("win", "version")).equals(("t", "version")))
            .and_where(
                Expr::col("win")
                    .cast_as("text")
                    .eq(setting("luminovia.exam_window_key")),
            )
            .and_where(now().lt(pin("luminovia.exam_window_end", "timestamptz")))
            .take(),
    );
    let time = Expr::col(("t", "run_id"))
        .is_null()
        .or(Expr::col(("t", "published_at"))
            .is_null()
            .and(now().gte(Expr::col(("t", "starts_at"))))
            .and(now().lt(Expr::col(("t", "ends_at"))).or(permitted)));
    let newer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "newer")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_exam_documents"),
                "x",
                Expr::col(("x", "version_id")).equals(("newer", "id")),
            )
            .and_where(Expr::col(("newer", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("newer", "version")).gt(Expr::col(("v", "version"))))
            .and_where(Expr::col(("x", "run_id")).equals(("c", "id")))
            .and_where(Expr::col(("x", "audience")).eq("students"))
            .take(),
    );
    let staff = Expr::col(("c", "manager")).or(Expr::col(("c", "teacher")));
    let learner = Expr::col(("c", "learner"))
        .and(Expr::col(("settings", "required")))
        .and(time)
        .and(newer.not());
    Expr::col(("e", "audience"))
        .eq("exam_staff")
        .and(staff.clone())
        .or(Expr::col(("e", "audience"))
            .eq("students")
            .and(staff.or(Expr::col(("c", "client"))).or(learner)))
}

fn external() -> Expr {
    let document_link = |table, filter| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "u",
                    Expr::col(("u", "id")).equals(("x", "version_id")),
                )
                .and_where(Expr::col(("u", "document_id")).equals(("d", "id")))
                .and_where(filter)
                .take(),
        )
    };
    let direct = |table| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .and_where(Expr::col(("x", "document_id")).equals(("d", "id")))
                .take(),
        )
    };
    let version_staff = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "x")
            .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
            .and_where(Expr::col(("x", "audience")).eq("exam_staff"))
            .take(),
    );
    let wrong = |field| {
        Expr::col(("x", field))
            .ne("exam_staff")
            .or(Expr::col(("x", "run_id")).ne(Expr::col(("c", "id"))))
    };
    let student = Expr::col(("e", "audience"))
        .eq("students")
        .and(Expr::col(("settings", "required")))
        .and(version_staff.not());
    let staff = Expr::col(("e", "audience"))
        .eq("exam_staff")
        .and(Expr::col(("d", "kind")).eq("material"))
        .and(document_link("academy_course_material_intake", wrong("purpose")).not())
        .and(document_link("course_resources", Expr::col(("x", "removed_at")).is_null()).not())
        .and(document_link("course_exam_documents", wrong("audience")).not());
    Expr::col(("v", "sha256"))
        .binary(PgBinOper::Regex, "^[0-9a-f]{64}$")
        .and(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(Func::cust("pg_catalog.btrim").arg(Expr::col(("v", "scanner_version"))))
                    .arg(""),
            )
            .is_not_null(),
        )
        .and(direct("support_attachments").not())
        .and(direct("accounting_customer_invoices").not())
        .and(direct("accounting_customer_credit_notes").not())
        .and(student.or(staff))
}

pub(super) fn access_file_exam() -> SelectStatement {
    let fences = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_file_fences"), "f")
            .and_where(Expr::col(("f", "id")).equals(("d", "id")))
            .take(),
    );
    Query::select()
        .column(("v", "id"))
        .expr_as(Expr::col(("d", "id")), "document_id")
        .columns([
            ("v", "original_name"),
            ("v", "object_path"),
            ("v", "sha256"),
            ("v", "mime_type"),
        ])
        .from_as(("private", "access_file_keys"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_documents"),
            "e",
            Expr::col(("e", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("e", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id"))
                .equals(("e", "run_id"))
                .and(Expr::col(("c", "premium"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("e", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "sha256")).is_not_null())
                .and(Expr::col(("v", "mime_type")).eq("application/pdf")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_exam_settings"),
            "settings",
            Expr::col(("settings", "run_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_timed_exams"),
            "t",
            Expr::col(("t", "run_id")).equals(("c", "id")),
        )
        .and_where(exam_route())
        .and_where(selection())
        .and_where(fences.not())
        .and_where(Expr::col(("a", "internal")).or(external()))
        .take()
}

#[test]
fn exam_window_retains_actor_and_revision_pins() {
    use sea_query::PostgresQueryBuilder;
    let window = access_file_exam_window().to_string(PostgresQueryBuilder);
    assert!(window.contains(r#""a"."id" AS "actor""#));
    assert!(window.contains(r#"CAST("allowance"."extra_minutes" AS integer) AS "extra_minutes""#));
    assert!(window.contains(r#""newer"."revision" > "allowance"."revision""#));
    let exam = access_file_exam().to_string(PostgresQueryBuilder);
    for clause in [
        r#""win"."actor" = "a"."id""#,
        r#""win"."version" = "t"."version""#,
        r#"CAST("win" AS text)"#,
        "'luminovia.exam_window_key'",
        "'luminovia.exam_window_end'",
        r#""u"."document_id" = "d"."id""#,
        "learning_file_fences",
    ] {
        assert!(exam.contains(clause), "{clause} missing from {exam}");
    }
}

//! Attendance run and participant scopes.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

pub(super) fn att_scope() -> SelectStatement {
    let standard = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "reader_installation"), "i")
            .and_where(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")))
            .and_where(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
            .take(),
    )
    .not();
    Query::select()
        .columns([
            ("s", "id"),
            ("s", "organisation_id"),
            ("s", "manager"),
            ("s", "client"),
            ("s", "teacher"),
            ("r", "time_zone"),
            ("k", "edition"),
            ("k", "route"),
            ("k", "session_key"),
            ("k", "user_key"),
        ])
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "profile_premium"), "p")
                    .and_where(Expr::col(("p", "id")).equals(("o", "id")))
                    .take(),
            ),
            "premium",
        )
        .expr_as(
            Expr::col(("k", "edition")).ne("internal").and(standard),
            "standard_only",
        )
        .from_as(("private", "delivery_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "att_keys"),
            "k",
            Expr::col(("k", "run_key")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("s", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .and_where(
            Expr::col(("s", "manager"))
                .or(Expr::col(("s", "teacher")).or(Expr::col(("s", "client")))),
        )
        .and_where(
            Expr::col(("k", "edition"))
                .ne("internal")
                .or(Expr::col(("k", "enabled"))),
        )
        .and_where(Expr::col(("k", "route")).is_in([
            "/rpc/course_attendance_summary",
            "/rpc/course_session_register",
            "/rpc/save_course_session_attendance",
            "/rpc/import_course_session_attendance",
        ]))
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_fenced_runs"), "f")
                    .and_where(Expr::col(("f", "id")).equals(("s", "id")))
                    .take(),
            )
            .not(),
        )
        .take()
}
pub(super) fn att_class() -> SelectStatement {
    Query::select()
        .column(("s", "id"))
        .expr_as(Expr::col(("c", "id")), "class_id")
        .column(("c", "organisation_id"))
        .expr_as(
            Expr::case(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_customer_runs"), "x")
                        .and_where(Expr::col(("x", "id")).equals(("s", "id")))
                        .take(),
                ),
                Expr::col(("c", "name")),
            ),
            "class_name",
        )
        .from_as(("private", "att_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_class_assignments"),
            "a",
            Expr::col(("a", "course_id"))
                .equals(("s", "id"))
                .and(Expr::col(("a", "organisation_id")).equals(("s", "organisation_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_classes"),
            "c",
            Expr::col(("c", "id"))
                .equals(("a", "class_id"))
                .and(Expr::col(("c", "organisation_id")).equals(("a", "organisation_id"))),
        )
        .and_where(Expr::col(("s", "route")).eq("/rpc/course_attendance_summary"))
        .and_where(
            Expr::col(("s", "edition")).eq("internal").and(
                Expr::col(("s", "premium")).or(Expr::col(("s", "edition"))
                    .ne("internal")
                    .and(Expr::col(("s", "standard_only")).eq(false))),
            ),
        )
        .take()
}
pub(super) fn att_runs() -> SelectStatement {
    let mut direct = Query::select()
        .columns(["id", "organisation_id", "manager"])
        .from(("private", "att_scope"))
        .and_where(
            Expr::col("route")
                .ne("/rpc/course_attendance_summary")
                .or(Expr::col("edition")
                    .eq("internal")
                    .and(Expr::col("premium")))
                .or(Expr::col("edition")
                    .ne("internal")
                    .and(Expr::col("standard_only").eq(false))),
        )
        .take();
    direct
        .union(
            UnionType::Distinct,
            Query::select()
                .expr(Expr::col(("r", "id")))
                .expr(Expr::col(("r", "organisation_id")))
                .expr(Expr::col(("s", "manager")))
                .from_as(("private", "att_scope"), "s")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "att_class"),
                    "c",
                    Expr::col(("c", "id")).equals(("s", "id")),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "course_class_assignments"),
                    "a",
                    Expr::col(("a", "class_id"))
                        .equals(("c", "class_id"))
                        .and(Expr::col(("a", "organisation_id")).equals(("c", "organisation_id"))),
                )
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "delivery_scope"),
                    "r",
                    Expr::col(("r", "id"))
                        .equals(("a", "course_id"))
                        .and(Expr::col(("r", "organisation_id")).equals(("a", "organisation_id"))),
                )
                .and_where(
                    Expr::col(("s", "manager"))
                        .or(Expr::col(("s", "client")).or(Expr::col(("r", "teacher")))),
                )
                .and_where(
                    Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("private", "reader_fenced_runs"), "f")
                            .and_where(Expr::col(("f", "id")).equals(("r", "id")))
                            .take(),
                    )
                    .not(),
                )
                .take(),
        )
        .take()
}
pub(super) fn att_members() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("r", "id")), "run_id")
        .expr_as(Expr::col(("p", "id")), "user_id")
        .expr_as(Expr::col(("p", "display_name")), "name")
        .from_as(("private", "att_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "user_id")),
        )
        .and_where(
            Expr::col(("r", "manager")).or(Expr::col(("p", "active"))
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "user_roles"), "u")
                        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                        .and_where(Expr::col(("u", "role")).eq("participant"))
                        .take(),
                ))
                .and(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "company_participant_memberships"), "m")
                        .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
                        .and_where(
                            Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .and_where(Expr::col(("m", "status")).eq("active"))
                        .take(),
                ))),
        )
        .take()
}

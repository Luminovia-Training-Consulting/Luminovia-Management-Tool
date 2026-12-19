use sea_query::{
    Expr, ExprTrait, Func, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

fn course_document() -> Expr {
    Expr::col(("a", "route")).eq("/rpc/course_document_access")
}

fn identified_participant(user: (&'static str, &'static str)) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "role")).eq("participant")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            Expr::col(("m", "user_id"))
                .equals(("p", "id"))
                .and(Expr::col(("m", "organisation_id")).equals(("c", "organisation_id")))
                .and(Expr::col(("m", "status")).eq("active")),
        )
        .and_where(Expr::col(("p", "id")).equals(user))
        .and_where(Expr::col(("p", "active")))
        .take()
}

pub(super) fn access_file_brand() -> SelectStatement {
    Query::select()
        .columns([("b", "name"), ("b", "short_name"), ("b", "theme_color")])
        .expr_as(Expr::col(("r", "name")), "release_name")
        .expr_as(Expr::col(("r", "short_name")), "release_short_name")
        .expr_as(Expr::col(("r", "theme_color")), "release_color")
        .from_as(("private", "access_file_keys"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "installation_verified_licence"),
            "l",
            Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "academy_public_branding"),
            "b",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "academy_pdf_release_brand"),
            "r",
            Expr::col(("r", "installation_id"))
                .equals(("i", "installation_id"))
                .and(Expr::col(("r", "release_commit")).eq(
                    Expr::col(("l", "terms")).binary(PgBinOper::CastJsonField, "release_commit"),
                )),
        )
        .and_where(course_document())
        .and_where(Expr::col(("a", "kind")).is_in(["attendance", "completion"]))
        .and_where(
            Expr::col(("a", "internal"))
                .not()
                .and(Expr::col(("l", "installation_id")).is_not_null())
                .or(Expr::col(("a", "internal")).and(Expr::col(("b", "name")).is_not_null())),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("b", "singleton")))
        .take()
}

pub(super) fn access_file_completion() -> SelectStatement {
    let enrolment = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "course_enrolments"), "e")
        .and_where(Expr::col(("e", "user_id")).equals(("r", "user_id")))
        .and_where(Expr::col(("e", "course_run_id")).equals(("c", "id")))
        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
        .and_where(Expr::exists(identified_participant(("e", "user_id"))))
        .take();
    let manager = Expr::col(("c", "manager"));
    let staff = Expr::col(("c", "teacher")).or(Expr::col(("c", "client")));
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "snapshot"),
            ("r", "created_at"),
            ("r", "academy_pdf_brand"),
        ])
        .from_as(("private", "access_file_keys"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_completion_records"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("r", "revoked_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id"))
                .equals(("r", "run_id"))
                .and(Expr::col(("c", "premium")))
                .and(
                    manager
                        .clone()
                        .or(staff.clone())
                        .or(Expr::col(("c", "learner"))),
                ),
        )
        .and_where(course_document())
        .and_where(Expr::col(("a", "kind")).eq("completion"))
        .and_where(
            Expr::col(("r", "user_id"))
                .equals(("a", "id"))
                .or(manager)
                .or(staff.and(Expr::exists(enrolment))),
        )
        .take()
}

pub(super) fn access_file_report() -> SelectStatement {
    let kind = || Expr::col(("a", "kind"));
    let internal = || Expr::col(("a", "internal"));
    Query::select()
        .columns([("c", "id"), ("c", "title")])
        .expr_as(Expr::col(("s", "id")), "session_id")
        .from_as(("private", "access_file_keys"), "a")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "id")).equals(("a", "target")).and(
                internal()
                    .and(kind().eq("attendance_session"))
                    .or(internal().not().and(kind().eq("attendance"))),
            ),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id")).eq(Func::coalesce([
                Expr::col(("s", "course_run_id")),
                Expr::col(("a", "target")),
            ])),
        )
        .and_where(course_document())
        .and_where(
            Expr::col(("c", "manager"))
                .or(Expr::col(("c", "teacher")))
                .or(Expr::col(("c", "client"))),
        )
        .and_where(
            Expr::col(("s", "id")).is_not_null().or(kind()
                .eq("attendance")
                .and(internal())
                .and(Expr::col(("c", "premium")))),
        )
        .take()
}

pub(super) fn access_file_minutes() -> SelectStatement {
    Query::select()
        .columns([("t", "user_id"), ("t", "minutes")])
        .from_as(("private", "access_file_report"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance"),
            "t",
            Expr::col(("t", "session_id")).equals(("r", "session_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "user_id"))
                .equals(("t", "user_id"))
                .and(Expr::col(("e", "course_run_id")).equals(("c", "id")))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .and_where(
            Expr::col(("c", "manager")).or(Expr::exists(identified_participant(("t", "user_id")))),
        )
        .take()
}

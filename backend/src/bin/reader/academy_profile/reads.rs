use crate::commands::{path, setting, setting_uuid};
use crate::reader_scope::any_role;
use sea_query::{
    Asterisk, Expr, ExprTrait, Func,
    JoinType::{CrossJoin, InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

fn now() -> Expr {
    Func::cust("pg_catalog.statement_timestamp").into()
}

fn action() -> Expr {
    setting("luminovia.support_action")
}

fn has_roles(id: (&'static str, &'static str)) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from(("public", "user_roles"))
            .and_where(Expr::col("user_id").equals(id))
            .take(),
    )
}

fn active_auth() -> Expr {
    Expr::col(("u", "banned_until"))
        .is_null()
        .or(Expr::col(("u", "banned_until")).lte(now()))
}

fn lower(text: Expr) -> Expr {
    Func::cust("pg_catalog.lower").arg(text).into()
}

pub(super) fn academy_exam_target() -> SelectStatement {
    let licensed = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_installation"), "i")
            .and_where(Expr::col(("i", "modules")).eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")))
            .and_where(Expr::col(("i", "licensed_release")).equals(("i", "installed_release")))
            .take(),
    );
    let member = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "client_organisation_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("m", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .take(),
    );
    let block = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturer_blocks"), "b")
            .and_where(Expr::col(("b", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("b", "lecturer_id")).equals(("a", "id")))
            .and_where(Expr::col(("b", "blocked")))
            .take(),
    );
    let instructor = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "academy_course_instructors"), "i")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("i", "claim_id"))
                    .and(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                    .and(Expr::col(("c", "status")).eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id"))
                    .equals(("c", "job_id"))
                    .and(Expr::col(("j", "course_run_id")).equals(("r", "id"))),
            )
            .and_where(Expr::col(("i", "course_id")).equals(("r", "id")))
            .and_where(Expr::col(("i", "instructor_id")).equals(("a", "id")))
            .and_where(Expr::col(("i", "released_at")).is_null())
            .take(),
    );
    Query::select()
        .column(("r", "id"))
        .expr_as(Expr::col(("a", "id")), "actor_id")
        .from_as(("private", "academy_actor"), "a")
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id"))
                .eq(setting_uuid("luminovia.academy_exam_course"))
                .and(Expr::col(("r", "archived_at")).is_null()),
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
            ("private", "course_exam_settings"),
            "e",
            Expr::col(("e", "run_id"))
                .equals(("r", "id"))
                .and(Expr::col(("e", "required"))),
        )
        .and_where(path().eq("/rpc/academy_student_exam_pdf_options"))
        .and_where(now().lt(Expr::col(("a", "expires_at"))))
        .and_where(licensed)
        .and_where(
            Expr::col(("a", "courses"))
                .or(Expr::col(("a", "client")).and(member))
                .or(Expr::col(("a", "teacher")).and(block.not()).and(instructor)),
        )
        .take()
}

pub(super) fn academy_support_actor() -> SelectStatement {
    let local_admin = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "user_roles"), "r")
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "p",
                Expr::col(("p", "role")).equals(("r", "role")),
            )
            .and_where(Expr::col(("r", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("r", "role")).eq("admin"))
            .and_where(Expr::col(("p", "permission")).eq("courses.manage"))
            .take(),
    );
    let licence_release =
        Expr::col(("v", "terms")).binary(PgBinOper::CastJsonField, "release_commit");
    let valid = licence_release
        .clone()
        .eq(Expr::col(("x", "release_commit")))
        .and(now().gte(Expr::col(("v", "starts_at"))))
        .and(now().lt(Expr::col(("v", "expires_at"))));
    let email = Expr::col(("u", "email"));
    let recipient = has_roles(("a", "id")).not().and(active_auth());
    Query::select()
        .columns([("a", "id"), ("i", "installation_id"), ("i", "edition")])
        .expr_as(lower(email.clone()), "email")
        .expr_as(Expr::col(("permission", "local_admin")), "local_admin")
        .expr_as(Func::coalesce([valid, Expr::val(false)]), "licensed")
        .expr_as(licence_release, "release")
        .expr_as(recipient.clone(), "recipient")
        .expr_as(setting_uuid("luminovia.support_grant"), "grant_id")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id"))
                .equals(("a", "id"))
                .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
        )
        .join_as(
            CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .join_as(
            LeftJoin,
            ("private", "installation_verified_licence"),
            "v",
            Expr::col(("v", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "academy_course_access"),
            "x",
            Expr::col(("x", "installation_id")).equals(("i", "installation_id")),
        )
        .join_lateral(
            InnerJoin,
            Query::select().expr_as(local_admin, "local_admin").take(),
            "permission",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(Expr::col(("i", "edition")).ne("internal"))
        .and_where(path().eq("/rpc/academy_support_access"))
        .and_where(Expr::col(("permission", "local_admin")).or(email.is_not_null().and(recipient)))
        .take()
}

pub(super) fn academy_support_recipient_lookup() -> SelectStatement {
    let email = lower(Expr::col(("u", "email")));
    Query::select()
        .column(("p", "id"))
        .expr_as(email.clone(), "email")
        .from_as(("public", "profiles"), "p")
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id"))
                .equals(("p", "id"))
                .and(Expr::col(("u", "email_confirmed_at")).is_not_null()),
        )
        .join_as(
            CrossJoin,
            ("private", "academy_support_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "local_admin")))
        .and_where(Expr::col(("a", "licensed")))
        .and_where(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
        .and_where(Expr::col(("p", "active")))
        .and_where(has_roles(("p", "id")).not())
        .and_where(active_auth())
        .and_where(email.eq(setting("luminovia.support_recipient")))
        .and_where(action().eq("grant"))
        .take()
}

fn has_grantee() -> Expr {
    Expr::col(("g", "grantee_id"))
        .equals(("a", "id"))
        .and(Expr::col(("g", "grantee_email")).equals(("a", "email")))
}

pub(super) fn academy_support_visible() -> SelectStatement {
    Query::select()
        .column(("g", Asterisk))
        .from_as(("private", "academy_support_grants"), "g")
        .join_as(
            InnerJoin,
            ("private", "academy_support_actor"),
            "a",
            Expr::col(("g", "installation_id")).equals(("a", "installation_id")),
        )
        .and_where(Expr::col(("a", "local_admin")).or(has_grantee()))
        .and_where(
            action()
                .eq("list")
                .or(Expr::col(("g", "id")).equals(("a", "grant_id"))),
        )
        .take()
}

pub(super) fn academy_support_audit_reads() -> SelectStatement {
    Query::select()
        .columns([("r", "id"), ("r", "actor_id"), ("r", "accessed_at")])
        .from_as(("private", "academy_support_reads"), "r")
        .join_as(
            InnerJoin,
            ("private", "academy_support_visible"),
            "g",
            Expr::col(("g", "id")).equals(("r", "grant_id")),
        )
        .and_where(action().eq("audit"))
        .take()
}

pub(super) fn academy_support_course_facts() -> SelectStatement {
    let live_grant = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "academy_support_visible"), "g")
            .and_where(Expr::col(("g", "course_id")).equals(("c", "id")))
            .and_where(Expr::col(("g", "scope")).eq("course"))
            .and_where(has_grantee())
            .and_where(Expr::col(("g", "revoked_at")).is_null())
            .and_where(Expr::col(("g", "expires_at")).gt(now()))
            .take(),
    );
    Query::select()
        .columns([("c", "id"), ("c", "published")])
        .from_as(("public", "course_runs"), "c")
        .join_as(
            CrossJoin,
            ("private", "academy_support_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(Expr::col(("c", "id")).eq(setting_uuid("luminovia.support_course")))
        .and_where(Expr::col(("a", "licensed")))
        .and_where(
            Expr::col(("a", "local_admin"))
                .and(action().eq("grant"))
                .or(Expr::col(("a", "recipient"))
                    .and(action().eq("read"))
                    .and(live_grant)),
        )
        .take()
}

pub(super) fn academy_support_sessions() -> SelectStatement {
    Query::select()
        .column(("s", "id"))
        .from_as(("private", "academy_support_course_facts"), "c")
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("c", "id")),
        )
        .and_where(action().eq("read"))
        .take()
}

pub(super) fn academy_brand_admin() -> SelectStatement {
    let academy_admin = Expr::col(("i", "edition"))
        .ne("internal")
        .and(Expr::col(("act", "admin")))
        .and(Expr::col(("act", "operational")))
        .and(now().lt(Expr::col(("act", "expires_at"))))
        .and(path().is_in([
            "/rpc/save_academy_white_label",
            "/rpc/clear_academy_public_logo",
            "/rpc/clear_academy_pwa_icon",
        ]));
    let internal_admin = Expr::col(("i", "edition"))
        .eq("internal")
        .and(Expr::col(("a", "operational")))
        .and(path().is_in([
            "/rpc/save_academy_white_label",
            "/rpc/clear_academy_public_logo",
        ]))
        .and(crate::reader_scope::confirmed_course_admin(("a", "id")));
    Query::select()
        .columns([("a", "id"), ("i", "installation_id"), ("i", "edition")])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            InnerJoin,
            ("private", "installation_identity"),
            "i",
            Expr::col(("i", "singleton")),
        )
        .join_as(
            LeftJoin,
            ("private", "academy_actor"),
            "act",
            Expr::col(("act", "id")).equals(("a", "id")),
        )
        .and_where(academy_admin.or(internal_admin))
        .take()
}

pub(super) fn academy_customer_subject() -> SelectStatement {
    Query::select()
        .column(("o", "id"))
        .from_as(("public", "organisations"), "o")
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .and_where(Expr::col(("o", "archived_at")).is_null())
        .and_where(any_role(&["admin", "owner"]))
        .and_where(Expr::col(("o", "id")).eq(setting_uuid("luminovia.academy_customer_org")))
        .and_where(path().eq("/rpc/academy_customer_setup"))
        .take()
}

pub(super) fn academy_customer_contact() -> SelectStatement {
    let available = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "client_organisation_memberships"), "m")
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "r",
                Expr::col(("r", "user_id"))
                    .equals(("p", "id"))
                    .and(Expr::col(("r", "role")).eq("client")),
            )
            .join_as(
                InnerJoin,
                ("auth", "users"),
                "u",
                Expr::col(("u", "id")).equals(("p", "id")),
            )
            .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .and_where(
                lower(Expr::col(("u", "email")))
                    .eq(lower(setting("luminovia.academy_customer_email"))),
            )
            .take(),
    );
    Query::select()
        .expr_as(available, "available")
        .from_as(("private", "academy_customer_subject"), "o")
        .take()
}

#[test]
fn support_course_scope_pins_identity_and_live_grant() {
    let sql = academy_support_course_facts().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#""g"."grantee_id" = "a"."id""#));
    assert!(sql.contains(r#""g"."grantee_email" = "a"."email""#));
    assert!(sql.contains(r#""g"."revoked_at" IS NULL"#));
    assert!(sql.contains("pg_catalog.statement_timestamp()"));
}

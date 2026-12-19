use crate::{
    commands::{path, setting_uuid},
    reader_scope::{grant, lecturer},
};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}

pub(super) fn profiles_account() -> SelectStatement {
    Query::select()
        .column(("a", "operational"))
        .expr_as(
            Func::cust("pg_catalog.to_jsonb").arg(Expr::col("p")),
            "profile",
        )
        .expr_as(c("u", "email").cast_as("text"), "email")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            c("p", "id").equals(("a", "id")),
        )
        .join_as(
            LeftJoin,
            ("auth", "users"),
            "u",
            c("u", "id").equals(("p", "id")),
        )
        .and_where(c("a", "operational").or(c("a", "guest")))
        .and_where(super::internal())
        .and_where(path().is_in(["/rpc/account_me", "/rpc/save_account_profile"]))
        .take()
}

pub(super) fn profiles_actor() -> SelectStatement {
    let client = Query::select()
        .expr(1)
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").eq("client"))
        .take();
    Query::select()
        .column(("a", "id"))
        .expr_as(path(), "path")
        .expr_as(setting_uuid("luminovia.profile_user"), "target")
        .expr_as(Expr::exists(client), "client")
        .expr_as(grant("reviews.manage"), "moderator")
        .from_as(("private", "reader_identity"), "a")
        .and_where(c("a", "operational"))
        .and_where(super::internal())
        .take()
}

pub(super) fn profiles_welcome() -> SelectStatement {
    Query::select()
        .columns([("w", "step"), ("w", "status"), ("w", "version")])
        .from_as(("private", "profiles_actor"), "a")
        .join_as(
            LeftJoin,
            ("private", "welcome_progress"),
            "w",
            c("w", "user_id").equals(("a", "id")),
        )
        .and_where(
            c("a", "path").is_in(["/rpc/get_welcome_progress", "/rpc/save_welcome_progress"]),
        )
        .take()
}

pub(super) fn profiles_target() -> SelectStatement {
    let owner = c("a", "path")
        .eq("/rpc/own_profile_details")
        .and(c("p", "id").equals(("a", "id")));
    let requested = c("a", "path")
        .is_in(["/rpc/person_profile", "/rpc/profile_courses"])
        .and(c("p", "id").equals(("a", "target")));
    Query::select()
        .columns([
            ("p", "id"),
            ("a", "moderator"),
            ("a", "path"),
            ("a", "client"),
        ])
        .expr_as(lecturer(("p", "id")), "lecturer")
        .from_as(("private", "profiles_actor"), "a")
        .join_as(
            InnerJoin,
            ("private", "profile_people"),
            "p",
            owner.or(requested),
        )
        .take()
}

pub(super) fn profiles_details() -> SelectStatement {
    let blocked = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "company_lecturer_blocks"), "b")
            .and_where(c("b", "organisation_id").equals(("m", "organisation_id")))
            .and_where(c("b", "lecturer_id").equals(("jc", "lecturer_id")))
            .and_where(c("b", "blocked"))
            .take(),
    );
    let archived_run = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .and_where(c("r", "id").equals(("j", "course_run_id")))
            .and_where(c("r", "archived_at").is_not_null())
            .take(),
    );
    let active_booking = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "job_claims"), "jc")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                c("j", "id")
                    .equals(("jc", "job_id"))
                    .and(c("j", "status").ne("archived")),
            )
            .join_as(
                InnerJoin,
                ("private", "reader_job_owners"),
                "o",
                c("o", "job_id").equals(("j", "id")),
            )
            .join_as(
                InnerJoin,
                ("private", "dashboard_memberships"),
                "m",
                c("m", "organisation_id").equals(("o", "organisation_id")),
            )
            .and_where(c("jc", "lecturer_id").equals(("t", "id")))
            .and_where(c("jc", "status").eq("confirmed"))
            .and_where(archived_run.not())
            .and_where(blocked.not())
            .take(),
    );
    let cv_authorized = c("t", "path")
        .eq("/rpc/person_profile")
        .and(c("t", "lecturer"))
        .and(grant("users.manage").or(c("t", "client").and(active_booking)));
    let clean_current_version = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "document_versions"), "v")
            .and_where(c("v", "id").equals(("doc", "current_version_id")))
            .and_where(c("v", "document_id").equals(("doc", "id")))
            .and_where(c("v", "status").eq("clean"))
            .take(),
    );
    let fenced = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "learning_file_fences"), "f")
            .and_where(c("f", "id").equals(("doc", "id")))
            .take(),
    );
    let support = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "support_attachments"), "sa")
            .and_where(c("sa", "document_id").equals(("doc", "id")))
            .take(),
    );
    let latest_cv = Query::select()
        .expr_as(c("doc", "id"), "cv_id")
        .expr_as(c("doc", "current_version_id"), "cv_version_id")
        .expr_as(c("doc", "original_name"), "cv_name")
        .from_as(("public", "documents"), "doc")
        .and_where(cv_authorized)
        .and_where(c("doc", "owner_id").equals(("t", "id")))
        .and_where(c("doc", "scope").eq("personal"))
        .and_where(c("doc", "kind").eq("cv"))
        .and_where(c("doc", "status").eq("clean"))
        .and_where(c("doc", "deleted_at").is_null())
        .and_where(c("doc", "current_version_id").is_not_null())
        .and_where(clean_current_version)
        .and_where(fenced.not())
        .and_where(support.not())
        .order_by(("doc", "created_at"), sea_query::Order::Desc)
        .order_by(("doc", "id"), sea_query::Order::Desc)
        .limit(1)
        .take();
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "lecturer"),
            ("t", "moderator"),
            ("p", "luminovia_user_id"),
            ("p", "display_name"),
            ("p", "bio_de"),
            ("p", "bio_en"),
            ("p", "time_zone"),
            ("d", "country"),
            ("d", "teaching_experience"),
            ("d", "languages"),
            ("d", "labels"),
            ("cv", "cv_id"),
            ("cv", "cv_version_id"),
            ("cv", "cv_name"),
        ])
        .from_as(("private", "profiles_target"), "t")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            c("p", "id").equals(("t", "id")).and(c("p", "active")),
        )
        .join_as(
            LeftJoin,
            ("public", "profile_details"),
            "d",
            c("d", "user_id").equals(("p", "id")),
        )
        .join_lateral(LeftJoin, latest_cv, "cv", Expr::val(true))
        .and_where(c("t", "path").is_in(["/rpc/person_profile", "/rpc/own_profile_details"]))
        .take()
}

#[test]
fn email_is_scoped_to_the_reader_account() {
    let account = profiles_account().to_string(sea_query::PostgresQueryBuilder);
    assert!(account.contains(r#""p"."id" = "a"."id""#));
    assert!(account.contains(r#""u"."id" = "p"."id""#));
    assert!(account.contains(r#"AS "email""#));
    assert!(account.contains("/rpc/account_me") && account.contains("reader_installation"));
    let details = profiles_details().to_string(sea_query::PostgresQueryBuilder);
    assert!(!details.contains("email"));
    for guard in [
        "cv_id",
        "cv_version_id",
        "cv_name",
        "users.manage",
        "dashboard_memberships",
        "reader_job_owners",
        "company_lecturer_blocks",
        "job_claims",
        "learning_file_fences",
        "support_attachments",
    ] {
        assert!(details.contains(guard), "missing {guard} in {details}");
    }
}

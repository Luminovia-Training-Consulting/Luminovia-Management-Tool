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
    assert!(
        !profiles_details()
            .to_string(sea_query::PostgresQueryBuilder)
            .contains("email")
    );
}

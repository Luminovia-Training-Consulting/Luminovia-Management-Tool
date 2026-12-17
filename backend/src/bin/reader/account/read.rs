//! Read-only account settings and contact projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn roles(list: &[&'static str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(list.iter().copied()))
            .take(),
    )
}

pub(super) fn account_options() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("p", "mode")])
        .expr_as(roles(&["owner", "admin"]), "privileged")
        .expr_as(
            roles(&[
                "lecturer",
                "senior_lecturer",
                "admin",
                "owner",
                "management",
            ]),
            "staff",
        )
        .expr_as(roles(&["client"]), "company")
        .columns([("v", "topics_version"), ("v", "topics_visible")])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "privileged_authenticator_policy"),
            "p",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "staff_contact_visibility"),
            "v",
            Expr::col(("v", "user_id")).equals(("a", "id")),
        )
        .and_where(Expr::col(("p", "singleton")))
        .and_where(Expr::col(("a", "operational")))
        .take()
}

pub(super) fn account_personal() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "locale"),
            ("u", "theme"),
            ("u", "sidebar_collapsed"),
            ("u", "version"),
        ])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "account_ui_preferences"),
            "u",
            Expr::col(("u", "user_id")).equals(("p", "id")),
        )
        .and_where(
            Expr::col(("a", "operational"))
                .or(Expr::col(("a", "guest")))
                .or(Expr::col(("a", "participant"))),
        )
        .take()
}

pub(super) fn account_dashboard() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "widget_order"),
            ("d", "hidden_widgets"),
            ("d", "version"),
        ])
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "dashboard_preferences"),
            "d",
            Expr::col(("d", "user_id")).equals(("a", "id")),
        )
        .and_where(Expr::col(("a", "operational")))
        .take()
}

pub(super) fn account_contacts() -> SelectStatement {
    Query::select()
        .column(("p", "phone"))
        .expr_as(Expr::col(("u", "email")).cast_as("text"), "email")
        .columns([
            ("v", "version"),
            ("v", "phone_visible"),
            ("v", "email_visible"),
            ("a", "staff"),
        ])
        .from_as(("private", "account_options"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("p", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "staff_contact_visibility"),
            "v",
            Expr::col(("v", "user_id")).equals(("a", "id")),
        )
        .take()
}

#[test]
fn account_read_views_preserve_scope_and_projection_shape() {
    use sea_query::PostgresQueryBuilder;
    let options = account_options().to_string(PostgresQueryBuilder);
    let personal = account_personal().to_string(PostgresQueryBuilder);
    let dashboard = account_dashboard().to_string(PostgresQueryBuilder);
    let contacts = account_contacts().to_string(PostgresQueryBuilder);
    for role in ["owner", "admin", "lecturer", "senior_lecturer", "client"] {
        assert!(options.contains(role));
    }
    for field in ["topics_version", "topics_visible", "privileged", "company"] {
        assert!(options.contains(field));
    }
    for field in ["locale", "theme", "sidebar_collapsed", "participant"] {
        assert!(personal.contains(field));
    }
    for field in ["widget_order", "hidden_widgets", "operational"] {
        assert!(dashboard.contains(field));
    }
    for field in ["phone", "email", "phone_visible", "email_visible", "staff"] {
        assert!(contacts.contains(field));
    }
    assert!(contacts.contains("auth"));
    assert!(contacts.find(r#"AS "email""#).unwrap() < contacts.find(r#""v"."version""#).unwrap());
}

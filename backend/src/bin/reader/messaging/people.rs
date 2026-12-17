//! Contact directory and room member projections for messaging.
use crate::{commands::uid, reader_scope::Source};
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn roles_for(user: Expr, roles: &[&'static str]) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).eq(user))
            .and_where(Expr::col(("u", "role")).is_in(roles.iter().copied()))
            .take(),
    )
}
fn history(source: Source, client: Expr, lecturer: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(source.table("reader_chat_history"), "h")
            .and_where(Expr::col(("h", "client_id")).eq(client))
            .and_where(Expr::col(("h", "lecturer_id")).eq(lecturer))
            .take(),
    )
}
pub(super) fn contact_permission(source: Source, contact: Expr) -> Expr {
    let target_client = roles_for(contact.clone(), &["client"]);
    let peer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(source.table("reader_chat_peers"), "a")
            .join_as(
                JoinType::InnerJoin,
                source.table("reader_chat_peers"),
                "b",
                Expr::col(("a", "room_id")).equals(("b", "room_id")),
            )
            .and_where(Expr::col(("a", "user_id")).eq(uid()))
            .and_where(Expr::col(("b", "user_id")).eq(contact.clone()))
            .take(),
    );
    let staff_roles = [
        "admin",
        "owner",
        "management",
        "senior_lecturer",
        "lecturer",
    ];
    let mine_client = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(source.table("reader_roles"))
            .and_where(Expr::col("role").eq("client"))
            .take(),
    );
    let client_branch = target_client
        .clone()
        .not()
        .and(history(source, uid(), contact.clone()));
    let target_client_branch = history(source, contact.clone(), uid());
    let staff_branch = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(source.table("reader_roles"))
            .and_where(Expr::col("role").is_in(staff_roles))
            .take(),
    )
    .and(roles_for(contact, &staff_roles))
    .or(peer);
    Expr::case(mine_client, client_branch)
        .case(target_client, target_client_branch)
        .finally(staff_branch)
        .into()
}

pub(super) fn messaging_contacts() -> SelectStatement {
    let internal = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "installation_identity"))
            .and_where(Expr::col("edition").eq("internal"))
            .take(),
    );
    Query::select()
        .columns([("p", "id"), ("p", "display_name"), ("u", "role")])
        .from_as(("public", "profiles"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "user_roles"),
            "u",
            Expr::col(("u", "user_id")).equals(("p", "id")),
        )
        .and_where(internal)
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("p", "id")).ne(uid()))
        .and_where(super::operational())
        .and_where(contact_permission(Source::Private, Expr::col(("p", "id"))))
        .take()
}
pub(super) fn messaging_members() -> SelectStatement {
    Query::select()
        .columns([
            ("m", "room_id"),
            ("m", "user_id"),
            ("p", "display_name"),
            ("m", "joined_at"),
            ("p", "active"),
        ])
        .expr_as(Expr::col(("p", "id")).eq(uid()), "own")
        .expr_as(
            roles_for(
                Expr::col(("p", "id")),
                &["owner", "admin", "lecturer", "senior_lecturer"],
            ),
            "general_staff",
        )
        .expr_as(
            roles_for(Expr::col(("p", "id")), &["management"]),
            "management",
        )
        .from_as(("private", "reader_chat_scope"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_members"),
            "m",
            Expr::col(("m", "room_id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("m", "user_id")),
        )
        .and_where(Expr::col(("m", "removed_at")).is_null())
        .take()
}

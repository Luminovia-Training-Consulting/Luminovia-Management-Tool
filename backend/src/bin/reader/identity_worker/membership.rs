use sea_query::{Expr, ExprTrait, Query, SelectStatement};

pub(super) fn statements() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let client = Expr::exists(
        Query::select()
            .from_as(("private", "identity_scope"), "s")
            .and_where(
                Expr::col(("s", "org"))
                    .equals(("client_organisation_memberships", "organisation_id")),
            )
            .and_where(
                Expr::col(("client_organisation_memberships", "user_id"))
                    .is_in([Expr::col(("s", "actor")), Expr::col(("s", "target"))]),
            )
            .to_owned(),
    );
    let membership = Expr::tuple([Expr::col("organisation_id"), Expr::col("user_id")]).in_subquery(
        Query::select()
            .columns(["org", "target"])
            .from(("private", "identity_scope"))
            .and_where(Expr::col("op").is_in(["creation", "academy", "invitation"]))
            .to_owned(),
    );
    let link = Expr::tuple([
        Expr::col("organisation_id"),
        Expr::col("requested_by"),
        Expr::col("target_user_id"),
    ])
    .in_subquery(
        Query::select()
            .columns(["org", "actor", "target"])
            .from(("private", "identity_scope"))
            .and_where(Expr::col("op").is_in(["creation", "academy"]))
            .to_owned(),
    );
    vec![
        (
            "client",
            select(
                "public",
                "client_organisation_memberships",
                &["user_id", "organisation_id", "removed_at"],
                client,
            ),
            "select,insert(user_id,organisation_id),update(removed_at)",
        ),
        (
            "membership",
            select(
                "private",
                "company_participant_memberships",
                &[
                    "organisation_id",
                    "user_id",
                    "status",
                    "link_request_id",
                    "invitation_id",
                    "invited_by",
                    "class_id",
                    "joined_at",
                    "removed_at",
                    "version",
                ],
                membership,
            ),
            "select,insert,update(status,link_request_id,invitation_id,invited_by,class_id,joined_at,removed_at,version)",
        ),
        (
            "link",
            select(
                "private",
                "company_participant_link_requests",
                &[
                    "id",
                    "organisation_id",
                    "requested_by",
                    "request_id",
                    "luminovia_user_id",
                    "target_user_id",
                    "status",
                    "expires_at",
                ],
                link,
            ),
            "select,insert(organisation_id,requested_by,request_id,luminovia_user_id,target_user_id,status,expires_at)",
        ),
    ]
}

fn select(
    schema: &'static str,
    table: &'static str,
    columns: &[&'static str],
    restriction: Expr,
) -> SelectStatement {
    Query::select()
        .columns(columns.iter().copied())
        .from((schema, table))
        .and_where(restriction)
        .to_owned()
}

pub(super) fn audit() -> Expr {
    Expr::col("actor_id")
        .in_subquery(
            Query::select()
                .column("actor")
                .from(("private", "identity_scope"))
                .to_owned(),
        )
        .and(Expr::col("action").is_in([
            "account.created",
            "invitation.sent",
            "invitation.failed",
            "academy.account.created",
            "company.participant_placement_saved",
        ]))
}

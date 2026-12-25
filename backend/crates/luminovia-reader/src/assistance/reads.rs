//! Support and announcement read facts.
use crate::commands::{path, scalar_field, uid};
use sea_query::extension::postgres::PgFunc;
use sea_query::{Expr, ExprTrait, Func, JoinType::*, Query, SelectStatement};

fn one() -> Expr {
    Expr::val(1)
}
fn exists(table: (&'static str, &'static str), alias: &'static str, predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(one())
            .from_as(table, alias)
            .and_where(predicate)
            .take(),
    )
}
fn now() -> Expr {
    Expr::from(Func::cust("pg_catalog.now"))
}
fn path_expr() -> Expr {
    path()
}

pub(super) fn assist_actor() -> SelectStatement {
    Query::select()
        .column(("i", "id"))
        .expr_as(
            exists(
                ("private", "reader_grants"),
                "g",
                Expr::col(("g", "permission")).eq("support.manage"),
            ),
            "support",
        )
        .expr_as(
            exists(
                ("private", "reader_grants"),
                "g",
                Expr::col(("g", "permission")).eq("announcements.manage"),
            ),
            "announcements",
        )
        .expr_as(
            exists(
                ("private", "reader_grants"),
                "g",
                Expr::col(("g", "permission")).eq("courses.manage"),
            ),
            "courses",
        )
        .expr_as(
            exists(
                ("private", "reader_grants"),
                "g",
                Expr::col(("g", "permission")).eq("organisations.manage"),
            ),
            "companies",
        )
        .from_as(("private", "reader_identity"), "i")
        .and_where(Expr::col(("i", "operational")))
        .take()
}
pub(super) fn assist_notices() -> SelectStatement {
    let audience =
        Expr::from(Func::cust("pg_catalog.cardinality").arg(Expr::col(("r", "audience_roles"))))
            .eq(0)
            .or(exists(
                ("private", "reader_roles"),
                "role",
                Expr::col(("role", "role")).eq(PgFunc::any(Expr::col(("r", "audience_roles")))),
            ));
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "announcement_id"),
            ("r", "revision"),
            ("r", "title_de"),
            ("r", "title_en"),
            ("r", "body_de"),
            ("r", "body_en"),
            ("r", "important"),
            ("r", "starts_at"),
            ("r", "ends_at"),
            ("r", "time_zone"),
            ("p", "published_at"),
        ])
        .expr_as(Expr::col(("ack", "acknowledged_at")), "acknowledged_at")
        .from_as(("private", "portal_announcements"), "a")
        .join_as(
            InnerJoin,
            ("private", "announcement_revisions"),
            "r",
            Expr::col(("r", "id")).eq(Expr::col(("a", "published_revision_id"))),
        )
        .join_as(
            InnerJoin,
            ("private", "announcement_publications"),
            "p",
            Expr::col(("p", "revision_id")).eq(Expr::col(("r", "id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "announcement_acknowledgements"),
            "ack",
            Expr::col(("ack", "revision_id"))
                .eq(Expr::col(("r", "id")))
                .and(Expr::col(("ack", "user_id")).eq(uid())),
        )
        .and_where(exists(
            ("private", "assist_actor"),
            "actor",
            Expr::val(true),
        ))
        .and_where(Expr::col(("a", "archived_at")).is_null())
        .and_where(Expr::col(("r", "starts_at")).lte(now()))
        .and_where(now().lt(Expr::col(("r", "ends_at"))))
        .and_where(audience)
        .take()
}
pub(super) fn assist_admin() -> SelectStatement {
    Query::select()
        .columns([
            "id",
            "version",
            "archived_at",
            "updated_at",
            "draft_revision_id",
            "published_revision_id",
        ])
        .from(("private", "portal_announcements"))
        .and_where(Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column("announcements")
                    .from(("private", "assist_actor"))
                    .take()
                    .into(),
            ),
        ))
        .take()
}
pub(super) fn assist_revisions() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "id"),
            ("r", "announcement_id"),
            ("r", "revision"),
            ("r", "title_de"),
            ("r", "title_en"),
            ("r", "body_de"),
            ("r", "body_en"),
            ("r", "important"),
            ("r", "audience_roles"),
            ("r", "starts_at"),
            ("r", "ends_at"),
            ("r", "time_zone"),
            ("r", "created_by"),
            ("r", "created_at"),
        ])
        .from_as(("private", "announcement_revisions"), "r")
        .join_as(
            InnerJoin,
            ("private", "assist_admin"),
            "a",
            Expr::col(("a", "id")).eq(Expr::col(("r", "announcement_id"))),
        )
        .and_where(
            Expr::col(("r", "id"))
                .eq(Expr::col(("a", "draft_revision_id")))
                .or(Expr::col(("r", "id")).eq(Expr::col(("a", "published_revision_id")))),
        )
        .take()
}
pub(super) fn assist_publications() -> SelectStatement {
    Query::select()
        .columns([("p", "revision_id"), ("p", "published_at")])
        .from_as(("private", "announcement_publications"), "p")
        .join_as(
            InnerJoin,
            ("private", "assist_admin"),
            "a",
            Expr::col(("a", "published_revision_id")).eq(Expr::col(("p", "revision_id"))),
        )
        .take()
}
pub(super) fn assist_recipients() -> SelectStatement {
    let audience =
        Expr::from(Func::cust("pg_catalog.cardinality").arg(Expr::col(("r", "audience_roles"))))
            .eq(0)
            .or(exists(
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id")).eq(Expr::col(("p", "id"))).and(
                    Expr::col(("u", "role")).eq(PgFunc::any(Expr::col(("r", "audience_roles")))),
                ),
            ));
    Query::select()
        .column(("p", "id"))
        .expr_as(Expr::col(("r", "id")), "revision_id")
        .from_as(("public", "profiles"), "p")
        .join_as(
            CrossJoin,
            ("private", "assist_revisions"),
            "r",
            Expr::val(true),
        )
        .join_as(
            InnerJoin,
            ("private", "assist_publications"),
            "b",
            Expr::col(("b", "revision_id")).eq(Expr::col(("r", "id"))),
        )
        .and_where(Expr::col(("p", "active")))
        .and_where(Expr::col(("r", "important")))
        .and_where(path_expr().eq("/rpc/manage_announcement"))
        .and_where(audience)
        .take()
}
pub(super) fn assist_organisations() -> SelectStatement {
    Query::select()
        .column(("o", "id"))
        .expr_as(Expr::col(("o", "name")), "label")
        .from_as(("public", "organisations"), "o")
        .join_as(CrossJoin, ("private", "assist_actor"), "a", Expr::val(true))
        .and_where(
            Expr::col(("a", "companies")).or(Expr::col(("o", "id")).in_subquery(
                Query::select()
                    .column("organisation_id")
                    .from(("private", "dashboard_memberships"))
                    .take(),
            )),
        )
        .take()
}
pub(super) fn assist_claims() -> SelectStatement {
    Query::select()
        .column(("c", "id"))
        .expr_as(Expr::col(("j", "title")), "label")
        .expr_as(Expr::col(("c", "created_at")), "created_at")
        .expr_as(
            Expr::col(("c", "lecturer_id")).eq(Expr::col(("a", "id"))),
            "mine",
        )
        .from_as(("public", "job_claims"), "c")
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).eq(Expr::col(("c", "job_id"))),
        )
        .join_as(CrossJoin, ("private", "assist_actor"), "a", Expr::val(true))
        .and_where(
            Expr::col(("c", "lecturer_id"))
                .eq(Expr::col(("a", "id")))
                .or(Expr::col(("a", "courses"))),
        )
        .take()
}
pub(super) fn assist_topic_facts() -> SelectStatement {
    Query::select()
        .columns([("t", "id"), ("t", "parent_id")])
        .expr_as(
            Expr::col(("t", "archived_at")).is_null().and(exists(
                ("public", "lecturer_topics"),
                "q",
                Expr::col(("q", "user_id"))
                    .eq(Expr::col(("a", "id")))
                    .and(Expr::col(("q", "topic_id")).eq(Expr::col(("t", "id")))),
            )),
            "selected",
        )
        .from_as(("public", "topics"), "t")
        .join_as(CrossJoin, ("private", "assist_actor"), "a", Expr::val(true))
        .and_where(Expr::col(("a", "courses")).not())
        .and_where(exists(
            ("private", "installation_identity"),
            "i",
            Expr::col(("i", "edition")).ne("internal"),
        ))
        .and_where(exists(
            ("private", "reader_roles"),
            "role",
            Expr::col(("role", "role")).is_in(["lecturer", "senior_lecturer"]),
        ))
        .take()
}
pub(super) fn assist_staff() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("p", "id")), "id")
        .expr_as(Expr::col(("p", "display_name")), "name")
        .from_as(("public", "profiles"), "p")
        .and_where(
            Expr::col(("p", "active"))
                .and(scalar_field("assist_actor", "support"))
                .and(exists(
                    ("public", "user_roles"),
                    "u",
                    Expr::col(("u", "user_id"))
                        .eq(Expr::col(("p", "id")))
                        .and(Expr::exists(
                            Query::select()
                                .expr(one())
                                .from_as(("public", "role_permissions"), "rp")
                                .and_where(Expr::col(("rp", "role")).eq(Expr::col(("u", "role"))))
                                .and_where(Expr::col(("rp", "permission")).eq("support.manage"))
                                .take(),
                        )),
                )),
        )
        .take()
}

pub(super) fn assist_tickets() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("t", "title"),
            ("t", "description"),
            ("t", "category"),
            ("t", "status"),
            ("t", "priority"),
            ("t", "version"),
            ("t", "created_at"),
            ("t", "updated_at"),
            ("t", "resolved_at"),
            ("t", "closed_at"),
        ])
        .expr_as(Expr::col(("p", "display_name")), "requester_name")
        .column(("t", "assigned_to"))
        .expr_as(Expr::col(("s", "display_name")), "assigned_name")
        .expr_as(Expr::col(("a", "support")), "can_manage")
        .expr_as(
            Expr::col(("t", "requester_id")).eq(Expr::col(("a", "id"))),
            "mine",
        )
        .expr_as(Expr::col(("c", "id")), "course_run_id")
        .expr_as(Expr::col(("j", "id")), "claim_id")
        .expr_as(Expr::col(("o", "id")), "organisation_id")
        .from_as(("private", "support_tickets"), "t")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).eq(Expr::col(("t", "requester_id"))),
        )
        .join_as(
            LeftJoin,
            ("public", "profiles"),
            "s",
            Expr::col(("s", "id")).eq(Expr::col(("t", "assigned_to"))),
        )
        .join_as(CrossJoin, ("private", "assist_actor"), "a", Expr::val(true))
        .join_as(
            LeftJoin,
            ("private", "assist_courses"),
            "c",
            Expr::col(("c", "id")).eq(Expr::col(("t", "course_run_id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "assist_claims"),
            "j",
            Expr::col(("j", "id"))
                .eq(Expr::col(("t", "claim_id")))
                .and(Expr::col(("j", "mine")).or(Expr::col(("a", "support")))),
        )
        .join_as(
            LeftJoin,
            ("private", "assist_organisations"),
            "o",
            Expr::col(("o", "id")).eq(Expr::col(("t", "organisation_id"))),
        )
        .and_where(
            Expr::col(("t", "requester_id"))
                .eq(Expr::col(("a", "id")))
                .or(Expr::col(("a", "support"))),
        )
        .take()
}
pub(super) fn assist_messages() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("m", "ticket_id")), "ticket_id")
        .column(("m", "id"))
        .expr_as(Expr::col(("p", "display_name")), "author_name")
        .columns([("m", "body"), ("m", "internal"), ("m", "created_at")])
        .from_as(("private", "support_messages"), "m")
        .join_as(
            InnerJoin,
            ("private", "assist_tickets"),
            "t",
            Expr::col(("t", "id")).eq(Expr::col(("m", "ticket_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).eq(Expr::col(("m", "author_id"))),
        )
        .and_where(
            Expr::col(("m", "internal"))
                .not()
                .or(Expr::col(("t", "can_manage"))),
        )
        .take()
}
pub(super) fn assist_events() -> SelectStatement {
    Query::select()
        .columns([("e", "ticket_id"), ("e", "id")])
        .expr_as(Expr::col(("p", "display_name")), "actor_name")
        .columns([
            ("e", "action"),
            ("e", "reason"),
            ("e", "previous_status"),
            ("e", "new_status"),
            ("e", "created_at"),
        ])
        .from_as(("private", "support_events"), "e")
        .join_as(
            InnerJoin,
            ("private", "assist_tickets"),
            "t",
            Expr::col(("t", "id")).eq(Expr::col(("e", "ticket_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).eq(Expr::col(("e", "actor_id"))),
        )
        .and_where(
            Expr::col(("e", "internal"))
                .not()
                .or(Expr::col(("t", "can_manage"))),
        )
        .take()
}
pub(super) fn assist_files() -> SelectStatement {
    Query::select()
        .columns([
            ("x", "ticket_id"),
            ("x", "id"),
            ("x", "document_id"),
            ("x", "version_id"),
        ])
        .expr_as(Expr::col(("v", "original_name")), "name")
        .columns([("x", "internal"), ("x", "created_at")])
        .from_as(("private", "support_attachments"), "x")
        .join_as(
            InnerJoin,
            ("private", "assist_tickets"),
            "t",
            Expr::col(("t", "id")).eq(Expr::col(("x", "ticket_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).eq(Expr::col(("x", "version_id"))),
        )
        .and_where(
            Expr::col(("x", "internal"))
                .not()
                .or(Expr::col(("t", "can_manage"))),
        )
        .take()
}
pub(super) fn assist_report() -> SelectStatement {
    Query::select()
        .columns(["category", "status", "created_at", "resolved_at"])
        .from(("private", "support_tickets"))
        .and_where(Expr::SubQuery(
            None,
            Box::new(
                Query::select()
                    .column("support")
                    .from(("private", "assist_actor"))
                    .take()
                    .into(),
            ),
        ))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn assistance_reads_keep_reader_and_internal_message_fences() {
        let notices = assist_notices().to_string(PostgresQueryBuilder);
        let tickets = assist_tickets().to_string(PostgresQueryBuilder);
        let messages = assist_messages().to_string(PostgresQueryBuilder);
        assert!(notices.contains("announcement_publications"));
        assert!(tickets.contains("assist_courses"));
        assert!(messages.contains("can_manage"));
    }
}

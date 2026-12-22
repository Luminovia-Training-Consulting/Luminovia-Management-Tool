//! Registry keys select fixed relations. Subject restrictions come before
//! the administrative fallback, including for chats and personal records.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

fn selected(
    id: Expr,
    label: Expr,
    table: (&'static str, &'static str),
    alias: &'static str,
    filter: Expr,
) -> SelectStatement {
    Query::select()
        .expr_as(id, "id")
        .expr_as(label, "label")
        .from_as(table, alias)
        .and_where(filter)
        .take()
}
fn no_label() -> Expr {
    Expr::val(Option::<String>::None)
}
fn rank_profile() -> SelectStatement {
    let privileged = Expr::col(("u", "role"))
        .is_in(["management", "admin"])
        .or(Expr::col(("a", "authority_rank"))
            .eq(1)
            .and(Expr::col(("u", "role")).is_in([
                "client",
                "participant",
                "guest",
                "lecturer",
                "senior_lecturer",
            ])));
    let restricted = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(privileged)
            .take(),
    );
    let allowed = Expr::col(("a", "authority_rank"))
        .eq(3)
        .or(Expr::col(("a", "authority_rank"))
            .gt(0)
            .and(restricted.not()));
    selected(
        Expr::col(("p", "id")),
        Expr::col(("p", "display_name")).cast_as("text"),
        ("public", "profiles"),
        "p",
        Expr::col(("a", "kind")).eq("account").and(
            Expr::col(("a", "roles"))
                .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id"))))
                .and(allowed),
        ),
    )
}
fn plain(
    schema: &'static str,
    table: &'static str,
    alias: &'static str,
    id: &'static str,
    kind: &'static str,
) -> SelectStatement {
    selected(
        Expr::col((alias, id)),
        no_label(),
        (schema, table),
        alias,
        Expr::col(("a", "kind")).eq(kind),
    )
}
fn resources() -> SelectStatement {
    let profiles = rank_profile();
    let personal = plain("public", "personal_events", "e", "id", "personal_event")
        .and_where(Expr::col(("e", "user_id")).equals(("a", "id")))
        .take();
    let availability = plain("public", "lecturer_availability", "e", "id", "availability")
        .and_where(Expr::col(("e", "user_id")).equals(("a", "id")))
        .take();
    let saved = plain("private", "saved_job_views", "v", "id", "saved_job_view")
        .and_where(Expr::col(("v", "user_id")).equals(("a", "id")))
        .take();
    let contract = plain("public", "contracts", "c", "id", "contract")
        .and_where(
            Expr::col(("a", "contracts")).and(
                Expr::col(("c", "user_id"))
                    .equals(("a", "id"))
                    .or(Expr::col(("a", "read_contracts"))),
            ),
        )
        .take();
    let invoices = plain("public", "invoices", "i", "id", "invoice")
        .and_where(Expr::col(("a", "finance")))
        .take();
    let payments = Query::select()
        .expr_as(Expr::col(("p", "id")), "id")
        .expr_as(no_label(), "label")
        .from_as(("public", "payment_records"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "invoices"),
            "i",
            Expr::col(("i", "id")).equals(("p", "invoice_id")),
        )
        .and_where(
            Expr::col(("a", "kind"))
                .eq("payment")
                .and(Expr::col(("a", "finance"))),
        )
        .take();
    let chats = Query::select()
        .expr_as(Expr::col(("r", "id")), "id")
        .expr_as(no_label(), "label")
        .from_as(("public", "chat_rooms"), "r")
        .and_where(Expr::col(("a", "kind")).eq("chat_room"))
        .and_where(
            Expr::col(("r", "id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "reader_task_rooms"))
                    .take(),
            ),
        )
        .and_where(
            Expr::col(("r", "owner_id"))
                .eq(Expr::col(("a", "id")))
                .or(Expr::col(("r", "kind"))
                    .is_in(["participant_course", "lecturer_course"])
                    .and(Expr::col(("a", "courses")))),
        )
        .take();
    let messages = Query::select()
        .expr_as(Expr::col(("m", "id")), "id")
        .expr_as(no_label(), "label")
        .from_as(("public", "messages"), "m")
        .join_as(
            JoinType::InnerJoin,
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id")).equals(("m", "room_id")),
        )
        .and_where(Expr::col(("a", "kind")).eq("message"))
        .and_where(
            Expr::col(("r", "id")).in_subquery(
                Query::select()
                    .column("id")
                    .from(("private", "reader_task_rooms"))
                    .take(),
            ),
        )
        .and_where(
            Expr::col(("m", "sender_id"))
                .eq(Expr::col(("a", "id")))
                .or(Expr::col(("r", "kind")).ne("dm").and(
                    Expr::col(("r", "owner_id"))
                        .eq(Expr::col(("a", "id")))
                        .or(Expr::col(("a", "moderate"))),
                )),
        )
        .take();
    let docs = Query::select()
        .expr_as(Expr::col(("d", "id")), "id")
        .expr_as(no_label(), "label")
        .from_as(("public", "documents"), "d")
        .and_where(Expr::col(("a", "kind")).eq("document"))
        .and_where(Expr::col(("d", "kind")).is_not_in([
            "organisation_contract",
            "portfolio_evidence",
            "expense_receipt",
        ]))
        .and_where(
            Expr::col(("d", "owner_id"))
                .eq(Expr::col(("a", "id")))
                .or(Expr::col(("a", "manager"))
                    .and(Expr::col(("a", "jobs")))
                    .and(Expr::col(("d", "scope")).is_in(["job_before", "job_after"]))
                    .and(Expr::col(("d", "kind")).eq("material"))
                    .and(
                        Expr::col(("d", "job_id")).in_subquery(
                            Query::select()
                                .column("id")
                                .from(("private", "reader_visible_jobs"))
                                .take(),
                        ),
                    )
                    .and(Expr::exists(
                        Query::select()
                            .expr(Expr::val(1))
                            .from_as(("private", "learning_file_documents"), "f")
                            .and_where(Expr::col(("f", "id")).equals(("d", "id")))
                            .and_where(Expr::col(("f", "unfenced")))
                            .and_where(Expr::col(("f", "restorable")))
                            .and_where(Expr::col(("f", "deleted_at")).is_null())
                            .take(),
                    ))),
        )
        .take();
    let jobs = Query::select()
        .expr_as(Expr::col(("j", "id")), "id")
        .expr_as(Expr::col(("j", "title")), "label")
        .from_as(("public", "jobs"), "j")
        .and_where(Expr::col(("a", "kind")).eq("job"))
        .and_where(
            Expr::col(("a", "manager")).or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_job_owners"), "w")
                    .join_as(
                        JoinType::InnerJoin,
                        ("private", "dashboard_memberships"),
                        "m",
                        Expr::col(("m", "organisation_id")).equals(("w", "organisation_id")),
                    )
                    .and_where(Expr::col(("w", "job_id")).equals(("j", "id")))
                    .take(),
            )),
        )
        .take();
    let contacts = selected(
        Expr::col(("c", "id")),
        Expr::col(("c", "name")),
        ("public", "organisation_contacts"),
        "c",
        Expr::col(("a", "kind"))
            .eq("organisation_contact")
            .and(Expr::col(("a", "manager")).or(Expr::col(("a", "companies")))),
    );
    let course_runs = Query::select()
        .expr_as(Expr::col(("r", "id")), "id")
        .expr_as(Expr::col(("t", "title")), "label")
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_templates"),
            "t",
            Expr::col(("t", "id")).equals(("r", "template_id")),
        )
        .and_where(Expr::col(("a", "kind")).eq("course_run"))
        .and_where(
            Expr::col(("a", "manager")).or(Expr::col(("a", "courses")).or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_deletion_courses"), "d")
                    .and_where(Expr::col(("d", "id")).equals(("r", "id")))
                    .and_where(Expr::col(("d", "kind")).eq("course_run"))
                    .and_where(Expr::col(("d", "organisation_id")).equals(("r", "organisation_id")))
                    .take(),
            ))),
        )
        .take();
    let templates = Query::select()
        .expr_as(Expr::col(("t", "id")), "id")
        .expr_as(Expr::col(("t", "title")), "label")
        .from_as(("public", "course_templates"), "t")
        .and_where(Expr::col(("a", "kind")).eq("course_template"))
        .and_where(
            Expr::col(("a", "manager")).or(Expr::col(("a", "courses")).or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("private", "reader_deletion_courses"), "d")
                    .and_where(Expr::col(("d", "id")).equals(("t", "id")))
                    .and_where(Expr::col(("d", "kind")).eq("course_template"))
                    .and_where(
                        Expr::col(("d", "organisation_id")).equals(("t", "owner_organisation_id")),
                    )
                    .take(),
            ))),
        )
        .take();
    let organisations = Query::select()
        .expr_as(Expr::col(("o", "id")), "id")
        .expr_as(Expr::col(("o", "name")), "label")
        .from_as(("public", "organisations"), "o")
        .and_where(
            Expr::col(("a", "kind"))
                .eq("organisation")
                .and(Expr::col(("a", "manager"))),
        )
        .take();
    let topics = Query::select()
        .expr_as(Expr::col(("q", "id")), "id")
        .expr_as(Expr::col(("q", "label_de")), "label")
        .from_as(("public", "topics"), "q")
        .and_where(
            Expr::col(("a", "kind"))
                .eq("topic")
                .and(Expr::col(("a", "manager"))),
        )
        .take();
    let blocks = Query::select()
        .expr_as(Expr::col(("b", "id")), "id")
        .expr_as(Expr::col(("b", "title")), "label")
        .from_as(("public", "building_blocks"), "b")
        .and_where(
            Expr::col(("a", "kind"))
                .eq("building_block")
                .and(Expr::col(("a", "manager"))),
        )
        .take();
    let claims = plain("public", "job_claims", "c", "id", "assignment")
        .and_where(Expr::col(("a", "manager")))
        .take();
    let sessions = plain("public", "course_sessions", "s", "id", "course_session")
        .and_where(Expr::col(("a", "manager")))
        .take();
    let wiki = plain("public", "wiki_pages", "w", "id", "wiki_page")
        .and_where(Expr::col(("a", "manager")))
        .take();
    let threads = plain("public", "forum_threads", "t", "id", "forum_thread")
        .and_where(Expr::col(("a", "manager")))
        .take();
    let posts = plain("public", "forum_posts", "p", "id", "forum_post")
        .and_where(Expr::col(("a", "manager")))
        .take();
    let comments = plain(
        "private",
        "resource_comments",
        "c",
        "id",
        "resource_comment",
    )
    .and_where(Expr::col(("a", "manager")))
    .take();
    let reviews = plain("public", "course_reviews", "c", "id", "course_review")
        .and_where(Expr::col(("a", "manager")))
        .take();
    let announcements = plain("private", "portal_announcements", "n", "id", "announcement")
        .and_where(Expr::col(("a", "manager")))
        .take();
    let events = plain("public", "global_events", "e", "id", "global_event")
        .and_where(Expr::col(("a", "manager")))
        .take();
    let mut union = profiles;
    for query in [
        personal,
        availability,
        saved,
        contract,
        invoices,
        payments,
        chats,
        messages,
        docs,
        jobs,
        contacts,
        course_runs,
        templates,
        organisations,
        topics,
        blocks,
        claims,
        sessions,
        wiki,
        threads,
        posts,
        comments,
        reviews,
        announcements,
        events,
    ] {
        union.union(UnionType::All, query);
    }
    union.take()
}

pub(super) fn rows() -> SelectStatement {
    Query::select()
        .columns([("d", "id"), ("d", "label")])
        .from_as(("private", "deletion_index_actor"), "a")
        .join_lateral(JoinType::InnerJoin, resources(), "d", Expr::val(true))
        .and_where(Expr::col(("a", "route")).eq("/rpc/deletion_resources"))
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn registry_resources_keep_subject_gates_and_admin_fallbacks() {
        let sql = rows().to_string(PostgresQueryBuilder);
        assert!(sql.contains("reader_task_rooms"));
        assert!(sql.contains("learning_file_documents"));
        assert!(sql.contains("authority_rank"));
        assert!(sql.contains("/rpc/deletion_resources"));
        assert!(sql.contains("UNION ALL"));
    }
}

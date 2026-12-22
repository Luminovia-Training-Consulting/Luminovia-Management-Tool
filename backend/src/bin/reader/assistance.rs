//! Scope every ticket, message, linked resource and current announcement to its reader.
use super::Projection;

mod courses {
    use crate::{commands::selected_uuid, reader_scope::teaching_role};
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait,
        JoinType::{CrossJoin, InnerJoin},
        Query, SelectStatement, UnionType, WithClause,
        extension::postgres::PgFunc,
    };

    fn confirmed_claims() -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .take()
    }

    fn assigned() -> Expr {
        let membership = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "academy_course_instructors"), "x")
                .and_where(Expr::col(("x", "course_id")).equals(("r", "id")))
                .and_where(Expr::col(("x", "claim_id")).equals(("c", "id")))
                .and_where(Expr::col(("x", "instructor_id")).equals(("a", "id")))
                .and_where(Expr::col(("x", "released_at")).is_null())
                .take(),
        );
        Expr::exists(
            confirmed_claims()
                .and_where(Expr::col(("c", "lecturer_id")).equals(("a", "id")))
                .and_where(Expr::col(("i", "edition")).eq("internal").or(membership))
                .take(),
        )
    }

    fn requirements_met() -> Expr {
        let template = Query::select()
            .column(("q", "topic_id"))
            .from_as(("public", "course_template_topics"), "q")
            .and_where(Expr::col(("q", "template_id")).equals(("r", "template_id")))
            .take();
        let required = Query::select()
            .column(("q", "topic_id"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                InnerJoin,
                ("public", "job_requirements"),
                "q",
                Expr::col(("q", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("j", "status")).eq("published"))
            .union(UnionType::All, template)
            .take();
        let exists = || Query::select().expr(1).from("required").take();
        let any = Expr::exists(exists());
        let accepted = Expr::exists(
            exists()
                .and_where(selected_uuid(
                    Expr::col("topic_id"),
                    "luminovia.support_topics",
                ))
                .take(),
        );
        Expr::from(
            Query::select()
                .expr(any.not().or(accepted))
                .with_cte(
                    WithClause::new()
                        .cte(
                            CommonTableExpression::new()
                                .table_name("required")
                                .query(required)
                                .to_owned(),
                        )
                        .to_owned(),
                )
                .take(),
        )
    }

    pub(super) fn assist_courses() -> SelectStatement {
        let language = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "lecturer_matching_preferences"), "m")
                .and_where(Expr::col(("m", "user_id")).equals(("a", "id")))
                .and_where(
                    Expr::col(("r", "teaching_language"))
                        .eq(PgFunc::any(Expr::col(("m", "teaching_languages")))),
                )
                .take(),
        );
        let unfilled = Expr::col(("i", "edition"))
            .ne("internal")
            .and(Expr::col(("r", "published")))
            .and(Expr::col(("r", "archived_at")).is_null())
            .and(Expr::col(("r", "teaching_language")).is_null().or(language))
            .and(Expr::exists(confirmed_claims()).not())
            .and(requirements_met());
        let blocked = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "reader_company_blocks"), "b")
                .and_where(Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")))
                .take(),
        );
        let client = Expr::col(("r", "organisation_id")).in_subquery(
            Query::select()
                .column("organisation_id")
                .from(("private", "reader_lms_clients"))
                .take(),
        );
        Query::select()
            .column(("r", "id"))
            .expr_as(Expr::col(("t", "title")), "label")
            .column(("r", "created_at"))
            .from_as(("public", "course_runs"), "r")
            .join_as(
                InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(CrossJoin, ("private", "assist_actor"), "a", Expr::val(true))
            .join_as(
                CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .and_where(
                Expr::col(("a", "courses")).or(client).or(teaching_role()
                    .and(blocked.not())
                    .and(assigned().or(unfilled))),
            )
            .take()
    }

    #[test]
    fn course_support_keeps_confirmed_claim_and_candidate_requirement_scopes() {
        let sql = assist_courses().to_string(sea_query::PostgresQueryBuilder);
        assert!(sql.contains("academy_course_instructors"));
        assert!(sql.contains("reader_company_blocks"));
        assert!(sql.contains(r#"WITH "required" AS"#));
        assert!(sql.contains("luminovia.support_topics"));
    }
}
#[path = "assistance/reads.rs"]
pub(super) mod reads;
mod write {
    use crate::commands::{
        Commands, filtered_member, member, path, scalar_field, setting_uuid, uid,
    };
    use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};
    use std::io::{self, Write};

    const MANAGE: &str = "/rpc/manage_announcement";
    const ACK: &str = "/rpc/acknowledge_announcement";
    const CREATE: &str = "/rpc/create_support_ticket";
    const UPDATE: &str = "/rpc/update_support_ticket";

    fn pair(table: &'static str, first: &'static str, second: &'static str) -> SelectStatement {
        Query::select()
            .columns([first, second])
            .from(("private", table))
            .take()
    }
    fn tuple(first: &'static str, second: &'static str) -> Expr {
        Expr::tuple([Expr::col(first), Expr::col(second)])
    }

    const ANNOUNCEMENT_AUDIT_ACTIONS: [&str; 4] = [
        "announcement.draft_saved",
        "announcement.published",
        "announcement.archived",
        "announcement.recovered",
    ];
    const SUPPORT_AUDIT_ACTIONS: [&str; 10] = [
        "support.created",
        "support.reply",
        "support.internal_note",
        "support.status",
        "support.reopen",
        "support.priority",
        "support.assign",
        "support.links",
        "support.attach",
        "support.delete",
    ];

    fn own(field: &'static str) -> Expr {
        Expr::col(field).eq(uid())
    }
    fn notice(field: &'static str) -> Expr {
        member(field, "assist_notices", "id")
    }
    fn ticket(field: &'static str) -> Expr {
        member(field, "assist_tickets", "id")
    }
    fn update(field: &'static str) -> Expr {
        member(field, "assist_update_ticket", "id")
    }
    fn announcement() -> Expr {
        Expr::col("kind").eq("portal_announcement")
    }
    fn has_actor() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "assist_actor"))
                .take(),
        )
    }
    fn support() -> Expr {
        scalar_field("assist_actor", "support")
    }
    fn message_policy() -> Expr {
        Expr::col("internal").not().or(support())
    }

    fn install_lock(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let audit = Expr::col("action")
            .is_in(ANNOUNCEMENT_AUDIT_ACTIONS)
            .and(member("resource_id", "assist_admin", "id"))
            .or(Expr::col("action")
                .is_in(SUPPORT_AUDIT_ACTIONS)
                .and(ticket("resource_id")));
        c.install_built(
            "assist_lock_",
            path().is_in([MANAGE, ACK, CREATE, UPDATE]).and(has_actor()),
            &[
                (
                    "account",
                    "id",
                    "public.profiles",
                    own("id").and(Expr::col("active")),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "role",
                    "public.user_roles",
                    own("user_id"),
                    "select,update(role)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id",
                    "public.audit_events",
                    own("actor_id").and(audit),
                    "insert",
                ),
            ],
        )
    }

    fn install_ack(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "assist_ack_",
            path().eq(ACK),
            &[
                (
                    "current",
                    "published_revision_id",
                    "private.portal_announcements",
                    notice("published_revision_id"),
                    "select,update(published_revision_id)",
                ),
                (
                    "receipts",
                    "user_id,revision_id,acknowledged_at",
                    "private.announcement_acknowledgements",
                    own("user_id").and(notice("revision_id")),
                    "select,insert(user_id,revision_id)",
                ),
                (
                    "messages",
                    "resource_id,read_at",
                    "public.notifications",
                    own("user_id")
                        .and(announcement())
                        .and(notice("resource_id")),
                    "select,update(read_at)",
                ),
            ],
        )
    }

    fn install_edit(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "assist_edit_",
            path()
                .eq(MANAGE)
                .and(scalar_field("assist_actor", "announcements")),
            &[
                (
                    "notices",
                    concat!(
                        "id,version,created_by,draft_revision_id,",
                        "published_revision_id,updated_at,archived_at",
                    ),
                    "private.portal_announcements",
                    Expr::val(true),
                    concat!(
                        "select,insert(created_by),update(version,",
                        "draft_revision_id,published_revision_id,updated_at,",
                        "archived_at)",
                    ),
                ),
                (
                    "revisions",
                    concat!(
                        "id,announcement_id,revision,title_de,title_en,",
                        "body_de,body_en,important,audience_roles,starts_at,",
                        "ends_at,time_zone,created_by",
                    ),
                    "private.announcement_revisions",
                    own("created_by"),
                    concat!(
                        "select(id),insert(announcement_id,revision,",
                        "title_de,title_en,body_de,body_en,important,",
                        "audience_roles,starts_at,ends_at,time_zone,",
                        "created_by)",
                    ),
                ),
                (
                    "publications",
                    "revision_id,published_by",
                    "private.announcement_publications",
                    own("published_by").and(filtered_member(
                        "revision_id",
                        "assist_admin",
                        "draft_revision_id",
                        Expr::col("archived_at").is_null(),
                    )),
                    "insert",
                ),
                (
                    "notifications",
                    "user_id,kind,resource_id,id,created_at",
                    "public.notifications",
                    announcement().and(tuple("user_id", "resource_id").in_subquery(pair(
                        "assist_recipients",
                        "id",
                        "revision_id",
                    ))),
                    "select(id,created_at),insert(user_id,kind,resource_id)",
                ),
                (
                    "requests",
                    "actor_id,request_id,payload,result",
                    "private.announcement_requests",
                    own("actor_id"),
                    "select,insert",
                ),
            ],
        )
    }

    fn install_write(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let managers = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "u")
                .join_as(
                    InnerJoin,
                    ("public", "role_permissions"),
                    "r",
                    Expr::col(("r", "role")).equals(("u", "role")),
                )
                .and_where(Expr::col(("u", "user_id")).equals(("profiles", "id")))
                .and_where(Expr::col(("r", "permission")).eq("support.manage"))
                .take(),
        );
        let alert_requester = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "support_tickets"), "t")
                .and_where(Expr::col(("t", "id")).equals(("notifications", "resource_id")))
                .and_where(Expr::col(("t", "requester_id")).equals(("notifications", "user_id")))
                .take(),
        );
        c.install_built(
            "assist_write_",
            path().is_in([CREATE, UPDATE]).and(has_actor()),
            &[
                (
                    "requests",
                    "actor_id,request_id,signature,ticket_id,created_at",
                    "private.support_requests",
                    own("actor_id"),
                    "select,insert",
                ),
                (
                    "tickets",
                    concat!(
                        "id,requester_id,title,description,category,",
                        "course_run_id,claim_id,organisation_id,created_at",
                    ),
                    "private.support_tickets",
                    own("requester_id"),
                    concat!(
                        "select(id,created_at),insert(requester_id,title,",
                        "description,category,course_run_id,claim_id,",
                        "organisation_id)",
                    ),
                ),
                (
                    "events",
                    concat!(
                        "ticket_id,actor_id,action,reason,previous_status,",
                        "new_status,internal",
                    ),
                    "private.support_events",
                    own("actor_id").and(filtered_member(
                        "ticket_id",
                        "assist_tickets",
                        "id",
                        Expr::col("internal").not().or(Expr::col("can_manage")),
                    )),
                    "insert",
                ),
                (
                    "staff",
                    "id",
                    "public.profiles",
                    Expr::col("active").and(managers),
                    "select",
                ),
                (
                    "alerts",
                    "user_id,kind,resource_id,created_at,read_at",
                    "public.notifications",
                    Expr::col("kind")
                        .eq("support_update")
                        .and(Expr::col("user_id").ne(uid()))
                        .and(ticket("resource_id"))
                        .and(member("user_id", "assist_write_staff", "id").or(alert_requester)),
                    "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
                ),
            ],
        )
    }

    fn install_update(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let shared = Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "course_resources"), "r")
                .join_as(
                    InnerJoin,
                    ("public", "document_versions"),
                    "v",
                    Expr::col(("v", "id")).equals(("r", "version_id")),
                )
                .and_where(Expr::col(("v", "document_id")).equals(("documents", "id")))
                .take(),
        );
        c.install_built(
            "assist_update_",
            path().eq(UPDATE).and(has_actor()),
            &[
                (
                    "ticket",
                    concat!(
                        "id,requester_id,status,priority,version,",
                        "assigned_to,updated_at,closed_at,resolved_at,",
                        "course_run_id,claim_id,organisation_id",
                    ),
                    "private.support_tickets",
                    Expr::col("id")
                        .eq(setting_uuid("luminovia.support_ticket"))
                        .and(own("requester_id").or(support())),
                    "select,update(version,updated_at)",
                ),
                (
                    "manager",
                    "id,priority,assigned_to,course_run_id,claim_id,organisation_id",
                    "private.support_tickets",
                    update("id").and(support()),
                    concat!(
                        "select,update(priority,assigned_to,course_run_id,",
                        "claim_id,organisation_id)",
                    ),
                ),
                (
                    "status",
                    "id,status,resolved_at,closed_at",
                    "private.support_tickets",
                    update("id"),
                    "select,update(status,resolved_at,closed_at)",
                ),
                (
                    "messages",
                    "ticket_id,author_id,body,internal",
                    "private.support_messages",
                    own("author_id")
                        .and(update("ticket_id"))
                        .and(message_policy()),
                    "insert",
                ),
                (
                    "documents",
                    "id,current_version_id",
                    "public.documents",
                    own("owner_id")
                        .and(own("uploaded_by"))
                        .and(Expr::col("scope").eq("personal"))
                        .and(Expr::col("kind").eq("material"))
                        .and(Expr::col("status").eq("clean"))
                        .and(Expr::col("deleted_at").is_null())
                        .and(shared.not()),
                    "select,update(id)",
                ),
                (
                    "versions",
                    "id,document_id,status,sha256,version",
                    "public.document_versions",
                    member("document_id", "assist_update_documents", "id"),
                    "select",
                ),
                (
                    "files",
                    "ticket_id,document_id,version_id,attached_by,internal",
                    "private.support_attachments",
                    own("attached_by")
                        .and(update("ticket_id"))
                        .and(message_policy())
                        .and(tuple("document_id", "version_id").in_subquery(pair(
                            "assist_update_documents",
                            "id",
                            "current_version_id",
                        ))),
                    "insert",
                ),
            ],
        )
    }

    fn install_delete(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        let by_ticket = Expr::col("ticket_id").eq(setting_uuid("luminovia.support_ticket"));
        let ticket_id = Expr::col("id").eq(setting_uuid("luminovia.support_ticket"));
        c.install_built(
            "assist_delete_",
            path().eq(UPDATE).and(has_actor()).and(support()),
            &[
                (
                    "notifications",
                    "id,kind,resource_id",
                    "public.notifications",
                    Expr::col("kind")
                        .eq("support_update")
                        .and(Expr::col("resource_id").eq(setting_uuid("luminovia.support_ticket"))),
                    "select,delete",
                ),
                (
                    "attachments",
                    "id,ticket_id",
                    "private.support_attachments",
                    by_ticket.clone(),
                    "select,delete",
                ),
                (
                    "events",
                    "id,ticket_id",
                    "private.support_events",
                    by_ticket.clone(),
                    "select,delete",
                ),
                (
                    "messages",
                    "id,ticket_id",
                    "private.support_messages",
                    by_ticket.clone(),
                    "select,delete",
                ),
                (
                    "requests",
                    "actor_id,request_id,ticket_id",
                    "private.support_requests",
                    by_ticket,
                    "select,delete",
                ),
                (
                    "ticket",
                    "id,version",
                    "private.support_tickets",
                    ticket_id,
                    "select,delete",
                ),
            ],
        )
    }

    pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        for install in [
            install_lock,
            install_ack,
            install_edit,
            install_write,
            install_update,
            install_delete,
        ] {
            install(c)?;
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn delete_views_require_support_capability_and_allow_support_delete_audit() {
            let mut out = Vec::new();
            let mut cmds = Commands::new(&mut out, Some("writer"));
            commands(&mut cmds).unwrap();
            let rendered = String::from_utf8(out).unwrap();
            assert!(rendered.contains("'support.delete'"));
            for suffix in [
                "notifications",
                "attachments",
                "events",
                "messages",
                "requests",
                "ticket",
            ] {
                assert!(
                    rendered.contains(&format!(
                        "grant select,delete on private.assist_delete_{suffix} to authenticated;"
                    )),
                    "missing delete grant for {suffix}"
                );
                assert!(
                rendered.contains(&format!(
                    "create or replace view private.assist_delete_{suffix} with (security_barrier=true) as"
                )),
                "missing view for {suffix}"
            );
            }
            assert!(rendered.contains(r#"FROM "private"."assist_actor""#));
            assert!(rendered.contains(r#"SELECT "support" FROM "private"."assist_actor""#));
        }
    }
}
pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("assist_actor", reads::assist_actor()),
    built_view!("assist_notices", reads::assist_notices()),
    built_view!("assist_admin", reads::assist_admin()),
    built_view!("assist_revisions", reads::assist_revisions()),
    built_view!("assist_publications", reads::assist_publications()),
    built_view!("assist_recipients", reads::assist_recipients()),
    built_view!("assist_organisations", reads::assist_organisations()),
    built_view!("assist_claims", reads::assist_claims()),
    built_view!("assist_topic_facts", reads::assist_topic_facts()),
    built_view!("assist_courses", courses::assist_courses()),
    built_view!("assist_staff", reads::assist_staff()),
    built_view!("assist_tickets", reads::assist_tickets()),
    built_view!("assist_messages", reads::assist_messages()),
    built_view!("assist_events", reads::assist_events()),
    built_view!("assist_files", reads::assist_files()),
    built_view!("assist_report", reads::assist_report()),
];

//! Optional final step after --deletion-all, in the explicit executor installer
//! transaction. Never install the preview role or its command grants on the
//! executor. Reinstalling the preview views alone closes the execution gates.
use std::io::{self, Write};

use super::{digest::Family, preview};
use sea_query::{PostgresQueryBuilder, SelectStatement, UnionType};

mod actors {
    use crate::commands::{setting, setting_uuid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn exists(query: SelectStatement) -> Expr {
        Expr::exists(query)
    }

    pub(super) fn review() -> [SelectStatement; 2] {
        let selected = Query::select()
            .columns([("e", "id"), ("e", "target"), ("e", "kind"), ("e", "admin")])
            .from_as(("private", "deletion_execution_context"), "e")
            .and_where(Expr::col(("e", "applied")).not())
            .and_where(Expr::col(("e", "kind")).eq(setting("luminovia.review_kind")))
            .and_where(
                Expr::col(("e", "target")).eq(Func::cust("NULLIF")
                    .arg(setting("luminovia.review_id"))
                    .arg("")
                    .cast_as("uuid")),
            )
            .take();
        let room = Query::select()
            .expr_as(Expr::col(("e", "id")), "id")
            .expr_as(Expr::col(("e", "room_id")).cast_as("uuid"), "target")
            .expr_as(Expr::val("chat_room"), "kind")
            .column(("e", "admin"))
            .from_as(("private", "deletion_execution_context"), "e")
            .and_where(Expr::col(("e", "applied")))
            .and_where(Expr::col(("e", "kind")).eq("message"))
            .and_where(Expr::col(("e", "room_id")).eq(setting("luminovia.review_id")))
            .and_where(setting("luminovia.review_kind").eq("chat_room"))
            .take();
        [selected, room]
    }

    fn document_review() -> SelectStatement {
        let conflicted_paths = Query::select()
            .expr(Expr::val(1))
            .from_function(
                Func::cust("pg_catalog.jsonb_array_elements")
                    .arg(Expr::col(("other_op", "objects"))),
                "entry",
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "object_path"))
                    .eq(Expr::col("entry").binary(PgBinOper::CastJsonField, "path")),
            )
            .and_where(Expr::col(("v", "document_id")).equals(("d", "id")))
            .take();
        let operation_fence = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "other_op")
            .and_where(Expr::col(("other_op", "id")).ne(Expr::col(("op", "id"))))
            .and_where(
                Expr::col(("other_op", "kind"))
                    .eq("document")
                    .and(Expr::col(("other_op", "target_id")).equals(("d", "id")))
                    .or(Expr::col(("other_op", "status")).ne("completed").and(
                        Expr::col(("other_op", "kind"))
                            .eq("account")
                            .and(Expr::col(("other_op", "target_id")).is_in([
                                Expr::col(("d", "owner_id")),
                                Expr::col(("d", "uploaded_by")),
                            ]))
                            .or(Expr::col(("other_op", "kind"))
                                .eq("job")
                                .and(Expr::col(("other_op", "target_id")).equals(("d", "job_id"))))
                            .or(Expr::col(("other_op", "kind"))
                                .eq("chat_room")
                                .and(Expr::col(("other_op", "target_id")).equals(("d", "room_id"))))
                            .or(exists(conflicted_paths)),
                    )),
            )
            .take();
        Query::select()
            .columns([("e", "id"), ("e", "target"), ("e", "kind")])
            .from_as(("private", "deletion_execution_context"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_operations"),
                "op",
                Expr::col(("op", "actor_id"))
                    .equals(("e", "id"))
                    .and(Expr::col(("op", "kind")).equals(("e", "kind")))
                    .and(Expr::col(("op", "target_id")).equals(("e", "target")))
                    .and(
                        Expr::col(("op", "id")).eq(Func::cust("NULLIF")
                            .arg(setting("luminovia.removal_operation"))
                            .arg("")
                            .cast_as("uuid")),
                    ),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id")).equals(("e", "target")),
            )
            .and_where(Expr::col(("e", "applied")).not())
            .and_where(Expr::col(("e", "kind")).eq("document"))
            .and_where(Expr::col(("d", "deleted_at")).is_not_null())
            .and_where(Expr::col(("e", "kind")).eq(setting("luminovia.deletion_review_kind")))
            .and_where(
                Expr::col(("e", "target")).eq(setting_uuid("luminovia.deletion_review_target")),
            )
            .and_where(
                Expr::col(("op", "authority"))
                    .eq("owner")
                    .and(Expr::col(("d", "owner_id")).equals(("e", "id")))
                    .or(Expr::col(("op", "authority"))
                        .eq("admin")
                        .and(Expr::col(("e", "admin")))),
            )
            .and_where(exists(operation_fence).not())
            .take()
    }

    fn account_review() -> SelectStatement {
        Query::select()
            .columns([("e", "id"), ("e", "target"), ("e", "kind")])
            .from_as(("private", "deletion_execution_context"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "removal_operations"),
                "o",
                Expr::col(("o", "kind"))
                    .eq("account")
                    .and(Expr::col(("o", "actor_id")).equals(("e", "id")))
                    .and(Expr::col(("o", "target_id")).equals(("e", "target"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("e", "target"))
                    .and(Expr::col(("p", "active")).not()),
            )
            .and_where(Expr::col(("e", "applied")).not())
            .and_where(Expr::col(("e", "kind")).eq("account"))
            .and_where(setting("luminovia.deletion_review_kind").eq("account"))
            .and_where(
                Expr::col(("e", "target"))
                    .cast_as("text")
                    .eq(setting("luminovia.deletion_review_target")),
            )
            .and_where(
                Expr::col(("e", "target"))
                    .cast_as("text")
                    .eq(setting("luminovia.removal_account")),
            )
            .take()
    }

    pub(super) fn other(accounts: bool) -> Vec<SelectStatement> {
        let mut statements = vec![document_review()];
        if accounts {
            statements.push(account_review());
        }
        statements
    }

    #[test]
    fn document_and_account_reviews_keep_distinct_target_settings() {
        let document = document_review().to_string(sea_query::PostgresQueryBuilder);
        let account = account_review().to_string(sea_query::PostgresQueryBuilder);
        assert!(
            document.contains("jsonb_array_elements") && document.contains("document_versions")
        );
        assert!(!document.contains("'luminovia.removal_account'"));
        assert!(account.contains("'luminovia.removal_account'"));
        assert_eq!(other(false).len(), 1);
        assert_eq!(other(true).len(), 2);
    }
}
mod context {
    //! Executor role validation and the typed execution context view.
    use crate::commands::{path, setting_uuid, uid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    fn privilege(function: &'static str, role: &str, relation: &'static str) -> Expr {
        Func::cust(function)
            .arg(role.to_owned())
            .arg(relation)
            .arg("SELECT")
            .into()
    }

    pub(super) fn check(reviewer: &str, worker: &str) -> String {
        let role = one("pg_catalog", "pg_roles", "r")
            .and_where(Expr::col(("r", "rolname")).eq(worker.to_owned()))
            .and_where(Expr::col(("r", "rolcanlogin")))
            .and_where(
                Expr::col(("r", "rolsuper"))
                    .or(Expr::col(("r", "rolinherit")))
                    .or(Expr::col(("r", "rolcreaterole")))
                    .or(Expr::col(("r", "rolcreatedb")))
                    .or(Expr::col(("r", "rolreplication")))
                    .not(),
            )
            .and_where(
                Expr::exists(
                    one("pg_catalog", "pg_auth_members", "m")
                        .and_where(
                            Expr::col(("m", "member"))
                                .equals(("r", "oid"))
                                .or(Expr::col(("m", "roleid")).equals(("r", "oid"))),
                        )
                        .take(),
                )
                .not(),
            )
            .and_where(
                Func::cust("pg_catalog.has_table_privilege")
                    .arg(reviewer.to_owned())
                    .arg("private.deletion_plans")
                    .arg("INSERT")
                    .eq(false),
            )
            .and_where(
                Func::cust("pg_catalog.has_column_privilege")
                    .arg(reviewer.to_owned())
                    .arg("private.deletion_plans")
                    .arg("snapshot")
                    .arg("INSERT")
                    .into(),
            )
            .and_where(
                Func::cust("pg_catalog.has_column_privilege")
                    .arg(Expr::col(("r", "oid")))
                    .arg("private.deletion_plans")
                    .arg("snapshot")
                    .arg("INSERT")
                    .eq(false),
            )
            .and_where(privilege(
                "pg_catalog.has_table_privilege",
                reviewer,
                "private.deletion_document_target",
            ))
            .and_where(privilege(
                "pg_catalog.has_table_privilege",
                reviewer,
                "private.deletion_visible_room",
            ))
            .and_where(
                Func::cust("pg_catalog.has_table_privilege")
                    .arg(Expr::col(("r", "oid")))
                    .arg("auth.users")
                    .arg("DELETE")
                    .eq(false),
            )
            .take();
        crate::trigger_verification::role_check(worker, Expr::exists(role))
    }

    pub(super) fn statement(worker: &str, accounts: bool) -> SelectStatement {
        let permissions = one("public", "role_permissions", "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("r", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
            .and_where(Expr::col(("u", "role")).is_in(["admin", "owner"]))
            .and_where(Expr::col(("r", "permission")).eq("users.manage"))
            .take();
        let plans = one("private", "deletion_plans", "plan")
            .and_where(Expr::col(("plan", "id")).equals(("o", "plan_id")))
            .and_where(Expr::col(("plan", "actor_id")).equals(("p", "id")))
            .and_where(Expr::col(("plan", "kind")).equals(("o", "kind")))
            .and_where(Expr::col(("plan", "target_id")).equals(("o", "target_id")))
            .and_where(
                Expr::col(("plan", "snapshot"))
                    .binary(PgBinOper::GetJsonField, "scope")
                    .equals(("o", "scope")),
            )
            .and_where(
                Expr::col(("plan", "snapshot"))
                    .binary(PgBinOper::GetJsonField, "blockers")
                    .eq(Expr::val("[]").cast_as("jsonb")),
            )
            .take();
        let kinds = [
            "course_run",
            "job",
            "organisation",
            "organisation_contact",
            "course_template",
            "personal_event",
            "availability",
            "global_event",
            "topic",
            "announcement",
            "course_session",
            "wiki_page",
            "forum_thread",
            "forum_post",
            "chat_room",
            "message",
            "resource_comment",
            "course_review",
            "contract",
            "invoice",
            "building_block",
            "saved_job_view",
            "document",
            "assignment",
        ];
        Query::select()
        .columns([("p", "id"), ("o", "kind")])
        .expr_as(Expr::col(("o", "target_id")), "target")
        .column(("o", "applied"))
        .expr_as(
            Expr::col(("o", "authorization_context")).binary(PgBinOper::CastJsonField, "room_id"),
            "room_id",
        )
        .column(("o", "scope"))
        .expr_as(Expr::exists(permissions), "admin")
        .from_as(("private", "deletion_operations"), "o")
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .equals(("o", "actor_id"))
                .and(Expr::col(("p", "active"))),
        )
        .and_where(
            Expr::custom_keyword("SESSION_USER").eq(Expr::val(worker.to_owned()).cast_as("name")),
        )
        .and_where(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
        .and_where(Expr::col(("p", "id")).eq(uid()))
        .and_where(path().eq("/rpc/deletion_execution"))
        .and_where(Expr::col(("o", "id")).eq(setting_uuid("luminovia.removal_operation")))
        .and_where(
            Expr::col(("o", "kind")).is_in(kinds.into_iter().chain(accounts.then_some("account"))),
        )
        .and_where(
            Expr::col(("o", "status"))
                .is_in(["pending", "failed"])
                .and(Expr::exists(plans))
                .or(Expr::col(("o", "applied")).and(Expr::col(("o", "status")).eq("completed"))),
        )
        .and_where(Expr::exists(
            one("private", "installation_identity", "i")
                .and_where(Expr::col(("i", "singleton")))
                .and_where(Expr::col(("i", "edition")).eq("internal"))
                .take(),
        ))
        .and_where(Expr::exists(
            one("public", "user_roles", "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).is_in([
                    "admin",
                    "owner",
                    "management",
                    "lecturer",
                    "senior_lecturer",
                    "client",
                ]))
                .take(),
        ))
        .take()
    }

    #[test]
    fn account_kind_is_an_explicit_executor_supplement() {
        let standard = statement("removal_login", false).to_string(sea_query::PostgresQueryBuilder);
        let accounts = statement("removal_login", true).to_string(sea_query::PostgresQueryBuilder);
        assert!(!standard.contains("'account'"));
        assert!(accounts.contains("'account'"));
        for condition in [
            "CURRENT_USER = SESSION_USER",
            "luminovia.removal_operation",
            "blockers",
            "'completed'",
        ] {
            assert!(standard.contains(condition), "{standard}");
        }
    }
}
mod document {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn permission(name: &'static str, admin: bool) -> Expr {
        let mut roles = Query::select();
        roles
            .expr(1)
            .from_as(("public", "user_roles"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "r",
                Expr::col(("r", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("r", "permission")).eq(name));
        if admin {
            roles.and_where(Expr::col(("u", "role")).is_in(["owner", "admin"]));
        }
        Expr::exists(roles)
    }

    pub(super) fn statement() -> SelectStatement {
        let job = Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("d", "job_id")))
            .take();
        let mut query = Query::select();
        query
            .column(("d", "id"))
            .expr(false)
            .expr(false)
            .from_as(("public", "documents"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_other_actor"),
                "a",
                Expr::col(("a", "kind"))
                    .eq("document")
                    .and(Expr::col(("a", "target")).equals(("d", "id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_execution_context"),
                "e",
                Expr::col(("e", "id"))
                    .equals(("a", "id"))
                    .and(Expr::col(("e", "target")).equals(("d", "id"))),
            )
            .and_where(Expr::col(("e", "applied")).not())
            .and_where(Expr::col(("e", "kind")).eq("document"))
            .and_where(Expr::col(("e", "admin")))
            .and_where(crate::commands::distinct(
                Expr::col(("d", "owner_id")),
                Expr::col(("a", "id")),
            ))
            .and_where(Expr::col(("d", "scope")).is_in(["job_before", "job_after"]))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("d", "message_only")).not())
            .and_where(Expr::col(("d", "deleted_at")).is_not_null())
            .and_where(Expr::exists(job))
            .and_where(permission("users.manage", true))
            .and_where(permission("jobs.manage", false));
        for relation in [
            "support_attachments",
            "file_worker_website_attachments",
            "company_invoice_intakes",
            "accounting_customer_invoices",
            "accounting_customer_credit_notes",
        ] {
            query.and_where(
                Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("private", relation), "b")
                        .and_where(Expr::col(("b", "document_id")).equals(("d", "id")))
                        .take(),
                )
                .not(),
            );
        }
        query
    }

    #[test]
    fn confirmed_material_still_requires_job_access_and_all_attachment_fences() {
        let sql = statement().to_string(sea_query::PostgresQueryBuilder);
        for marker in [
            "IS DISTINCT FROM",
            "deleted_at",
            "IS NOT NULL",
            "users.manage",
            "jobs.manage",
            "accounting_customer_credit_notes",
            "file_worker_website_attachments",
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
    }
}
fn invalid() -> io::Error {
    io::Error::other("unexpected deletion projection template")
}

fn append(
    mut base: SelectStatement,
    branches: impl IntoIterator<Item = SelectStatement>,
) -> String {
    for branch in branches {
        base.union(UnionType::All, branch);
    }
    base.to_string(PostgresQueryBuilder)
}

pub(crate) fn install(
    out: &mut impl Write,
    reviewer: &str,
    worker: &str,
    accounts: bool,
) -> io::Result<()> {
    super::validate(reviewer)?;
    super::validate(worker)?;
    if reviewer == worker {
        return Err(invalid());
    }
    let review_actor = append(preview::review_actor(reviewer), actors::review());
    let other_actor = append(preview::other_actor(reviewer), actors::other(accounts));
    let document_target = append(preview::document_target(), [document::statement()]);
    let check = context::check(reviewer, worker);
    let context = context::statement(worker, accounts).to_string(PostgresQueryBuilder);

    writeln!(
        out,
        r#"
{check};
create or replace view private.deletion_execution_context with(security_barrier=true) as {context};
revoke all on private.deletion_execution_context from public,anon,authenticated,service_role,"{worker}","{reviewer}";

create or replace view private.deletion_review_actor with(security_barrier=true) as {review_actor};
create or replace view private.deletion_other_actor with(security_barrier=true) as {other_actor};
-- The manifest independently verifies both storage fences for each current
-- version against this exact operation before allowing any object removal.

create or replace view private.deletion_document_target with(security_barrier=true) as {document_target};

grant select on private.deletion_visible_room,private.deletion_block_label,
 private.deletion_document_target,private.deletion_keys_saved_job_views,
 private.deletion_keys_wiki_pages,private.deletion_keys_wiki_revisions,
 private.deletion_keys_forum_threads,private.deletion_keys_forum_posts,
 private.deletion_keys_forum_subscriptions,private.deletion_keys_forum_reports,
 private.deletion_keys_forum_post_revisions to "{worker}";
"#
    )?;
    Family::Platform.executor(out, reviewer, worker, accounts)?;
    Family::Other.executor(out, reviewer, worker, accounts)
}

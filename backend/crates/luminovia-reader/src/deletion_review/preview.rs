//! Typed projections for the isolated deletion preview and confirmation role.
use sea_query::SelectStatement;

mod account {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

    fn has_role(profile: &'static str, roles: &[&'static str]) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals((profile, "id")))
                .and_where(Expr::col(("u", "role")).is_in(roles.iter().copied()))
                .take(),
        )
    }

    pub(super) fn account_target() -> SelectStatement {
        let authority = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "user_roles"), "u")
            .join_as(
                JoinType::InnerJoin,
                ("public", "role_permissions"),
                "r",
                Expr::col(("r", "role")).equals(("u", "role")),
            )
            .and_where(Expr::col(("u", "user_id")).equals(("a", "id")))
            .and_where(Expr::col(("r", "permission")).eq("users.roles.manage"))
            .take();
        let management_limited =
            has_role("a", &["management"]).and(has_role("p", &["admin", "management"]).not());
        let lower_roles = has_role(
            "a",
            &[
                "lecturer",
                "senior_lecturer",
                "client",
                "participant",
                "guest",
            ],
        )
        .and(
            has_role(
                "p",
                &[
                    "admin",
                    "management",
                    "lecturer",
                    "senior_lecturer",
                    "client",
                    "participant",
                    "guest",
                ],
            )
            .not(),
        );
        Query::select()
            .columns([("p", "id"), ("p", "display_name")])
            .from_as(("public", "profiles"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_other_actor"),
                "a",
                Expr::col(("a", "target"))
                    .equals(("p", "id"))
                    .and(Expr::col(("p", "id")).ne(Expr::col(("a", "id")))),
            )
            .and_where(Expr::col(("a", "kind")).eq("account"))
            .and_where(Expr::exists(authority))
            .and_where(
                has_role("a", &["admin"])
                    .or(management_limited)
                    .or(lower_roles),
            )
            .take()
    }

    pub(super) fn account_audit() -> SelectStatement {
        let hash =
            Func::cust("md5").arg(Func::cust("to_jsonb").arg(Expr::col("e")).cast_as("text"));
        Query::select()
            .expr_as(hash, "review_hash")
            .from_as(("public", "audit_events"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_account_target"),
                "t",
                Expr::col(("t", "id")).equals(("e", "actor_id")),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn account_preview_preserves_actor_authority_and_audit_hash() {
            let target = account_target().to_string(PostgresQueryBuilder);
            assert!(target.contains("'users.roles.manage'"));
            assert!(target.contains("'admin'"));
            assert!(target.contains("'management'"));
            assert!(target.contains("'senior_lecturer'"));
            assert!(target.contains(r#""p"."id" <> "a"."id""#));
            let audit = account_audit().to_string(PostgresQueryBuilder);
            assert!(
                audit.contains("md5(")
                    && audit.contains("to_jsonb(\"e\")")
                    && audit.contains("AS \"review_hash\"")
            );
            assert!(audit.contains(r#""t"."id" = "e"."actor_id""#));
        }
    }
}
mod actors {
    //! Typed preview actor scopes shared by deletion review projections.
    use crate::commands::{path, setting, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(Expr::val(1))
            .from_as((schema, table), alias)
            .take()
    }

    fn internal_installation() -> Expr {
        Expr::exists(
            one("private", "installation_identity", "i")
                .and_where(Expr::col(("i", "singleton")))
                .and_where(Expr::col(("i", "edition")).eq("internal"))
                .take(),
        )
    }

    fn caller(login: &str) -> Expr {
        Expr::custom_keyword("SESSION_USER")
            .eq(Expr::val(login.to_owned()).cast_as("name"))
            .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
    }

    fn admin(id: Expr) -> Expr {
        Expr::exists(
            one("public", "user_roles", "u")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "role_permissions"),
                    "r",
                    Expr::col(("r", "role")).equals(("u", "role")),
                )
                .and_where(Expr::col(("u", "user_id")).eq(id))
                .and_where(Expr::col(("u", "role")).is_in(["admin", "owner"]))
                .and_where(Expr::col(("r", "permission")).eq("users.manage"))
                .take(),
        )
    }

    pub(super) fn review_actor(login: &str) -> SelectStatement {
        Query::select()
            .column(("p", "id"))
            .expr_as(setting_uuid("luminovia.review_id"), "target")
            .expr_as(setting("luminovia.review_kind"), "kind")
            .expr_as(admin(Expr::col(("p", "id"))), "admin")
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::col(("p", "id")).eq(uid()))
            .and_where(caller(login))
            .and_where(path().is_in(["/rpc/deletion_preview", "/rpc/deletion_confirm"]))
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
            .and_where(internal_installation())
            .take()
    }

    pub(super) fn other_actor(login: &str) -> SelectStatement {
        Query::select()
            .column(("p", "id"))
            .expr_as(setting_uuid("luminovia.deletion_review_target"), "target")
            .expr_as(setting("luminovia.deletion_review_kind"), "kind")
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "active")))
            .and_where(Expr::col(("p", "id")).eq(uid()))
            .and_where(caller(login))
            .and_where(path().is_in(["/rpc/deletion_preview", "/rpc/deletion_confirm"]))
            .and_where(internal_installation())
            .take()
    }

    #[test]
    fn actor_scopes_keep_their_distinct_role_and_pin_gates() {
        use sea_query::PostgresQueryBuilder;
        let review = review_actor("review_fixture").to_string(PostgresQueryBuilder);
        let other = other_actor("review_fixture").to_string(PostgresQueryBuilder);
        assert!(review.contains("luminovia.review_id"));
        assert!(review.contains("luminovia.review_kind"));
        assert!(review.contains("users.manage"));
        assert!(review.contains("senior_lecturer"));
        assert!(review.contains("/rpc/deletion_preview"));
        assert!(review.contains("installation_identity"));
        assert!(other.contains("luminovia.deletion_review_target"));
        assert!(other.contains("luminovia.deletion_review_kind"));
        assert!(!other.contains("users.manage"));
        assert!(other.contains("/rpc/deletion_confirm"));
    }
}
mod document {
    use crate::commands::distinct;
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

    fn no_attachments(pending_intake_only: bool) -> Expr {
        let absent = |table, pending| {
            let mut reference = Query::select();
            reference
                .expr(1)
                .from_as(("private", table), "ref")
                .and_where(Expr::col(("ref", "document_id")).equals(("d", "id")));
            if pending {
                reference.and_where(Expr::col(("ref", "status")).eq("pending"));
            }
            Expr::exists(reference).not()
        };
        absent("company_invoice_intakes", pending_intake_only)
            .and(absent("support_attachments", false))
            .and(absent("file_worker_website_attachments", false))
            .and(absent("accounting_customer_invoices", false))
            .and(absent("accounting_customer_credit_notes", false))
    }

    fn job_material_kind() -> Expr {
        let job = Query::select()
            .expr(1)
            .from_as(("public", "jobs"), "j")
            .and_where(Expr::col(("j", "id")).equals(("d", "job_id")))
            .take();
        Expr::col(("d", "scope"))
            .is_in(["job_before", "job_after"])
            .and(Expr::col(("d", "kind")).eq("material"))
            .and(Expr::col(("d", "message_only")).not())
            .and(Expr::exists(job))
            .and(permission("users.manage", true))
            .and(permission("jobs.manage", false))
            .and(no_attachments(false))
    }

    fn no_conflicting_removal() -> Expr {
        let fence = Query::select()
            .expr(1)
            .from_as(("public", "document_versions"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_storage_fences"),
                "f",
                Expr::col(("f", "path")).equals(("v", "object_path")),
            )
            .and_where(Expr::col(("v", "document_id")).equals(("d", "id")))
            .take();
        let kind = || Expr::col(("o", "kind"));
        let target = || Expr::col(("o", "target_id"));
        let related = kind()
            .eq("account")
            .and(target().is_in([
                Expr::col(("d", "owner_id")),
                Expr::col(("d", "uploaded_by")),
            ]))
            .or(kind().eq("job").and(target().equals(("d", "job_id"))))
            .or(kind()
                .eq("chat_room")
                .and(target().equals(("d", "room_id"))))
            .or(Expr::exists(fence));
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "deletion_operations"), "o")
                .and_where(
                    kind()
                        .eq("document")
                        .and(target().equals(("d", "id")))
                        .or(Expr::col(("o", "status")).ne("completed").and(related)),
                )
                .take(),
        )
        .not()
    }

    pub(super) fn document_target() -> SelectStatement {
        let owned = Expr::col(("d", "owner_id")).equals(("a", "id"));
        let retired_material = owned
            .clone()
            .and(Expr::col(("d", "uploaded_by")).equals(("a", "id")))
            .and(Expr::col(("d", "scope")).eq("personal"))
            .and(Expr::col(("d", "kind")).eq("material"))
            .and(no_attachments(true));
        let live_job_material = job_material_kind()
            .and(Expr::col(("d", "deleted_at")).is_null())
            .and(no_conflicting_removal());
        Query::select()
            .column(("d", "id"))
            .expr_as(
                distinct(Expr::col(("d", "owner_id")), Expr::col(("a", "id"))).not(),
                "owned",
            )
            .expr_as(retired_material, "retired_material")
            .from_as(("public", "documents"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_other_actor"),
                "a",
                Expr::col(("d", "id"))
                    .equals(("a", "target"))
                    .and(Expr::col(("a", "kind")).eq("document")),
            )
            .and_where(Expr::col(("d", "kind")).is_not_in([
                "organisation_contract",
                "portfolio_evidence",
                "expense_receipt",
            ]))
            .and_where(owned.or(live_job_material))
            .take()
    }

    #[test]
    fn document_preview_keeps_distinct_ownership_and_independent_reference_fences() {
        let sql = document_target().to_string(sea_query::PostgresQueryBuilder);
        for marker in [
            "IS DISTINCT FROM",
            "retired_material",
            "users.manage",
            "jobs.manage",
            "deletion_storage_fences",
            "portfolio_evidence",
            "'pending'",
        ] {
            assert!(sql.contains(marker), "{sql}");
        }
        assert_eq!(sql.matches("company_invoice_intakes").count(), 2);
    }
}
mod fence {
    use crate::commands::{path, setting_uuid, uid};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    pub(super) fn account_fence() -> SelectStatement {
        let target = Query::select()
            .column("id")
            .from(("private", "deletion_account_target"))
            .take();
        let active_plan = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_plans"), "d")
            .and_where(Expr::col(("d", "id")).eq(setting_uuid("luminovia.deletion_review_plan")))
            .and_where(Expr::col(("d", "kind")).eq("account"))
            .and_where(Expr::col(("d", "target_id")).equals(("p", "id")))
            .and_where(Expr::col(("d", "actor_id")).eq(uid()))
            .and_where(Expr::col(("d", "expires_at")).gt(Func::cust("clock_timestamp")))
            .and_where(
                Expr::col(("d", "snapshot"))
                    .binary(PgBinOper::GetJsonField, "blockers")
                    .eq(Expr::val("[]").cast_as("jsonb")),
            )
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "deletion_operations"), "o")
                        .and_where(Expr::col(("o", "plan_id")).equals(("d", "id")))
                        .take(),
                )
                .not(),
            )
            .take();
        let original_active = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "profiles"), "original")
            .and_where(Expr::col(("original", "id")).equals(("p", "id")))
            .and_where(Expr::col(("original", "active")))
            .take();

        Query::select()
            .columns([("p", "id"), ("p", "active")])
            .from_as(("public", "profiles"), "p")
            .and_where(Expr::col(("p", "id")).in_subquery(target))
            .and_where(path().eq("/rpc/deletion_confirm"))
            .and_where(Expr::exists(active_plan))
            .and_where(
                Expr::col(("p", "active"))
                    .not()
                    .or(Expr::exists(original_active)),
            )
            .take()
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sea_query::PostgresQueryBuilder;

        #[test]
        fn account_fence_requires_current_account_plan_without_operations() {
            let sql = account_fence().to_string(PostgresQueryBuilder);
            for expected in [
                r#""p"."id" IN (SELECT "id" FROM "private"."deletion_account_target")"#,
                "deletion_confirm",
                "deletion_review_plan",
                r#""d"."kind" = 'account'"#,
                r#""d"."target_id" = "p"."id""#,
                r#""d"."actor_id" = (SELECT auth.uid())"#,
                "'blockers'",
                r#"FROM "private"."deletion_operations" AS "o""#,
                r#"NOT "p"."active""#,
                r#""original"."active""#,
            ] {
                assert!(sql.contains(expected), "{expected} missing from {sql}");
            }
        }
    }
}
pub(super) fn review_actor(login: &str) -> SelectStatement {
    actors::review_actor(login)
}

pub(super) fn other_actor(login: &str) -> SelectStatement {
    actors::other_actor(login)
}

pub(super) fn document_target() -> SelectStatement {
    document::document_target()
}

pub(super) fn account_target() -> SelectStatement {
    account::account_target()
}

pub(super) fn account_audit() -> SelectStatement {
    account::account_audit()
}

pub(super) fn account_fence() -> SelectStatement {
    fence::account_fence()
}

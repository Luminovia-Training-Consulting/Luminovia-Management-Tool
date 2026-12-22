//! Recheck each operation independently of the resource list. Once
//! applied, a removed room or company course may no longer be queryable.
//! Neither selectors nor authorization context leave this view.
use crate::commands::{distinct, setting_uuid};
use sea_query::extension::postgres::PgBinOper;
use sea_query::{Expr, ExprTrait, Func, JoinType::InnerJoin, Query, SelectStatement};

use super::{any_role, exists};
fn json_text(alias: &'static str, key: &'static str) -> Expr {
    Expr::col((alias, "authorization_context")).binary(PgBinOper::CastJsonField, key)
}
pub(super) fn rows() -> SelectStatement {
    let scope_invoice = Expr::exists(
        Query::select()
            .expr(1)
            .from_function(
                Func::cust("pg_catalog.jsonb_array_elements").arg(Expr::col(("o", "scope"))),
                "e",
            )
            .and_where(
                Expr::col("e")
                    .binary(PgBinOper::CastJsonField, "table")
                    .eq("public.invoices"),
            )
            .take(),
    );
    let scope_ok = Expr::from(Func::cust("pg_catalog.jsonb_typeof").arg(Expr::col(("o", "scope"))))
        .eq("array")
        .and(Expr::not(scope_invoice));
    let company_course = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "reader_deletion_courses"), "d")
            .and_where(Expr::col(("d", "id")).eq(Expr::col(("o", "target_id"))))
            .and_where(Expr::col(("d", "kind")).eq(Expr::col(("o", "kind"))))
            .and_where(Expr::col(("d", "organisation_id")).eq(Expr::col(("o", "organisation_id"))))
            .take(),
    );
    let dashboard_company = Expr::col(("o", "organisation_id")).in_subquery(
        Query::select()
            .column("organisation_id")
            .from(("private", "dashboard_memberships"))
            .take(),
    );
    let owns_job = exists(
        ("private", "reader_job_owners"),
        "w",
        Expr::col(("w", "job_id"))
            .eq(Expr::col(("o", "target_id")))
            .and(Expr::col(("w", "organisation_id")).eq(Expr::col(("o", "organisation_id")))),
    );
    let job_exists = exists(
        ("public", "jobs"),
        "j",
        Expr::col(("j", "id")).eq(Expr::col(("o", "target_id"))),
    );
    let permission = json_text("o", "permission");
    let room_id = json_text("o", "room_id");
    let room_kind = json_text("o", "room_kind");
    let permission_ok = permission.clone().is_null().or(exists(
        ("private", "reader_grants"),
        "g",
        Expr::col(("g", "permission")).eq(permission),
    ));
    let contracts_ok = distinct(json_text("o", "read_contracts"), Expr::val("true"))
        .or(Expr::col(("a", "read_contracts")));
    let room_membership = exists(
        ("public", "chat_members"),
        "m",
        Expr::col(("m", "user_id"))
            .eq(Expr::col(("a", "id")))
            .and(Expr::col(("m", "removed_at")).is_null())
            .and(
                Expr::col(("m", "room_id"))
                    .cast_as("text")
                    .eq(room_id.clone()),
            ),
    );
    let room_id_ok = room_id.clone().is_null().or(Expr::col(("o", "kind"))
        .eq("chat_room")
        .and(Expr::col(("o", "applied")))
        .or(room_membership));
    let general_role_ok = distinct(room_kind.clone(), Expr::val("general")).or(any_role(&[
        "owner",
        "admin",
        "lecturer",
        "senior_lecturer",
    ]));
    let topic_role_ok = room_kind
        .clone()
        .is_null()
        .or(room_kind.clone().is_not_in(["topic", "lecturer_course"]))
        .or(any_role(&[
            "owner",
            "admin",
            "management",
            "lecturer",
            "senior_lecturer",
        ]));
    let chat_room_ok = room_id
        .clone()
        .eq(Expr::col(("o", "target_id")).cast_as("text"))
        .and(
            Expr::col(("o", "applied"))
                .or(json_text("o", "requires_owner")
                    .eq("false")
                    .and(Expr::col(("a", "courses"))))
                .or(exists(
                    ("public", "chat_rooms"),
                    "r",
                    Expr::col(("r", "id"))
                        .eq(Expr::col(("o", "target_id")))
                        .and(Expr::col(("r", "owner_id")).eq(Expr::col(("a", "id")))),
                )),
        );
    let message_ok = room_id.clone().is_not_null().and(
        json_text("o", "is_author").eq("true").or(exists(
            ("public", "chat_rooms"),
            "r",
            Expr::col(("r", "id"))
                .cast_as("text")
                .eq(room_id)
                .and(Expr::col(("r", "kind")).ne("dm"))
                .and(
                    Expr::col(("r", "owner_id"))
                        .eq(Expr::col(("a", "id")))
                        .or(Expr::col(("a", "moderate"))),
                ),
        )),
    );
    let scoped_kind = Expr::case(
        Expr::col(("o", "kind")).eq("organisation_contact"),
        Expr::col(("a", "companies")),
    )
    .case(
        Expr::col(("o", "kind")).is_in(["course_run", "course_template"]),
        Expr::col(("a", "courses")),
    )
    .case(
        Expr::col(("o", "kind")).eq("contract"),
        Expr::col(("a", "contracts")),
    )
    .case(
        Expr::col(("o", "kind")).is_in(["invoice", "payment"]),
        Expr::col(("a", "finance")),
    )
    .case(Expr::col(("o", "kind")).eq("chat_room"), chat_room_ok)
    .case(Expr::col(("o", "kind")).eq("message"), message_ok)
    .finally(false);
    let scoped = Expr::from(
        Func::cust("pg_catalog.jsonb_typeof").arg(Expr::col(("o", "authorization_context"))),
    )
    .eq("object")
    .and(permission_ok)
    .and(contracts_ok)
    .and(room_id_ok)
    .and(general_role_ok)
    .and(topic_role_ok)
    .and(scoped_kind);
    let company = Expr::col(("o", "kind"))
        .is_in(["job", "course_run", "course_template"])
        .and(dashboard_company)
        .and(
            Expr::col(("o", "applied"))
                .or(Expr::col(("o", "kind")).ne("job"))
                .or(Expr::not(job_exists))
                .or(owns_job),
        );
    let authority = Expr::case(
        Expr::col(("o", "actor_id")).ne(Expr::col(("a", "id"))),
        Expr::col(("o", "authority"))
            .is_in(["admin", "company"])
            .and(Expr::col(("a", "manager"))),
    )
    .case(
        Expr::col(("o", "authority")).eq("admin"),
        Expr::col(("a", "manager")).or(Expr::col(("o", "kind")).eq("account")),
    )
    .case(Expr::col(("o", "authority")).eq("owner"), true)
    .case(Expr::col(("o", "authority")).eq("company"), company)
    .case(Expr::col(("o", "authority")).eq("scoped"), scoped)
    .finally(false);
    let account_target = Expr::col(("o", "kind"))
        .ne("account")
        .or(Expr::col(("o", "authority"))
            .eq("admin")
            .and(Expr::col(("a", "roles")))
            .and(Expr::col(("o", "target_id")).ne(Expr::col(("a", "id"))))
            .and(
                Expr::col(("a", "authority_rank"))
                    .gt(Expr::col(("o", "target_rank")))
                    .or(Expr::col(("a", "authority_rank"))
                        .eq(3)
                        .and(Expr::col(("o", "target_rank")).eq(3))),
            ));
    let authority_scoped =
        Expr::col(("o", "authority"))
            .ne("company")
            .or(Expr::col(("o", "applied"))
                .or(Expr::col(("o", "kind")).is_not_in(["course_run", "course_template"]))
                .or(company_course));
    Query::select()
        .columns([
            ("o", "id"),
            ("o", "status"),
            ("o", "kind"),
            ("o", "target_id"),
            ("o", "created_at"),
        ])
        .from_as(("private", "deletion_operations"), "o")
        .join_as(
            InnerJoin,
            ("private", "deletion_index_actor"),
            "a",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "route"))
                .eq("/rpc/deletion_operations")
                .and(Expr::col(("o", "status")).ne("completed"))
                .or(Expr::col(("a", "route"))
                    .eq("/rpc/deletion_status")
                    .and(Expr::col(("o", "id")).eq(setting_uuid("luminovia.deletion_status_id")))),
        )
        .and_where(Expr::col(("o", "actor_id")).is_not_null())
        .and_where(Expr::col(("o", "target_id")).is_not_null())
        .and_where(
            Expr::col(("o", "kind"))
                .is_not_in(["job", "course_run"])
                .or(Expr::col(("a", "finance")).or(scope_ok)),
        )
        .and_where(authority_scoped)
        .and_where(account_target)
        .and_where(authority.into())
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn operation_index_keeps_authority_and_context_fences() {
        let sql = rows().to_string(PostgresQueryBuilder);
        assert!(sql.contains("authorization_context"));
        assert!(sql.contains("dashboard_memberships"));
        assert!(sql.contains("deletion_status_id"));
        assert!(sql.contains("reader_deletion_courses"));
    }
}

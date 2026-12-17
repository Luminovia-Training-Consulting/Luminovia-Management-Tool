use crate::commands::{Commands, scalar_field, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use std::io::{self, Write};

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    let decisions = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "framework_files"), "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "framework_companies"),
                "c",
                Expr::col(("c", "id")).equals(("f", "organisation_id")),
            )
            .and_where(Expr::col(("c", "reviewer")))
            .and_where(Expr::col(("f", "id")).equals(("r", "document_id")))
            .take(),
    );
    let framework_audit = Expr::col(("a", "actor_id"))
        .eq(uid())
        .and(Expr::col(("a", "action")).eq("organisation.contract_reviewed"))
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "framework_decisions"), "r")
                .and_where(Expr::col(("r", "document_id")).equals(("a", "resource_id")))
                .take(),
        ));
    c.install_built(
        "framework_",
        Expr::val(true),
        &[
            (
                "decisions",
                "document_id,approved,valid_until",
                "private.organisation_contract_reviews r",
                decisions,
                "select,insert,update(approved,valid_until)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events a",
                framework_audit,
                "insert",
            ),
        ],
    )?;
    let contract_permission = scalar_field("contract_staff", "allowed");
    let contract_versions_audit = Expr::col("actor_id")
        .eq(uid())
        .and(Expr::col("action").eq("contract.executed_version_registered"))
        .and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "contract_versions"), "v")
                .and_where(Expr::col(("v", "id")).equals(("audit_events", "resource_id")))
                .and_where(Expr::col(("v", "registered_by")).eq(uid()))
                .take(),
        ));
    let contract_notice = Expr::col("kind").eq("contract_available").and(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "contract_versions"), "v")
            .and_where(Expr::col(("v", "id")).equals(("notifications", "resource_id")))
            .and_where(Expr::col(("v", "user_id")).equals(("notifications", "user_id")))
            .and_where(Expr::col(("v", "registered_by")).eq(uid()))
            .take(),
    ));
    c.install_built(
        "contract_",
        contract_permission,
        &[
            (
                "versions",
                "id,user_id,status,effective_from,expires_at,version,title,kind,parent_contract_id,document_version_id,document_sha256,registered_by,client_id",
                "public.contracts",
                Expr::val(true),
                "select,insert(user_id,status,effective_from,expires_at,version,title,kind,parent_contract_id,document_version_id,document_sha256,registered_by,client_id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                contract_versions_audit,
                "insert",
            ),
            (
                "notice",
                "user_id,kind,resource_id,id,created_at",
                "public.notifications",
                contract_notice,
                "select(id,created_at),insert(user_id,kind,resource_id)",
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framework_and_contract_writes_keep_correlated_authority() {
        let mut output = Vec::new();
        let mut c = Commands::new(&mut output, Some("reader_fixture"));
        commands(&mut c).unwrap();
        let sql = String::from_utf8(output).unwrap();
        for fragment in [
            "organisation.contract_reviewed",
            "framework_files",
            "contract_staff",
            "contract.executed_version_registered",
            "contract_available",
            "registered_by",
            "update(approved,valid_until)",
        ] {
            assert!(sql.contains(fragment), "missing {fragment}");
        }
        assert!(sql.contains("select(id,created_at),insert(user_id,kind,resource_id)"));
    }
}

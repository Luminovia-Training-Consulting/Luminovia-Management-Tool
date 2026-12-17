//! The reviewer owns key grants and lock views. Execution only extends
//! existing digest views for a confirmed operation in the current session.
use crate::commands::uid;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Order, PostgresQueryBuilder, Query, QueryBuilder,
    SelectStatement, extension::postgres::PgBinOper,
};
use std::io::{self, Write};
#[path = "digest/inventory.rs"]
mod inventory;
#[path = "digest/relations.rs"]
mod relations;

#[derive(Clone, Copy)]
pub(super) enum Family {
    Platform,
    Other,
}

fn id() -> Expr {
    Expr::col(("t", "id"))
}
fn relation() -> Expr {
    id().cast_as("regclass")
}
fn cols() -> Expr {
    Expr::col(("p", "cols"))
}
fn source(name: &'static str) -> SelectStatement {
    Query::select().expr(1).from(("private", name)).take()
}

impl Family {
    fn name(self) -> &'static str {
        match self {
            Self::Platform => "digest",
            Self::Other => "other_digest",
        }
    }
    fn reviewed(self) -> Expr {
        let authorized = match self {
            Self::Other => Expr::exists(source("deletion_account_target"))
                .or(Expr::exists(source("deletion_document_target"))),
            Self::Platform => Expr::exists(
                source("installation_identity")
                    .and_where(Expr::col("singleton"))
                    .and_where(Expr::col("edition").eq("internal"))
                    .take(),
            )
            .and(Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("public", "profiles"), "a")
                    .and_where(Expr::col(("a", "id")).eq(uid()))
                    .and_where(Expr::col(("a", "active")))
                    .take(),
            )),
        };
        Expr::custom_keyword("SESSION_USER")
            .eq(Expr::custom_keyword("%L").cast_as("name"))
            .and(Expr::custom_keyword("CURRENT_USER").eq(Expr::custom_keyword("SESSION_USER")))
            .and(authorized)
    }
    fn executing(self, accounts: bool) -> Expr {
        let eligible = |kind, table| {
            Expr::col(("e", "kind")).eq(kind).and(Expr::exists(
                source(table)
                    .and_where(Expr::col("id").equals(("e", "target")))
                    .take(),
            ))
        };
        let gate = match self {
            Self::Platform => Expr::col(("e", "kind")).is_not_in(["document", "account"]),
            Self::Other if accounts => eligible("document", "deletion_document_target")
                .or(eligible("account", "deletion_account_target")),
            Self::Other => eligible("document", "deletion_document_target"),
        };
        let scope = Expr::col(("e", "scope")).binary(
            PgBinOper::Contains,
            Func::cust("pg_catalog.jsonb_build_array").arg(
                Func::cust("pg_catalog.jsonb_build_object")
                    .arg("table")
                    .arg(Expr::custom_keyword("%L").cast_as("text")),
            ),
        );
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "deletion_execution_context"), "e")
                .and_where(Expr::col(("e", "applied")).not())
                .and_where(gate)
                .and_where(scope)
                .take(),
        )
    }
    fn query(self, preview: bool) -> SelectStatement {
        Query::select()
            .from_as(if preview { "targets" } else { "roots" }, "t")
            .join_as(
                JoinType::InnerJoin,
                "projections",
                "p",
                Expr::col(("p", "id")).equals(("t", "id")),
            )
            .order_by(("t", "id"), Order::Asc)
            .with_cte(inventory::catalogue(self))
            .take()
    }
    fn views(self, reviewer: &str, executor: Option<(&str, bool)>) -> [Expr; 3] {
        let mut gate = self.reviewed();
        if let Some((_, accounts)) = executor {
            gate = gate.or(self.executing(accounts));
        }
        let mut condition = String::new();
        PostgresQueryBuilder.prepare_expr(&gate, &mut condition);
        let name = format!("private.deletion_{}_%s", self.name());
        let template = format!(
            "create or replace view {name} with (security_barrier=true) as select %s,pg_catalog.md5(pg_catalog.to_jsonb(row_data)::text) review_hash from %s row_data where {condition}"
        );
        let mut view = Func::cust("pg_catalog.format")
            .arg(template)
            .arg(id())
            .arg(cols())
            .arg(relation())
            .arg(reviewer);
        let login = if let Some((worker, _)) = executor {
            view = view.arg(relation().cast_as("text"));
            worker
        } else {
            reviewer
        };
        [
            view.into(),
            Func::cust("pg_catalog.format")
                .arg(format!(
                    "revoke all on {name} from public,anon,authenticated,service_role"
                ))
                .arg(id())
                .into(),
            Func::cust("pg_catalog.format")
                .arg(format!("grant select on {name} to %I"))
                .arg(id())
                .arg(login)
                .into(),
        ]
    }
    pub(super) fn preview(self, out: &mut impl Write, login: &str) -> io::Result<()> {
        let mut query = self.query(true);
        query.expr(Func::cust("pg_catalog.format").arg("grant select(%s) on %s to %I").arg(cols()).arg(relation()).arg(login))
            .expr(Func::cust("pg_catalog.format").arg("create or replace view private.deletion_lock_%s with (security_barrier=true) as select distinct 1 as guard from %s where false").arg(id()).arg(relation()))
            .expr(Func::cust("pg_catalog.format").arg("revoke all on private.deletion_lock_%s from public,anon,authenticated,service_role").arg(id()))
            .expr(Func::cust("pg_catalog.format").arg("grant update on private.deletion_lock_%s to %I").arg(id()).arg(login));
        for expr in self.views(login, None) {
            query.expr(Expr::case(inventory::root(), expr));
        }
        writeln!(out, "{}\n\\gexec", query.to_string(PostgresQueryBuilder))
    }
    pub(super) fn executor(
        self,
        out: &mut impl Write,
        reviewer: &str,
        worker: &str,
        accounts: bool,
    ) -> io::Result<()> {
        let privilege = |login: &str, table: Expr| {
            Expr::from(
                Func::cust("pg_catalog.has_table_privilege")
                    .arg(login.to_owned())
                    .arg(table)
                    .arg("SELECT"),
            )
        };
        let mut query = self.query(false);
        for expr in self.views(reviewer, Some((worker, accounts))) {
            query.expr(expr);
        }
        query
            .and_where(privilege(
                reviewer,
                Func::cust("pg_catalog.format")
                    .arg(format!("private.deletion_{}_%s", self.name()))
                    .arg(id())
                    .into(),
            ))
            .and_where(privilege(worker, id()).not());
        if matches!(self, Self::Other) && !accounts {
            query.and_where(relation().cast_as("text").is_in([
                "public.documents",
                "public.document_versions",
                "public.profile_avatars",
                "private.document_organisation",
                "private.qualification_evidence",
                "private.qualification_events",
                "private.course_submissions",
                "private.course_exam_results",
                "private.course_resources",
                "private.course_assignment_attempts",
                "private.course_assignment_reviews",
                "public.notifications",
                "private.notification_email_outbox",
                "private.customer_order_receipts",
            ]));
        }
        writeln!(out, "{}\n\\gexec", query.to_string(PostgresQueryBuilder))
    }
}

#[cfg(test)]
mod tests {
    use super::{Family, relations};
    use std::collections::BTreeSet;

    #[test]
    fn root_sets_are_unique_and_schema_qualified() {
        for names in [relations::PLATFORM, relations::OTHER] {
            assert_eq!(names.len(), names.iter().collect::<BTreeSet<_>>().len());
            assert!(
                names
                    .iter()
                    .all(|n| n.starts_with("private.") || n.starts_with("public."))
            );
        }
    }

    #[test]
    fn execution_never_copies_source_grants_or_lock_privileges() {
        for family in [Family::Platform, Family::Other] {
            let mut buffer = Vec::new();
            family.preview(&mut buffer, "review_login").unwrap();
            let preview = String::from_utf8(buffer).unwrap();
            assert!(preview.contains("grant select(%s)"));
            assert!(!preview.contains("deletion_execution_context"));
            for accounts in [true, false] {
                let mut out = Vec::new();
                family
                    .executor(&mut out, "review_login", "remove_login", accounts)
                    .unwrap();
                let sql = String::from_utf8(out).unwrap();
                assert!(!sql.contains("grant select(%s)"));
                assert!(!sql.contains("grant update"));
                for expected in [
                    "deletion_execution_context",
                    "has_table_privilege",
                    "token_hash",
                    "private_key",
                    "ciphertext",
                    "~*",
                ] {
                    assert!(sql.contains(expected), "{expected}");
                }
                assert_eq!(
                    sql.contains("audit_events_actor_id_fkey"),
                    matches!(family, Family::Other)
                );
            }
        }
    }
}

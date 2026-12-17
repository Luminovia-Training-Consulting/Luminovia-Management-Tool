//! Limited document evidence for the framework agreement workflow. The
//! separate file gateway continues to authorize all access to PDF bytes.
use super::{Projection, commands::Commands};
use sea_query::{Expr, ExprTrait, Query};
use std::io::{self, Write};

#[path = "framework/accounts.rs"]
mod accounts;
#[path = "framework/company.rs"]
mod company;
#[path = "framework/documents.rs"]
mod documents;
#[path = "framework/write.rs"]
mod write;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("framework_permissions", company::framework_permissions()),
    built_view!("framework_companies", company::framework_companies()),
    built_view!("framework_evidence", documents::framework_evidence()),
    built_view!("framework_status", company::framework_status()),
    built_view!("framework_files", company::framework_files()),
    built_view!("contract_staff", accounts::contract_staff()),
    built_view!("contract_accounts", accounts::contract_accounts()),
    built_view!("contract_candidates", documents::contract_candidates()),
];

// Both callers bind v.id to d.current_version_id. Only framework evidence
// has a separately scoped organisation in its removal target set.
fn document_guard(organisation: Option<Expr>) -> Expr {
    let targets = ["owner_id", "uploaded_by", "job_id", "room_id"]
        .map(|column| Expr::col(("d", column)))
        .into_iter()
        .chain(organisation)
        .chain(std::iter::once(Expr::col(("v", "id"))));
    let operation = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "op")
        .and_where(
            Expr::col(("op", "kind"))
                .eq("document")
                .and(Expr::col(("op", "target_id")).equals(("d", "id")))
                .or(Expr::col(("op", "status"))
                    .ne("completed")
                    .and(Expr::col(("op", "target_id")).is_in(targets))),
        )
        .take();
    let storage = Query::select()
        .expr(1)
        .from_as(("private", "deletion_storage_fences"), "fence")
        .and_where(Expr::col(("fence", "path")).equals(("v", "object_path")))
        .and_where(Expr::col(("fence", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
        .take();
    Expr::exists(operation)
        .not()
        .and(Expr::exists(storage).not())
}

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    write::commands(c)
}

#[test]
fn shared_removal_guard_keeps_path_and_only_evidence_organisation() {
    use sea_query::PostgresQueryBuilder;
    let render = |organisation| {
        Query::select()
            .expr(document_guard(organisation))
            .to_string(PostgresQueryBuilder)
    };
    let evidence = render(Some(Expr::col(("f", "organisation_id"))));
    let candidate = render(None);
    assert!(evidence.contains(r#""f"."organisation_id""#));
    assert!(!candidate.contains("organisation_id"));
    for sql in [evidence, candidate] {
        assert!(sql.contains(r#""op"."target_id" = "d"."id""#));
        assert!(sql.contains(r#""fence"."path" = "v"."object_path""#));
        assert!(sql.contains("'portal-clean', 'portal-quarantine'"));
    }
}

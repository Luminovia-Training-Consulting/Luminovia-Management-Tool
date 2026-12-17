//! SeaQuery helpers and view DDL emitters for the file worker service boundary.
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};
use std::io::{self, Write};

pub(super) fn website_attachment_queries() -> (String, String, String) {
    let registry = Query::select()
        .expr_as(
            Expr::from(
                Func::cust("pg_catalog.to_regclass").arg("private.website_enquiry_attachments"),
            )
            .is_not_null(),
            "file_worker_website_registry",
        )
        .to_string(PostgresQueryBuilder);
    let registered = Query::select()
        .column("document_id")
        .from(("private", "website_enquiry_attachments"))
        .to_string(PostgresQueryBuilder);
    let empty = Query::select()
        .expr_as(
            Expr::val(Option::<String>::None).cast_as("uuid"),
            "document_id",
        )
        .and_where(Expr::val(false))
        .to_string(PostgresQueryBuilder);
    (registry, registered, empty)
}

pub(super) fn write_website_attachments_ddl(out: &mut impl Write) -> io::Result<()> {
    let (registry, registered, empty) = website_attachment_queries();
    // Conditional psql `\gset`/`\if` view DDL cannot be expressed via sea-query.
    writeln!(
        out,
        r#"{registry} \gset
\if :file_worker_website_registry
create or replace view private.file_worker_website_attachments with (security_barrier=true) as
{registered};
\else
create or replace view private.file_worker_website_attachments with (security_barrier=true) as
{empty};
\endif
revoke all on private.file_worker_website_attachments from public,anon,authenticated,service_role;"#
    )
}

pub(super) fn write_read_view(
    out: &mut impl Write,
    full_name: &str,
    query: SelectStatement,
    multiline: bool,
) -> io::Result<()> {
    let rendered = query.to_string(PostgresQueryBuilder);
    // Security-barrier view DDL and REVOKE/GRANT cannot be expressed via sea-query.
    if multiline {
        writeln!(
            out,
            "create or replace view private.{full_name} with (security_barrier=true) as
        {rendered};
        revoke all on private.{full_name} from public,anon,authenticated,service_role;
        grant select on private.{full_name} to service_role;"
        )
    } else {
        writeln!(
            out,
            "create or replace view private.{full_name} with (security_barrier=true) as {rendered};
        revoke all on private.{full_name} from public,anon,authenticated,service_role;
        grant select on private.{full_name} to service_role;"
        )
    }
}

pub(super) fn write_scoped_mutation_view(
    out: &mut impl Write,
    name: &str,
    mut query: SelectStatement,
    grants: &str,
) -> io::Result<()> {
    let installed = Query::select()
        .expr(1)
        .from(("private", "file_worker_installation"))
        .take();
    let query = query
        .and_where(Expr::exists(installed))
        .to_string(PostgresQueryBuilder);
    // View DDL, WITH LOCAL CHECK OPTION, and REVOKE/GRANT cannot be expressed via sea-query.
    writeln!(
        out,
        "create or replace view private.file_worker_{name} with (security_barrier=true) as
        {query} with local check option;
        revoke all on private.file_worker_{name} from public,anon,authenticated,service_role;
        grant {grants} on private.file_worker_{name} to service_role;"
    )
}

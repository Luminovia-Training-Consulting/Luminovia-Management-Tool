//! Minimal private registries for the course document isolation fixture.
use sea_query::{ColumnDef, ForeignKey, Func, Index, PostgresQueryBuilder, Table};

fn document_registry(table: &'static str) -> String {
    Table::create()
        .table(("private", table))
        .col(ColumnDef::new("document_id").uuid().primary_key())
        .foreign_key(
            ForeignKey::create()
                .from_col("document_id")
                .to(("public", "documents"), "id"),
        )
        .to_string(PostgresQueryBuilder)
}

fn schema() -> Vec<String> {
    vec![
        document_registry("support_attachments"),
        document_registry("accounting_customer_invoices"),
        Table::create()
            .table(("private", "website_enquiries"))
            .col(ColumnDef::new("id").uuid().primary_key())
            .col(ColumnDef::new("version").integer().not_null().default(1))
            .col(
                ColumnDef::new("updated_at")
                    .timestamp_with_time_zone()
                    .default(Func::cust("clock_timestamp")),
            )
            .to_string(PostgresQueryBuilder),
        Table::create()
            .table(("private", "website_enquiry_events"))
            .col(ColumnDef::new("enquiry_id").uuid())
            .col(ColumnDef::new("actor_id").uuid())
            .col(ColumnDef::new("action").text())
            .col(ColumnDef::new("reason").text())
            .to_string(PostgresQueryBuilder),
        Table::create()
            .table(("private", "website_enquiry_attachments"))
            .col(
                ColumnDef::new("id")
                    .uuid()
                    .primary_key()
                    .default(Func::cust("gen_random_uuid")),
            )
            .col(ColumnDef::new("enquiry_id").uuid().not_null())
            .col(ColumnDef::new("document_id").uuid().not_null().unique_key())
            .col(ColumnDef::new("version_id").uuid().not_null().unique_key())
            .col(ColumnDef::new("label").text())
            .col(ColumnDef::new("attached_by").uuid())
            .col(
                ColumnDef::new("attached_at")
                    .timestamp_with_time_zone()
                    .default(Func::cust("clock_timestamp")),
            )
            .foreign_key(
                ForeignKey::create()
                    .from_col("enquiry_id")
                    .to(("private", "website_enquiries"), "id"),
            )
            .foreign_key(
                ForeignKey::create()
                    .from_col("document_id")
                    .to(("public", "documents"), "id"),
            )
            .foreign_key(
                ForeignKey::create()
                    .from_col("version_id")
                    .to(("public", "document_versions"), "id"),
            )
            .to_string(PostgresQueryBuilder),
        Table::create()
            .table(("private", "website_enquiry_attachment_requests"))
            .col(ColumnDef::new("actor_id").uuid())
            .col(ColumnDef::new("request_id").uuid())
            .col(ColumnDef::new("signature").json_binary())
            .col(ColumnDef::new("attachment_id").uuid())
            .primary_key(Index::create().col("actor_id").col("request_id"))
            .to_string(PostgresQueryBuilder),
    ]
}

// SeaQuery has no privilege DDL. Keep the fixture ACL fixed, with no external inputs.
pub(super) fn install() -> String {
    let mut statements = schema();
    statements.push(
        concat!(
            "REVOKE ALL ON private.support_attachments,private.accounting_customer_invoices,",
            "private.website_enquiries,private.website_enquiry_events,",
            "private.website_enquiry_attachments,private.website_enquiry_attachment_requests ",
            "FROM PUBLIC,anon,authenticated,service_role"
        )
        .to_owned(),
    );
    format!("{};", statements.join(";\n"))
}

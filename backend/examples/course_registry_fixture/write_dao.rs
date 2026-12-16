//! Mutations for a newly authorised enquiry attachment. The runner owns
//! the transaction and holds the enquiry and document locks until commit.
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use serde_json::json;

pub(super) struct Write<'a> {
    pub(super) actor: &'a str,
    pub(super) enquiry: &'a str,
    pub(super) document: &'a str,
    pub(super) version: &'a str,
    pub(super) request: &'a str,
    pub(super) label: &'a str,
    pub(super) signature: &'a str,
    pub(super) attachment: &'a str,
    pub(super) next: i32,
}

fn uuid(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("uuid")
}

impl Write<'_> {
    pub(super) fn statements(&self) -> Vec<super::Statement> {
        let label = Expr::val(self.label.trim_matches(' ').to_owned());
        let details = json!({"attachment_id": self.attachment});
        vec![
            Query::insert()
                .into_table(("private", "website_enquiry_attachments"))
                .columns([
                    "id",
                    "enquiry_id",
                    "document_id",
                    "version_id",
                    "label",
                    "attached_by",
                ])
                .values_panic([
                    uuid(self.attachment),
                    uuid(self.enquiry),
                    uuid(self.document),
                    uuid(self.version),
                    label.clone(),
                    uuid(self.actor),
                ])
                .build(PostgresQueryBuilder),
            Query::update()
                .table(("private", "website_enquiries"))
                .value("version", self.next)
                .value("updated_at", Func::cust("pg_catalog.clock_timestamp"))
                .and_where(Expr::col("id").eq(uuid(self.enquiry)))
                .build(PostgresQueryBuilder),
            Query::insert()
                .into_table(("private", "website_enquiry_attachment_requests"))
                .columns(["actor_id", "request_id", "signature", "attachment_id"])
                .values_panic([
                    uuid(self.actor),
                    uuid(self.request),
                    Expr::val(self.signature.to_owned()).cast_as("jsonb"),
                    uuid(self.attachment),
                ])
                .build(PostgresQueryBuilder),
            Query::insert()
                .into_table(("private", "website_enquiry_events"))
                .columns(["enquiry_id", "actor_id", "action", "reason"])
                .values_panic([
                    uuid(self.enquiry),
                    uuid(self.actor),
                    Expr::val("document_attached"),
                    label,
                ])
                .build(PostgresQueryBuilder),
            Query::insert()
                .into_table(("public", "audit_events"))
                .columns(["actor_id", "action", "resource_id", "details"])
                .values_panic([
                    uuid(self.actor),
                    Expr::val("enquiry.document_attached"),
                    uuid(self.enquiry),
                    Expr::val(details.to_string()).cast_as("jsonb"),
                ])
                .build(PostgresQueryBuilder),
        ]
    }
}

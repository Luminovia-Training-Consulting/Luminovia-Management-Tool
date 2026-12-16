//! Check the effects of a retry against the disposable private registry.
use super::{Result, Session, Statement};
use luminovia_backend::identifiers::canonical_uuid;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query, extension::postgres::PgExpr};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    container: String,
    database: String,
    actor: String,
    enquiry: String,
    document: String,
    version: String,
    request: String,
    attachment: String,
    label: String,
}

fn uuid(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("uuid")
}

impl Receipt {
    fn version(&self) -> Statement {
        Query::select()
            .column("version")
            .from(("private", "website_enquiries"))
            .and_where(Expr::col("id").eq(uuid(&self.enquiry)))
            .build(PostgresQueryBuilder)
    }

    fn attachments(&self) -> Statement {
        Query::select()
            .column("id")
            .from(("private", "website_enquiry_attachments"))
            .and_where(Expr::col("id").eq(uuid(&self.attachment)))
            .and_where(Expr::col("enquiry_id").eq(uuid(&self.enquiry)))
            .and_where(Expr::col("document_id").eq(uuid(&self.document)))
            .and_where(Expr::col("version_id").eq(uuid(&self.version)))
            .and_where(Expr::col("attached_by").eq(uuid(&self.actor)))
            .and_where(Expr::col("label").eq(self.label.clone()))
            .build(PostgresQueryBuilder)
    }

    fn requests(&self) -> Statement {
        Query::select()
            .column("request_id")
            .from(("private", "website_enquiry_attachment_requests"))
            .and_where(Expr::col("actor_id").eq(uuid(&self.actor)))
            .and_where(Expr::col("request_id").eq(uuid(&self.request)))
            .and_where(Expr::col("attachment_id").eq(uuid(&self.attachment)))
            .build(PostgresQueryBuilder)
    }

    fn events(&self) -> Statement {
        Query::select()
            .column("enquiry_id")
            .from(("private", "website_enquiry_events"))
            .and_where(Expr::col("enquiry_id").eq(uuid(&self.enquiry)))
            .and_where(Expr::col("actor_id").eq(uuid(&self.actor)))
            .and_where(Expr::col("action").eq("document_attached"))
            .and_where(Expr::col("reason").eq(self.label.clone()))
            .build(PostgresQueryBuilder)
    }

    fn audits(&self) -> Statement {
        Query::select()
            .column("resource_id")
            .from(("public", "audit_events"))
            .and_where(Expr::col("actor_id").eq(uuid(&self.actor)))
            .and_where(Expr::col("resource_id").eq(uuid(&self.enquiry)))
            .and_where(Expr::col("action").eq("enquiry.document_attached"))
            .and_where(
                Expr::col("details")
                    .cast_json_field(Expr::val("attachment_id").cast_as("text"))
                    .eq(self.attachment.clone()),
            )
            .build(PostgresQueryBuilder)
    }

    pub(super) fn check(self) -> Result<String> {
        if ![
            &self.actor,
            &self.enquiry,
            &self.document,
            &self.version,
            &self.request,
            &self.attachment,
        ]
        .iter()
        .all(|id| canonical_uuid(id))
            || !(1..=200).contains(&self.label.chars().count())
        {
            return Err("22023");
        }
        let mut db = Session::begin(&self.container, &self.database)?;
        let version = db
            .one(self.version())?
            .parse::<i32>()
            .map_err(|_| "XX000")?;
        let receipt = json!({
            "version": version,
            "attachments": db.run(self.attachments())?.len(),
            "requests": db.run(self.requests())?.len(),
            "events": db.run(self.events())?.len(),
            "audits": db.run(self.audits())?.len(),
        });
        db.commit()?;
        Ok(receipt.to_string())
    }
}

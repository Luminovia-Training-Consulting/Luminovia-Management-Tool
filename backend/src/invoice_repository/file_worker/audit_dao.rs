use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{Error, PgConnection, postgres::PgQueryResult};
pub(super) enum Download {
    Source(String),
    Admin,
    Document,
}
impl Download {
    fn query(self, actor: &str, resource: &str) -> sea_query::InsertStatement {
        let (view, action, details) = match self {
            Self::Source(source) => (
                "file_worker_source_audit",
                "job.source_downloaded",
                Some(serde_json::json!({"source_id":source}).to_string()),
            ),
            Self::Admin => ("file_worker_admin_audit", "document.file_downloaded", None),
            Self::Document => ("file_worker_file_audit", "document.downloaded", None),
        };
        let mut fields = vec!["actor_id", "action", "resource_id"];
        let mut values = vec![uuid(actor), Expr::val(action), uuid(resource)];
        if let Some(details) = details {
            fields.push("details");
            values.push(Expr::val(details).cast_as("text").cast_as("jsonb"));
        }
        Query::insert()
            .into_table(("private", view))
            .columns(fields)
            .values_panic(values)
            .take()
    }
    pub(super) async fn log(
        self,
        db: &mut PgConnection,
        actor: &str,
        resource: &str,
    ) -> Result<PgQueryResult, Error> {
        let (sql, args) = statement(&self.query(actor, resource));
        sqlx::query_with(sql, args).execute(db).await
    }
}
#[test]
fn only_source_downloads_include_source_details() {
    for (kind, source) in [
        (Download::Source("secret".into()), true),
        (Download::Admin, false),
        (Download::Document, false),
    ] {
        let sql = statement(&kind.query("private-actor", "private-document"))
            .0
            .0;
        assert_eq!(sql.contains("details"), source);
        assert!(!sql.contains("secret") && !sql.contains("private-actor"));
    }
}

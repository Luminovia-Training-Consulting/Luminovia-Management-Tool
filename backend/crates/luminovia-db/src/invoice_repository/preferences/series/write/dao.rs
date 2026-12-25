use super::super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn resolve_case(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("claim_id"), "claim_id")
            .column("status")
            .column("reason")
            .from(("private", "case_resolve"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
use sqlx::postgres::PgRow;
#[derive(Clone, Copy)]
pub(super) enum Approval {
    Exception,
    Entry,
}
impl Approval {
    fn table(self) -> &'static str {
        match self {
            Self::Exception => "series_write_exception",
            Self::Entry => "series_write_entry",
        }
    }
    pub(super) async fn prior(self, db: &mut PgConnection, key: &str) -> Result<Option<PgRow>> {
        let mut q = Query::select();
        q.expr(text("id"))
            .expr(text("contract_id"))
            .expr(text("due_on"))
            .from(("private", self.table()));
        match self {
            Self::Exception => {
                q.expr(text("request_id"))
                    .expr(text("amount"))
                    .expr_as(
                        Expr::col("approved_by").eq(crate::invoice_repository::builder::auth_uid()),
                        "mine",
                    )
                    .column("approval_note")
                    .and_where(Expr::col("claim_id").eq(uuid(key)))
                    .and_where(Expr::col("revoked_at").is_null());
            }
            Self::Entry => {
                q.expr(text("claim_id"))
                    .expr(text("gross_amount"))
                    .columns(["kind", "note"])
                    .and_where(
                        Expr::col("approved_by").eq(crate::invoice_repository::builder::auth_uid()),
                    )
                    .and_where(Expr::col("client_id").eq(uuid(key)));
            }
        }
        let (s, a) = statement(&q);
        Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
    }
    pub(super) async fn lock(self, db: &mut PgConnection, id: &str) -> Result<Option<PgRow>> {
        let mut q = Query::select();
        if matches!(self, Self::Exception) {
            q.expr(text("request_id"));
        }
        let (s, a) = statement(
            q.expr(text("claim_id"))
                .expr_as(Expr::col("revoked_at").is_not_null(), "done")
                .expr_as(
                    Expr::col("revoked_by").eq(crate::invoice_repository::builder::auth_uid()),
                    "mine",
                )
                .column("revocation_note")
                .from(("private", self.table()))
                .and_where(Expr::col("id").eq(uuid(id)))
                .lock_exclusive(),
        );
        Ok(sqlx::query_with(s, a).fetch_optional(db).await?)
    }
    pub(super) async fn revoke(
        self,
        db: &mut PgConnection,
        id: &str,
        at: String,
        note: &str,
    ) -> Result<bool> {
        let (s, a) = statement(
            Query::update()
                .table(("private", self.table()))
                .value(
                    "revoked_at",
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                )
                .value("revoked_by", crate::invoice_repository::builder::auth_uid())
                .value("revocation_note", note.to_owned())
                .and_where(Expr::col("id").eq(uuid(id)))
                .and_where(Expr::col("revoked_at").is_null()),
        );
        Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
    }
}
pub(super) struct Terms<'a> {
    pub claim: &'a str,
    pub contract: &'a str,
    pub version: i32,
    pub basis: String,
    pub amount: String,
    pub currency: &'a str,
    pub due: &'a str,
    pub note: &'a str,
}
impl Terms<'_> {
    pub(super) async fn exception(self, db: &mut PgConnection, request: &str) -> Result<String> {
        let (s, a) = statement(
            Query::insert()
                .into_table(("private", Approval::Exception.table()))
                .columns([
                    "request_id",
                    "claim_id",
                    "contract_id",
                    "contract_version",
                    "basis",
                    "amount",
                    "currency",
                    "due_on",
                    "approved_by",
                    "approval_note",
                ])
                .values_panic([
                    uuid(request),
                    uuid(self.claim),
                    uuid(self.contract),
                    Expr::val(self.version),
                    cast(self.basis, "jsonb"),
                    cast(self.amount, "numeric"),
                    Expr::val(self.currency),
                    cast(self.due, "date"),
                    crate::invoice_repository::builder::auth_uid(),
                    Expr::val(self.note),
                ])
                .returning(Query::returning().expr(text("id"))),
        );
        Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
    }
    pub(super) async fn entry(
        self,
        db: &mut PgConnection,
        kind: &str,
        credit: String,
        ids: &[String],
        client: &str,
    ) -> Result<String> {
        let (s, a) = statement(
            Query::insert()
                .into_table(("private", Approval::Entry.table()))
                .columns([
                    "claim_id",
                    "contract_id",
                    "contract_version",
                    "kind",
                    "currency",
                    "gross_amount",
                    "credit_amount",
                    "credited_payment_ids",
                    "due_on",
                    "basis",
                    "note",
                    "approved_by",
                    "client_id",
                ])
                .values_panic([
                    uuid(self.claim),
                    uuid(self.contract),
                    Expr::val(self.version),
                    Expr::val(kind),
                    Expr::val(self.currency),
                    cast(self.amount, "numeric"),
                    cast(credit, "numeric"),
                    Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                    cast(self.due, "date"),
                    cast(self.basis, "jsonb"),
                    Expr::val(self.note),
                    crate::invoice_repository::builder::auth_uid(),
                    uuid(client),
                ])
                .returning(Query::returning().expr(text("id"))),
        );
        Ok(sqlx::query_scalar_with(s, a).fetch_one(db).await?)
    }
}
fn cast(value: impl Into<String>, ty: &'static str) -> Expr {
    Expr::val(value.into()).cast_as("text").cast_as(ty)
}
pub(super) async fn pending(db: &mut PgConnection, claim: &str) -> Result<bool> {
    let (s, a) = statement(
        Query::select()
            .column("id")
            .from(("private", "case_requests"))
            .and_where(Expr::col("claim_id").eq(uuid(claim)))
            .and_where(Expr::col("status").eq("pending"))
            .limit(1),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) async fn reopen(db: &mut PgConnection, request: &str) -> Result<bool> {
    let mut q = Query::update();
    q.table(("private", "case_resolve"))
        .value("status", "pending")
        .and_where(Expr::col("id").eq(uuid(request)));
    for field in ["resolved_by", "resolved_at", "resolution_note"] {
        q.value(field, Expr::Constant(Option::<String>::None.into()));
    }
    let (s, a) = statement(&q);
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected() == 1)
}

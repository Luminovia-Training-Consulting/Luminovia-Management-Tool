//! Permission-scoped database operations for expense commands.
use super::{PgConnection, PgRow, Result, Value};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};

fn cast(value: impl Into<sea_query::Value>, ty: &'static str) -> Expr {
    Expr::val(value).cast_as("text").cast_as(ty)
}

pub(super) async fn own_for_update(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["revision", "state"])
            .expr(text("claim_id"))
            .expr(text("session_id"))
            .expr(text("session_starts_at"))
            .from(("private", "expense_write_own"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn claim_lock(db: &mut PgConnection, id: &str, correction: bool) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "expense_write_claims"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(
                Expr::col("status")
                    .eq(Expr::Constant("confirmed".into()))
                    .or(Expr::val(correction)),
            )
            .lock_shared(),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn slot_start(
    db: &mut PgConnection,
    slot: &str,
    claim: &str,
) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .from(("private", "expense_write_slots"))
            .and_where(Expr::col("id").eq(uuid(slot)))
            .and_where(Expr::col("claim_id").eq(uuid(claim)))
            .lock_shared(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn reservation(
    db: &mut PgConnection,
    receipt: &str,
) -> Result<Option<Option<String>>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("expense_id"))
            .from(("private", "expense_write_reservations"))
            .and_where(Expr::col("version_id").eq(uuid(receipt)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) struct Submit<'a> {
    pub(super) slot: Option<String>,
    pub(super) starts: Option<String>,
    pub(super) category: &'a str,
    pub(super) spent: &'a str,
    pub(super) note: &'a str,
    pub(super) currency: &'a str,
    pub(super) amount: String,
    pub(super) receipt: &'a str,
}
impl Submit<'_> {
    fn fields(self) -> [Expr; 8] {
        [
            cast(self.slot, "uuid"),
            cast(self.starts, "timestamptz"),
            Expr::val(self.category.to_owned()),
            cast(self.spent.to_owned(), "date"),
            Expr::val(self.note.to_owned()),
            Expr::val(self.currency.to_owned()),
            cast(self.amount, "numeric"),
            uuid(self.receipt),
        ]
    }
}
const FIELDS: [&str; 8] = [
    "session_id",
    "session_starts_at",
    "category",
    "spent_on",
    "description",
    "currency",
    "requested_amount",
    "receipt_version_id",
];

pub(super) async fn update_submission(
    db: &mut PgConnection,
    key: &str,
    s: Submit<'_>,
    revision: i32,
    prior: i32,
    now: String,
) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "expense_write_own"))
            .values(FIELDS.into_iter().zip(s.fields()))
            .value("state", Expr::Constant("submitted".into()))
            .value("review_note", Expr::Constant("".into()))
            .value("revision", revision)
            .value("updated_at", cast(now, "timestamptz"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("revision").eq(prior))
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn insert_submission(
    db: &mut PgConnection,
    claim: &str,
    s: Submit<'_>,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "expense_write_own"))
            .columns(
                FIELDS
                    .into_iter()
                    .chain(["claim_id", "lecturer_id", "state", "revision"]),
            )
            .values_panic(s.fields().into_iter().chain([
                uuid(claim),
                crate::invoice_repository::builder::auth_uid(),
                Expr::Constant("submitted".into()),
                Expr::val(1_i32),
            ]))
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn bind_receipt(db: &mut PgConnection, key: &str, receipt: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "expense_write_reservations"))
            .value("expense_id", uuid(key))
            .and_where(Expr::col("version_id").eq(uuid(receipt))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn staff_for_update(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["revision", "state"])
            .expr(text("claim_id"))
            .expr(text("requested_amount"))
            .expr(text("spent_on"))
            .expr(text("approved_amount"))
            .column("review_note")
            .expr(text("invoice_id"))
            .expr(text("paid_on"))
            .column("payment_reference")
            .from(("private", "expense_write_staff"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn validate_invoice(
    db: &mut PgConnection,
    bill: &str,
    claim: &str,
    expense: &str,
) -> Result<bool> {
    let visible = Query::select()
        .column("id")
        .from(("private", "expense_invoices"))
        .and_where(Expr::col("expense_id").eq(uuid(expense)))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .column(("i", "id"))
            .from_as(("private", "expense_write_invoices"), "i")
            .join_as(
                sea_query::JoinType::InnerJoin,
                ("private", "expense_write_items"),
                "x",
                Expr::col(("x", "invoice_id")).equals(("i", "id")),
            )
            .and_where(Expr::col(("i", "id")).eq(uuid(bill)))
            .and_where(Expr::col(("x", "claim_id")).eq(uuid(claim)))
            .and_where(Expr::col(("i", "id")).in_subquery(visible))
            .lock_with_tables(LockType::Share, ["i", "x"]),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) struct Review<'a> {
    pub(super) revision: i32,
    pub(super) next: &'a str,
    pub(super) approved: Option<String>,
    pub(super) note: &'a str,
    pub(super) invoice: Option<String>,
    pub(super) paid: Option<&'a str>,
    pub(super) reference: Option<&'a str>,
    pub(super) prior: i32,
    pub(super) now: String,
}

pub(super) async fn review(db: &mut PgConnection, id: &str, r: Review<'_>) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "expense_write_staff"))
            .value("revision", r.revision)
            .value("state", r.next.to_owned())
            .value("approved_amount", cast(r.approved, "numeric"))
            .value("review_note", r.note.to_owned())
            .value("invoice_id", cast(r.invoice, "uuid"))
            .value("paid_on", cast(r.paid.map(str::to_owned), "date"))
            .value("payment_reference", r.reference.map(str::to_owned))
            .value("updated_at", cast(r.now, "timestamptz"))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("revision").eq(r.prior)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn command(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("command"))
            .expr(text("result"))
            .from(("private", "expense_write_commands"))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn save_command(
    db: &mut PgConnection,
    request: &str,
    key: &str,
    revision: i32,
    command: &Value,
    result: &Value,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "expense_write_commands"))
            .columns([
                "actor_id",
                "request_id",
                "expense_id",
                "revision",
                "command",
                "result",
            ])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                uuid(request),
                uuid(key),
                Expr::val(revision),
                cast(command.to_string(), "jsonb"),
                cast(result.to_string(), "jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

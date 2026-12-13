//! Optional SQLx read adapter. The caller authenticates the user first.
//! No API request parameter may supply the actor or the connection settings.
mod commission;
mod forecast;
mod staff;
mod summary;
pub use commission::CommissionRequest;
pub use staff::StaffRequest;
mod earnings;
pub use earnings::EarningsRequest;
mod records;
pub use records::{PaymentRequest, RecordRequest};

use crate::{
    identifiers::{UserId, parse_uuid_bytes},
    invoice_ledger::Payment,
    invoice_overview::invoice_cents,
    invoice_snapshot::{decode_invoice, encode},
};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::time::Duration;

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Assurance {
    Aal1,
    Aal2,
}

/// Only the trusted session adapter and isolated comparison fixture construct this.
pub struct InvoiceSession {
    pub actor: UserId,
    pub session_id: String,
    pub assurance: Assurance,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    BadRequest,
    Denied,
    Unavailable,
    TooLarge,
    Invalid,
}
impl From<sqlx::Error> for ReadError {
    fn from(error: sqlx::Error) -> Self {
        if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("42501") {
            Self::Denied
        } else {
            Self::Unavailable
        }
    }
}
#[derive(Clone)]
pub struct InvoiceRepository(PgPool);

const MAX_INVOICES: usize = 10000;
const MAX_PAYMENTS: usize = 50000;
type Fact = (String, String, String, String, Vec<String>, String);

// Keep the SQL limited to session setup, authorization and row selection.
const READER_ROLE: &str = "
    select not (r.rolsuper or r.rolinherit or r.rolcreatedb or r.rolcreaterole
                or r.rolreplication or r.rolbypassrls)
       and current_user = session_user
       and r.rolname not in ('authenticated', 'service_role', 'authenticator', 'anon')
       and pg_has_role(r.oid, 'authenticated', 'SET')
       and not exists (
           select 1 from pg_catalog.pg_auth_members m
           where m.member = r.oid and (m.roleid <> 'authenticated'::regrole
                or m.admin_option or m.inherit_option)
       )
    from pg_catalog.pg_roles r where r.rolname = session_user";

const REQUEST: &str = "
    select set_config('request.jwt.claims', $1, true),
           set_config('request.path', $2, true),
           set_config('request.method', 'POST', true)";

const ACCESS: &str = "
    select current_user = 'authenticated' and auth.uid() = $1::uuid
       and row_security_active('public.invoices'::regclass)
       and row_security_active('public.payment_records'::regclass)
       and private.actor_active() and (not $2 or private.has_permission('finance.manage'))";

const INVOICES: &str = "
    select id::text, issued_on::text, currency, status::text, labels, total_amount::text
    from public.invoices where ($1::uuid is null or user_id = $1::uuid) limit $2";

const PAYMENTS: &str = "
    select p.invoice_id::text, p.amount::text
    from public.payment_records p join public.invoices i on i.id = p.invoice_id
    where p.voided_at is null and ($1::uuid is null or i.user_id = $1::uuid) limit $2";

impl InvoiceRepository {
    /// Use a dedicated NOINHERIT login whose only membership is authenticated.
    /// Reject privileged or unrelated roles on every new physical connection.
    pub async fn connect(options: PgConnectOptions, connections: u32) -> Result<Self, ReadError> {
        if !(1..=4).contains(&connections) {
            return Err(ReadError::Invalid);
        }
        let pool = PgPoolOptions::new()
            .max_connections(connections)
            .acquire_timeout(Duration::from_secs(2))
            .after_connect(|conn, _| {
                Box::pin(async move {
                    let safe: bool = sqlx::query_scalar(READER_ROLE).fetch_one(conn).await?;
                    if !safe {
                        return Err(sqlx::Error::Protocol("invalid finance reader".into()));
                    }
                    Ok(())
                })
            })
            .connect_with(options)
            .await?;
        Ok(Self(pool))
    }

    async fn scoped(
        &self,
        session: &InvoiceSession,
        all: bool,
        path: &'static str,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ReadError> {
        parse_uuid_bytes(&session.session_id).map_err(|_| ReadError::Denied)?;
        let mut tx = self.0.begin().await?;
        sqlx::query("set transaction isolation level repeatable read, read only")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local role authenticated")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local statement_timeout = '3000ms'")
            .execute(&mut *tx)
            .await?;
        sqlx::query("set local datestyle = 'ISO, YMD'")
            .execute(&mut *tx)
            .await?;
        let id = session.actor.to_string();
        let claims = serde_json::json!({"sub":id,"role":"authenticated","aal":session.assurance,"session_id":session.session_id}).to_string();
        sqlx::query(REQUEST)
            .bind(claims)
            .bind(path)
            .execute(&mut *tx)
            .await?;
        sqlx::query("select public.require_portal_access()")
            .execute(&mut *tx)
            .await?;
        let allowed: Option<bool> = sqlx::query_scalar(ACCESS)
            .bind(&id)
            .bind(all)
            .fetch_one(&mut *tx)
            .await?;
        if allowed != Some(true) {
            return Err(ReadError::Denied);
        }
        Ok(tx)
    }

    pub async fn overview(&self, session: InvoiceSession, all: bool) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(&session, all, "/rpc/invoice_history_overview")
            .await?;
        let owner = (!all).then(|| session.actor.to_string());
        let invoices: Vec<Fact> = sqlx::query_as(INVOICES)
            .bind(&owner)
            .bind(MAX_INVOICES as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
        if invoices.len() > MAX_INVOICES {
            return Err(ReadError::TooLarge);
        }
        let payments: Vec<(String, String)> = sqlx::query_as(PAYMENTS)
            .bind(owner)
            .bind(MAX_PAYMENTS as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
        if payments.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || project(&invoices, &payments))
            .await
            .map_err(|_| ReadError::Unavailable)?
            .ok_or(ReadError::Invalid)
    }
    pub async fn close(&self) {
        self.0.close().await;
    }
}

fn project(rows: &[Fact], receipts: &[(String, String)]) -> Option<Vec<u8>> {
    let labels: Vec<Vec<_>> = rows
        .iter()
        .map(|r| r.4.iter().map(String::as_str).collect())
        .collect();
    let invoices = rows
        .iter()
        .zip(&labels)
        .map(|(r, l)| decode_invoice(&r.0, &r.1, &r.2, &r.3, l, &r.5))
        .collect::<Option<Vec<_>>>()?;
    let payments = receipts
        .iter()
        .map(|(id, value)| {
            Some(Payment {
                invoice_id: u128::from_be_bytes(parse_uuid_bytes(id).ok()?),
                amount_cents: invoice_cents(value)?,
                voided: false,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    encode(&invoices, &payments)
}

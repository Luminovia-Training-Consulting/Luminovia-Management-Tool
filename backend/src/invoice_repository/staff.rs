//! Internal lecturer reports. All reads use one MFA and edition-checked snapshot.
mod report;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    period::{bounded, date, midnight, stamp},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::json;
use sqlx::{Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    p_search: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Period {
    p_lecturer_id: String,
    p_from: String,
    p_until: String,
    p_after_at: Option<String>,
    p_after_claim_id: Option<String>,
}
type Cursor = (Timestamp, String);
enum Request {
    Accounts(String),
    Details {
        lecturer: String,
        from: Date,
        through: Date,
        assignments: bool,
        cursor: Option<Cursor>,
    },
}
pub struct StaffRequest(Request);
impl StaffRequest {
    pub fn parse(body: &[u8], accounts: bool, assignments: bool) -> Option<Self> {
        if accounts {
            let s = super::arguments::<Search>(body)?
                .p_search
                .unwrap_or_default();
            let term = s.trim_matches(' ').to_lowercase();
            return (term.chars().count() <= 100).then_some(Self(Request::Accounts(term)));
        }
        let p = super::arguments::<Period>(body)?;
        parse_uuid_bytes(&p.p_lecturer_id).ok()?;
        let from = date(&p.p_from)?;
        let through = date(&p.p_until)?;
        if through < from || from.duration_until(through).as_secs() > 730 * 86400 {
            return None;
        }
        let cursor = match (p.p_after_at, p.p_after_claim_id) {
            (None, None) => None,
            (Some(at), Some(id)) if assignments => {
                parse_uuid_bytes(&id).ok()?;
                Some((at.parse().ok()?, id.to_ascii_lowercase()))
            }
            _ => return None,
        };
        Some(Self(Request::Details {
            lecturer: p.p_lecturer_id.to_ascii_lowercase(),
            from,
            through,
            assignments,
            cursor,
        }))
    }
}
const SESSIONS: &str = "select claim_id::text,starts_at::text,ends_at::text from private.staff_finance_sessions
 where lecturer_id=$1::text::uuid and starts_at<$3::text::timestamptz and ends_at>$2::text::timestamptz limit $4";
const CLAIMS: &str = "select c.claim_id::text,c.job_id::text,c.company_internal,c.currency,c.total_amount::text,
 c.revised_total,c.starts_at::text,c.gross_total_amount::text,c.internal_amount::text,c.title,c.visible,
 c.ledger_currency,c.platform_total_amount::text,c.revised_platform::text,last_slot.ends_at::text
 from private.staff_finance_claims c
 cross join lateral (select s.ends_at from private.staff_finance_sessions s
 where s.claim_id=c.claim_id order by s.ends_at desc limit 1) last_slot
 where c.claim_id=any($1::text[]::uuid[]) and c.lecturer_id=$2::text::uuid limit $3";
// Internal revenue belongs to the earliest confirmed claim across the whole
// job, including claims outside the report dates and by other lecturers.
pub(super) type Anchors = std::collections::HashMap<String, (Timestamp, String)>;
/// A known internal job amount is booked once, on its first active claim.
/// Other claims have zero additional revenue, not an unknown price: their
/// full fees must still reduce margin, even across a reporting boundary.
pub(super) fn internal_revenue(first: Option<bool>, amount: Option<&str>) -> Option<&str> {
    let first = first?;
    amount.map(|raw| if first { raw } else { "0" })
}

pub(super) async fn anchors<'a>(
    db: &mut sqlx::PgConnection,
    claims: impl IntoIterator<Item = &'a PgRow>,
    limit: i64,
) -> Result<Anchors, ReadError> {
    let mut jobs = std::collections::BTreeSet::new();
    for row in claims {
        if row.try_get::<bool, _>("company_internal")? {
            jobs.insert(row.try_get::<&str, _>("job_id")?);
        }
    }
    let mut first = Anchors::new();
    if jobs.is_empty() {
        return Ok(first);
    }
    let mut rows = sqlx::query(
        "select job_id::text,starts_at::text,claim_id::text from private.forecast_claim_inputs
         where company_internal and job_id=any($1::text[]::uuid[]) limit $2",
    )
    .bind(jobs.into_iter().collect::<Vec<_>>())
    .bind(limit)
    .fetch(db);
    let mut count = 0usize;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        count += 1;
        if count > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let job: String = row.try_get("job_id")?;
        let start: String = row.try_get("starts_at")?;
        let claim: String = row.try_get("claim_id")?;
        let candidate = (stamp(&start)?, claim);
        match first.entry(job) {
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(candidate);
            }
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                if candidate < *entry.get() {
                    entry.insert(candidate);
                }
            }
        }
    }
    Ok(first)
}
const INVOICES: &str =
    "select id::text,issued_on::text,currency,total_amount::text from private.book_invoices
 where user_id=$1::text::uuid and issued_on between $2::text::date and $3::text::date
 and status in ('submitted','approved','paid') limit $4";
const PAYMENTS: &str = "select i.id::text,p.paid_at::text,p.currency,p.amount::text from private.book_receipts p
 join private.book_invoices i on i.id=p.invoice_id and i.currency=p.currency
 where i.user_id=$1::text::uuid and p.voided_at is null and p.paid_at<=$2::text::timestamptz
 and (i.id=any($3::text[]::uuid[]) or (p.paid_at>=$4::text::timestamptz and p.paid_at<$5::text::timestamptz)) limit $6";
const REPAYMENTS: &str = "select received_on::text,currency,amount::text from private.staff_finance_repayments
 where lecturer_id=$1::text::uuid and received_on between $2::text::date and $3::text::date limit $4";

type Entry = (String, String, String, String);
#[derive(Default)]
struct Bills {
    invoices: Vec<Entry>,
    payments: Vec<Entry>,
    repayments: Vec<(String, String, String)>,
}
struct Snapshot {
    from: Date,
    through: Date,
    zone: TimeZone,
    zone_name: String,
    begin: Timestamp,
    end: Timestamp,
    now: Timestamp,
    lecturer: String,
    name: String,
    gross: bool,
    assignments: bool,
    cursor: Option<Cursor>,
    schedule: report::Schedule,
    claims: Vec<PgRow>,
    anchors: Anchors,
    bills: Bills,
}
impl InvoiceRepository {
    pub async fn staff(
        &self,
        session: InvoiceSession,
        request: StaffRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let path = match &request.0 {
            Request::Accounts(_) => "/rpc/staff_lecturer_finance_accounts",
            Request::Details {
                assignments: true, ..
            } => "/rpc/staff_lecturer_finance_assignments",
            _ => "/rpc/staff_lecturer_finance_report",
        };
        let mut tx = self.scoped(&session, true, path).await?;
        let (zone_name, gross): (String, bool) = sqlx::query_as(
            "select time_zone,exists(select from private.reader_grants where permission='finance.gross.read') from private.staff_finance_reader",
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ReadError::Denied)?;
        let limit = MAX_PAYMENTS as i64 + 1;
        let (lecturer, from, through, assignments, cursor) = match request.0 {
            Request::Accounts(term) => {
                let names: Vec<(String, String)> = bounded(
                    sqlx::query_as(
                        "select id::text,display_name from private.staff_finance_subjects limit $1",
                    )
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
                )?;
                tx.commit().await?;
                return tokio::task::spawn_blocking(move || {
                    let mut names: Vec<_> = names
                        .into_iter()
                        .map(|(id, name)| (name.to_lowercase(), name, id))
                        .filter(|(lower, _, _)| lower.contains(&term))
                        .collect();
                    names.sort_unstable();
                    let output: Vec<_> = names
                        .into_iter()
                        .take(50)
                        .map(|(_, name, id)| json!({"id":id,"display_name":name}))
                        .collect();
                    serde_json::to_vec(&output).map_err(|_| ReadError::Invalid)
                })
                .await
                .map_err(|_| ReadError::Unavailable)?;
            }
            Request::Details {
                lecturer,
                from,
                through,
                assignments,
                cursor,
            } => (lecturer, from, through, assignments, cursor),
        };
        let name = sqlx::query_scalar(
            "select display_name from private.staff_finance_subjects where id=$1::text::uuid",
        )
        .bind(&lecturer)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ReadError::BadRequest)?;
        let zone = TimeZone::get(&zone_name).map_err(|_| ReadError::Invalid)?;
        let begin = midnight(from, &zone)?;
        let end = midnight(through.tomorrow().map_err(|_| ReadError::Invalid)?, &zone)?;
        if cursor
            .as_ref()
            .is_some_and(|(t, _)| *t < begin || *t >= end)
        {
            return Err(ReadError::BadRequest);
        }
        let now = Timestamp::now();
        let sessions: Vec<(String, String, String)> = bounded(
            sqlx::query_as(SESSIONS)
                .bind(&lecturer)
                .bind(begin.to_string())
                .bind(end.to_string())
                .bind(limit)
                .fetch_all(&mut *tx)
                .await?,
        )?;
        let after = cursor.clone();
        let schedule = tokio::task::spawn_blocking(move || {
            report::Schedule::select(sessions, begin, end, assignments, after)
        })
        .await
        .map_err(|_| ReadError::Unavailable)??;
        let ids = schedule.ids();
        let expected = ids.len();
        let claims = if ids.is_empty() {
            vec![]
        } else {
            bounded(
                sqlx::query(CLAIMS)
                    .bind(ids)
                    .bind(&lecturer)
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?
        };
        if claims.len() != expected {
            return Err(ReadError::Invalid);
        }
        let anchors = if gross {
            anchors(&mut tx, &claims, limit).await?
        } else {
            Anchors::new()
        };
        let mut bills = Bills::default();
        if !assignments {
            bills.invoices = bounded(
                sqlx::query_as(INVOICES)
                    .bind(&lecturer)
                    .bind(from.to_string())
                    .bind(through.to_string())
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?;
            let invoice_ids: Vec<_> = bills.invoices.iter().map(|(id, ..)| id.clone()).collect();
            bills.payments = bounded(
                sqlx::query_as(PAYMENTS)
                    .bind(&lecturer)
                    .bind(now.to_string())
                    .bind(invoice_ids)
                    .bind(begin.to_string())
                    .bind(end.to_string())
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?;
            bills.repayments = bounded(
                sqlx::query_as(REPAYMENTS)
                    .bind(&lecturer)
                    .bind(from.to_string())
                    .bind(through.to_string())
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?;
        }
        tx.commit().await?;
        let data = Snapshot {
            from,
            through,
            zone,
            zone_name,
            begin,
            end,
            now,
            lecturer,
            name,
            gross,
            assignments,
            cursor,
            schedule,
            claims,
            anchors,
            bills,
        };
        tokio::task::spawn_blocking(move || report::render(data))
            .await
            .map_err(|_| ReadError::Unavailable)?
    }
}

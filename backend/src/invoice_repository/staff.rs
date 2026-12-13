//! Internal lecturer reports. All reads use one MFA and edition-checked snapshot.
mod report;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes, records::instant,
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
fn date(s: &str) -> Option<Date> {
    let d = s.parse::<Date>().ok()?;
    (s == d.to_string() && ("1900-01-01"..="2200-01-01").contains(&s)).then_some(d)
}
impl StaffRequest {
    pub fn parse(body: &[u8], accounts: bool, assignments: bool) -> Option<Self> {
        if body.iter().copied().find(|c| !c.is_ascii_whitespace()) != Some(b'{') {
            return None;
        }
        if accounts {
            let s = serde_json::from_slice::<Search>(body)
                .ok()?
                .p_search
                .unwrap_or_default();
            let term = s.trim_matches(' ').to_lowercase();
            return (term.chars().count() <= 100).then_some(Self(Request::Accounts(term)));
        }
        let p = serde_json::from_slice::<Period>(body).ok()?;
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
const FIRST: &str = "select f.job_id::text,f.claim_id::text from private.forecast_claim_inputs f
 where f.job_id=any($1::text[]::uuid[]) order by f.starts_at,f.claim_id limit $2";
const INVOICES: &str =
    "select id::text,issued_on::text,currency,total_amount::text from public.invoices
 where user_id=$1::text::uuid and issued_on between $2::text::date and $3::text::date
 and status in ('submitted','approved','paid') limit $4";
const PAYMENTS: &str = "select i.id::text,p.paid_at::text,p.currency,p.amount::text from public.payment_records p
 join public.invoices i on i.id=p.invoice_id and i.currency=p.currency
 where i.user_id=$1::text::uuid and p.voided_at is null and p.paid_at<=$2::text::timestamptz
 and (i.id=any($3::text[]::uuid[]) or (p.paid_at>=$4::text::timestamptz and p.paid_at<$5::text::timestamptz)) limit $6";
const REPAYMENTS: &str = "select received_on::text,currency,amount::text from private.staff_finance_repayments
 where lecturer_id=$1::text::uuid and received_on between $2::text::date and $3::text::date limit $4";

fn bounded<T>(v: Vec<T>) -> Result<Vec<T>, ReadError> {
    if v.len() > MAX_PAYMENTS {
        Err(ReadError::TooLarge)
    } else {
        Ok(v)
    }
}
fn stamp(value: &str) -> Result<Timestamp, ReadError> {
    instant(value)?.parse().map_err(|_| ReadError::Invalid)
}
fn midnight(d: Date, zone: &TimeZone) -> Result<Timestamp, ReadError> {
    zone.to_ambiguous_timestamp(d.at(0, 0, 0, 0))
        .later()
        .map_err(|_| ReadError::Invalid)
}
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
    anchors: Vec<(String, String)>,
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
            "select time_zone,private.has_permission('finance.gross.read') from private.staff_finance_reader",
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
        let claims = bounded(
            sqlx::query(CLAIMS)
                .bind(ids)
                .bind(&lecturer)
                .bind(limit)
                .fetch_all(&mut *tx)
                .await?,
        )?;
        if claims.len() != expected {
            return Err(ReadError::Invalid);
        }
        let mut jobs = vec![];
        for row in &claims {
            if gross && row.try_get::<bool, _>("company_internal")? {
                jobs.push(row.try_get::<String, _>("job_id")?);
            }
        }
        let anchors = if jobs.is_empty() {
            vec![]
        } else {
            bounded(
                sqlx::query_as(FIRST)
                    .bind(jobs)
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?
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

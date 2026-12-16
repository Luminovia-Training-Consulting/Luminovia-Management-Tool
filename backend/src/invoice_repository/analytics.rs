//! All analytics windows are half-open in the selected scope's time zone.
mod project;
mod wire_read_dao;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    period::{bounded, bounded_rows, date, midnight, stamp},
    vacancies,
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::json;
use sqlx::{Row, postgres::PgRow};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Scope {
    Personal,
    Company,
    Staff,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    p_scope: Scope,
    p_from: String,
    p_until: String,
    p_organisation_id: Option<String>,
}
struct Period {
    scope: Scope,
    from: Date,
    until: Date,
    org: Option<String>,
}
pub struct AnalyticsRequest(Option<Period>);
impl AnalyticsRequest {
    pub fn parse(body: &[u8], access: bool) -> Option<Self> {
        if access {
            return super::no_arguments(body).map(|_| Self(None));
        }
        let args: Args = super::arguments(body)?;
        let from = date(&args.p_from)?;
        let until = date(&args.p_until)?;
        if until <= from || from.duration_until(until).as_secs() > 731 * 86400 {
            return None;
        }
        if let Some(id) = &args.p_organisation_id {
            parse_uuid_bytes(id).ok()?;
            if args.p_scope == Scope::Personal {
                return None;
            }
        }
        Some(Self(Some(Period {
            scope: args.p_scope,
            from,
            until,
            org: args.p_organisation_id.map(|x| x.to_ascii_lowercase()),
        })))
    }
}
struct Context {
    scope: Scope,
    name: String,
    zone: TimeZone,
    begin: Timestamp,
    end: Timestamp,
    now: Timestamp,
    from: Date,
    until: Date,
    jobs: bool,
    net: bool,
    gross: bool,
    lecturer_cash: bool,
}
impl Context {
    fn margin(&self) -> bool {
        self.scope == Scope::Staff && self.net && self.gross
    }
}
#[derive(Default)]
struct Facts {
    claims: Vec<(Timestamp, PgRow)>,
    anchors: super::revenue::Anchors,
    jobs: Vec<vacancies::Offer>,
}
// The session scan already sees every start inside the report window.
// Ask only whether a prior authorized slot exists, never load old schedules.
pub(super) const VERSIONS: &str = "select id::text,version from private.analytics_revisions
 where id=any($1::text[]::uuid[]) and ($2::text::uuid is null or lecturer_id=$2::text::uuid)
 and ($3::text::uuid is null or organisation_id=$3::text::uuid) limit 50001";
pub(super) const CLAIMS:&str="select c.id::text,c.job_id::text,c.currency,c.company_internal,c.total_amount::text,
 c.revised_total,c.gross_total_amount::text,c.internal_amount::text,c.internal_fee::text,
 exists(select from private.analytics_sessions s where s.id=c.id and s.starts_at<$4::text::timestamptz) as earlier
 from private.analytics_terms c
 join unnest($1::text[]::uuid[],$5::integer[]) picked(claim_key,revision_number)
 on c.id=picked.claim_key and c.version is not distinct from picked.revision_number
 where ($2::text::uuid is null or c.lecturer_id=$2::text::uuid)
 and ($3::text::uuid is null or c.organisation_id=$3::text::uuid) limit $6";
pub(super) const JOBS: &str = "select id::text as job_id,capacity::bigint,claim_deadline::text from private.analytics_jobs_v2
 where id in(select job_id from private.analytics_job_times where starts_at >= $1::text::timestamptz and starts_at < $2::text::timestamptz)
 and ($3::text::uuid is null or organisation_id=$3::text::uuid)";
impl InvoiceRepository {
    pub async fn analytics(
        &self,
        session: InvoiceSession,
        request: AnalyticsRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self
            .scoped(
                &session,
                false,
                if request.0.is_none() {
                    "/rpc/analytics_access"
                } else {
                    "/rpc/analytics_report"
                },
            )
            .await?;
        let limit = MAX_PAYMENTS as i64 + 1;
        let requested_org = request.0.as_ref().and_then(|period| period.org.as_deref());
        let actor: Option<(String, bool, bool, bool, bool, Option<String>)> = sqlx::query_as(
            "select time_zone,personal,jobs,finance,gross,
             (select time_zone from private.analytics_organisations where membership=$1::text::uuid)
             from private.analytics_actor",
        )
        .bind(requested_org)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((mut name, personal, jobs, finance, gross, organisation_zone)) = actor else {
            if request.0.is_some() {
                return Err(ReadError::Denied);
            }
            return Ok(
                br#"{"personal":false,"staff":false,"time_zone":null,"organisations":[]}"#.to_vec(),
            );
        };
        let Some(period) = request.0 else {
            let rows: Vec<(String, String, String, Option<String>)> =
                bounded(wire_read_dao::organisations(&mut tx, limit).await?)?;
            tx.commit().await?;
            let organisations: Vec<_> = rows.into_iter().map(|(id,name,zone,member)| {
                json!({"id":id,"name":name,"time_zone":zone,"company":member.is_some()})
            }).collect();
            return serde_json::to_vec(&json!({"personal":personal,"staff":jobs||finance,"time_zone":name,"organisations":organisations})).map_err(|_|ReadError::Invalid);
        };
        let Period {
            scope,
            from,
            until,
            org,
        } = period;
        match scope {
            Scope::Personal if !personal => return Err(ReadError::Denied),
            Scope::Staff if !jobs && !finance => return Err(ReadError::Denied),
            Scope::Company => {
                name = organisation_zone.ok_or(ReadError::Denied)?;
            }
            _ => {}
        }
        let zone = TimeZone::get(&name).map_err(|_| ReadError::Invalid)?;
        let begin = midnight(from, &zone)?;
        let end = midnight(until, &zone)?;
        let now = Timestamp::now();
        let net = scope == Scope::Personal || scope == Scope::Staff && finance;
        let ctx = Context {
            scope,
            name,
            zone,
            begin,
            end,
            now,
            from,
            until,
            jobs: scope == Scope::Staff && jobs,
            net,
            gross: scope == Scope::Company || scope == Scope::Staff && gross,
            lecturer_cash: net && org.is_none(),
        };
        let owner = (scope == Scope::Personal).then(|| session.actor.to_string());
        let mut facts = Facts::default();
        let start = begin.to_string();
        let stop = end.to_string();
        let mut calendar = project::Calendar::new(&ctx)?;
        let mut starts = HashMap::<String, Timestamp>::new();
        wire_read_dao::rows(
            &mut tx,
            wire_read_dao::sessions(&start, &stop, owner.as_deref(), org.as_deref(), limit),
            |row| {
                let key: &str = row.try_get("id")?;
                let at = stamp(row.try_get("starts_at")?)?;
                if let Some(first) = starts.get_mut(key) {
                    *first = (*first).min(at);
                } else {
                    starts.insert(key.to_owned(), at);
                }
                calendar.session(&ctx, at, stamp(row.try_get("ends_at")?)?)
            },
        )
        .await?;
        // Straddling slots already prove this claim belongs to an earlier period.
        starts.retain(|_, first| *first >= begin && *first < end);
        if !starts.is_empty() {
            let ids = starts.keys().map(String::as_str).collect::<Vec<_>>();
            let revisions = super::amendments::reduce(
                &mut tx,
                sqlx::query(VERSIONS).bind(&ids).bind(&owner).bind(&org),
                ids.len(),
            )
            .await?;
            let (keys, numbers): (Vec<_>, Vec<_>) = revisions.into_iter().unzip();
            let query = sqlx::query(CLAIMS)
                .bind(keys)
                .bind(&owner)
                .bind(&org)
                .bind(&start)
                .bind(numbers);
            bounded_rows(&mut tx, query, |row| {
                let key: &str = row.try_get("id")?;
                let first = starts.remove(key).ok_or(ReadError::Invalid)?;
                if !row.try_get::<bool, _>("earlier")? {
                    facts.claims.push((first, row));
                }
                Ok(())
            })
            .await?;
            if !starts.is_empty() {
                return Err(ReadError::Invalid);
            }
            if ctx.margin() {
                facts.anchors =
                    super::revenue::Anchors::load(&mut tx, facts.claims.iter().map(|(_, row)| row))
                        .await?;
            }
        }
        if ctx.jobs && now < end {
            facts.jobs = vacancies::available(
                &mut tx,
                sqlx::query(JOBS)
                    .bind(begin.max(now).to_string())
                    .bind(&stop)
                    .bind(&org),
                vacancies::Scope::Analytics(now),
                begin,
                end,
            )
            .await?;
        }
        if begin <= now {
            if ctx.lecturer_cash {
                wire_read_dao::rows(
                    &mut tx,
                    wire_read_dao::cash(
                        wire_read_dao::Cash::Payments,
                        &start,
                        &stop,
                        owner.as_deref(),
                        limit,
                    ),
                    |row| calendar.cash(&ctx, &row, project::Movement::Payment),
                )
                .await?;
                wire_read_dao::rows(
                    &mut tx,
                    wire_read_dao::cash(
                        wire_read_dao::Cash::Repayments,
                        &from.to_string(),
                        &until.to_string(),
                        owner.as_deref(),
                        limit,
                    ),
                    |row| calendar.cash(&ctx, &row, project::Movement::Repayment),
                )
                .await?;
            }
            if ctx.gross {
                wire_read_dao::rows(
                    &mut tx,
                    wire_read_dao::cash(
                        wire_read_dao::Cash::Receipts,
                        &start,
                        &stop,
                        org.as_deref(),
                        limit,
                    ),
                    |row| calendar.cash(&ctx, &row, project::Movement::Receipt),
                )
                .await?;
                wire_read_dao::rows(
                    &mut tx,
                    wire_read_dao::cash(
                        wire_read_dao::Cash::Refunds,
                        &start,
                        &stop,
                        org.as_deref(),
                        limit,
                    ),
                    |row| calendar.cash(&ctx, &row, project::Movement::Refund),
                )
                .await?;
            }
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || project::render(ctx, facts, calendar))
            .await
            .map_err(|_| ReadError::Unavailable)?
    }
}

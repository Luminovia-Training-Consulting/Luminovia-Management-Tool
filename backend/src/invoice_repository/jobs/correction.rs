//! Both reads and edits resolve the same effective assignment and disclosure
//! policy. Do not copy the job's placeholder zero into a private price.
use super::{
    super::{
        period::{bounded, stamp},
        pricing::money,
        records::cents,
    },
    *,
};
use jiff::Timestamp;
use sqlx::postgres::PgRow;
const DAILY: &str = "platform_share_per_teaching_day";
fn text<'a>(r: &'a PgRow, field: &str) -> Result<&'a str> {
    Ok(r.try_get(field)?)
}
fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get(key)?)
}
fn cash(r: &PgRow, key: &str) -> Result<Value> {
    r.try_get::<Option<&str>, _>(key)?
        .map(|s| money(cents(s)?.into()))
        .transpose()
        .map(Option::unwrap_or_default)
}
struct Snapshot {
    job: PgRow,
    claims: Vec<PgRow>,
    sessions: Vec<PgRow>,
    topics: Vec<String>,
}
impl Snapshot {
    async fn load(db: &mut PgConnection, key: &str) -> Result<Self> {
        sqlx::query("select set_config('luminovia.edit_job',$1,true)")
            .bind(key)
            .execute(&mut *db)
            .await?;
        let job=sqlx::query("select id::text,course_run_id::text,status,title,description,time_zone,delivery_type,location,lifecycle_version,terms_version,terms,requires_contract,claim_deadline::text,capacity::int,company_internal,owned,
 amount::text,total_amount::text,currency,rate_unit,gross,finance,management,price_own,commissioned,gross_amount::text,gross_total_amount::text,platform_percent_override::text,platform_share_per_teaching_day::text,structured,sibling,history
 from private.correction_source").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let claims=sqlx::query("select id::text,lecturer_id::text,own,amount::text,total_amount::text,terms,rate_unit,currency,contract_id::text,ledger,gross_amount::text,gross_total_amount::text,organisation_id::text,accepted::text,version,first_start::text,invoiced,under_review,billed,reserved from private.correction_assignments c order by c.id limit 2").fetch_all(&mut *db).await?;
        let sessions=bounded(sqlx::query("select id::text,starts_at::text,ends_at::text,course_session_id::text from private.correction_sessions s order by s.starts_at,s.id limit 50001").fetch_all(&mut *db).await?)?;
        let topics=bounded(sqlx::query_scalar("select topic_id::text from private.correction_topics order by topic_id limit 50001").fetch_all(db).await?)?;
        Ok(Self {
            job,
            claims,
            sessions,
            topics,
        })
    }
    fn scoped(&self) -> Result<bool> {
        let j = &self.job;
        let [c] = self.claims.as_slice() else {
            return Ok(false);
        };
        Ok(flag(j, "management")?
            && flag(j, "finance")?
            && flag(c, "ledger")?
            && !flag(c, "own")?
            && text(j, "status")? != "archived"
            && j.try_get::<i32, _>("capacity")? == 1
            && !flag(j, "company_internal")?
            && !flag(j, "sibling")?
            && c.try_get::<Option<&str>, _>("first_start")?
                .map(stamp)
                .transpose()?
                .is_some_and(|t| t > Timestamp::now())
            && !flag(c, "invoiced")?
            && !flag(c, "under_review")?
            && !flag(c, "billed")?
            && !flag(c, "reserved")?)
    }
    fn daily(&self) -> Result<bool> {
        let j = &self.job;
        Ok(!flag(j, "company_internal")?
            && flag(j, "commissioned")?
            && (flag(j, "gross")?
                || flag(j, "price_own")?
                    && flag(j, "owned")?
                    && (j
                        .try_get::<Option<&str>, _>("platform_percent_override")?
                        .is_some()
                        || j.try_get::<Option<&str>, _>(DAILY)?.is_some())))
    }
    fn view(&self) -> Result<Value> {
        let j = &self.job;
        let claim = self.claims.first();
        let gross = flag(j, "gross")?;
        let cap = !gross && self.scoped()?;
        let internal = flag(j, "company_internal")?;
        let commission = flag(j, "commissioned")?;
        let history = flag(j, "history")?;
        let net = if let Some(c) = claim {
            if flag(c, "ledger")? {
                gross || cap
            } else {
                flag(j, "finance")?
            }
        } else {
            flag(j, "finance")?
        };
        let mut sessions = Vec::new();
        for r in &self.sessions {
            sessions.push(json!({"starts_at":instant(text(r,"starts_at")?)?,"ends_at":instant(text(r,"ends_at")?)?}));
        }
        let mut fields = json!({"sessions":sessions,"topic_ids":self.topics,"requires_contract":flag(j,"requires_contract")?,
 "claim_deadline":j.try_get::<Option<&str>,_>("claim_deadline")?.map(instant).transpose()?,
 "amount":null,"total_amount":null,"gross_amount":null,"gross_total_amount":null});
        for key in [
            "title",
            "description",
            "location",
            "time_zone",
            "delivery_type",
            "status",
            "terms",
            "currency",
            "rate_unit",
        ] {
            fields[key] = json!(text(j, key)?)
        }
        if net && let Some(c) = claim {
            let current = c
                .try_get::<Option<&str>, _>("accepted")?
                .map(serde_json::from_str::<Value>)
                .transpose()
                .map_err(|_| INVALID)?;
            for field in ["rate_unit", "terms", "amount", "total_amount"] {
                fields[field] = if let Some(v) = &current {
                    v[field].clone()
                } else if matches!(field, "amount" | "total_amount") {
                    cash(c, field)?
                } else {
                    json!(text(c, field)?)
                };
            }
        } else if net && !commission && !internal {
            fields["amount"] = cash(j, "amount")?;
            fields["total_amount"] = cash(j, "total_amount")?;
        }
        let source = claim.unwrap_or(j);
        if gross {
            fields["gross_amount"] = cash(source, "gross_amount")?;
            fields["gross_total_amount"] = cash(source, "gross_total_amount")?;
        }
        if matches!(text(j, "status")?, "draft" | "published") && !history && self.daily()? {
            fields[DAILY] = cash(j, DAILY)?;
        }
        let limit = if cap {
            json!({"amount":cash(source,"gross_amount")?,"total_amount":cash(source,"gross_total_amount")?,"currency":text(j,"currency")?})
        } else {
            Value::Null
        };
        Ok(
            json!({"job_id":text(j,"id")?,"version":j.try_get::<i32,_>("lifecycle_version")?,
 "assignment_id":claim.map(|c|text(c,"id")).transpose()?,"can_edit_compensation":net&&!internal&&(claim.is_some()||!commission&&!history),
 "compensation_cap":limit,"can_edit_gross":gross&&commission&&!history,"fields":fields}),
        )
    }
}
pub(super) async fn read(db: &mut PgConnection, p: Job) -> Result<Value> {
    Snapshot::load(db, &id(&p.p_job_id)?).await?.view()
}

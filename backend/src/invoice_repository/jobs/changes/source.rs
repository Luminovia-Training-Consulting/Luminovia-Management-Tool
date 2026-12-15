use super::*;
use crate::invoice_repository::records::cents;
pub(super) struct Actor {
    pub id: String,
    pub manager: bool,
    pub gross: bool,
    pub finance: bool,
    pub correction: bool,
    pub reviewer: bool,
    pub management: bool,
}
impl Actor {
    pub async fn load(db: &mut PgConnection) -> Result<Self> {
        let r=sqlx::query("select id::text,manager,gross,finance,owner,correction,exists(select from private.reader_roles where role='management') management from private.change_actor").fetch_optional(db).await?.ok_or(DENIED)?;
        let manager = flag(&r, "manager")?;
        let correction = manager && flag(&r, "correction")?;
        Ok(Self {
            id: text(&r, "id")?.to_owned(),
            manager,
            gross: flag(&r, "gross")?,
            finance: flag(&r, "finance")?,
            correction,
            reviewer: correction || manager && flag(&r, "owner")?,
            management: flag(&r, "management")?,
        })
    }
}
pub(super) struct Source {
    pub row: PgRow,
    pub snapshot: Value,
    pub staff: bool,
    pub commissioned: bool,
    pub disclosed: bool,
    pub protected: BTreeSet<String>,
    pub eligible: bool,
    pub clean: bool,
    pub free: bool,
}
fn amount(row: &PgRow, key: &str) -> Result<Value> {
    amounts::cash(cents(text(row, key)?)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
impl Source {
    fn from_row(row: PgRow) -> Result<Self> {
        let accepted = optional(&row, "accepted")?.map(parse).transpose()?;
        let linked = optional(&row, "course_run_id")?.is_some();
        let mut snapshot = json!({"cancel":false,"sessions":[],"session_evidence":[],"offer_sessions":[],
 "course_run_id":optional(&row,"course_run_id")?,"claim_id":text(&row,"id")?,
 "scope":text(&row,"description")?,"job_version":row.try_get::<i32,_>("lifecycle_version")?,
 "amendment_version":row.try_get::<Option<i32>,_>("version")?.unwrap_or_default(),
 "readiness":if linked{json!({"version":row.try_get::<Option<i32>,_>("readiness_version")?.unwrap_or_default(),"meeting_url":optional(&row,"meeting_url")?.unwrap_or_default()})}else{Value::Null}});
        for k in [
            "job_id",
            "lecturer_id",
            "title",
            "time_zone",
            "delivery_type",
            "location",
            "currency",
            "claim_status",
        ] {
            snapshot[k] = json!(text(&row, k)?);
        }
        for k in ["terms", "rate_unit", "amount", "total_amount"] {
            snapshot[k] = if let Some(v) = &accepted {
                v[k].clone()
            } else if matches!(k, "terms" | "rate_unit") {
                json!(text(&row, k)?)
            } else {
                amount(&row, k)?
            };
        }
        let clean = !flag(&row, "invoiced")? && !flag(&row, "billed")?;
        let free = clean && !flag(&row, "under_review")? && !flag(&row, "reserved")?;
        Ok(Self {
            staff: flag(&row, "staff")?,
            commissioned: flag(&row, "commissioned")?,
            disclosed: flag(&row, "disclosed")?,
            snapshot,
            row,
            protected: BTreeSet::new(),
            eligible: false,
            clean,
            free,
        })
    }
    pub fn authority(&self, a: &Actor) -> bool {
        if self.commissioned {
            a.gross
        } else {
            a.finance
        }
    }
    pub fn price(&self, a: &Actor) -> bool {
        self.staff && (self.snapshot["lecturer_id"] == a.id || a.finance)
    }
    pub fn view(&self, a: &Actor, v: &Value) -> Value {
        if !self.staff {
            let mut item = json!({"amount":null,"total_amount":null,"currency":null,"rate_unit":null,"terms":null});
            for key in [
                "claim_id",
                "job_id",
                "course_run_id",
                "lecturer_id",
                "title",
                "time_zone",
                "delivery_type",
                "location",
                "scope",
                "sessions",
                "cancel",
            ] {
                item[key] = v[key].clone();
            }
            return item;
        }
        let mut result = v.clone();
        if let Some(fields) = result.as_object_mut() {
            fields.remove("session_evidence");
            fields.remove("offer_sessions");
        }
        if !self.price(a) {
            result["amount"] = Value::Null;
            result["total_amount"] = Value::Null;
        }
        if !self.disclosed {
            result["location"] = json!("");
            result["location_hidden"] = json!(true);
            result["readiness"] = Value::Null;
        }
        result
    }
    pub fn gross(&self) -> Result<Value> {
        if self.staff {
            return Ok(Value::Null);
        }
        self.customer_price()
    }
    pub fn customer_price(&self) -> Result<Value> {
        if !self.commissioned {
            return Ok(Value::Null);
        }
        Ok(
            json!({"amount":amount(&self.row,"gross_amount")?,"total_amount":amount(&self.row,"gross_total_amount")?,
 "currency":text(&self.row,"gross_currency")?,"rate_unit":text(&self.row,"rate_unit")?}),
        )
    }
    pub fn future(&self) -> Result<bool> {
        let Some(first) = self.snapshot["sessions"].get(0) else {
            return Ok(false);
        };
        Ok(first["starts_at"]
            .as_str()
            .ok_or(INVALID)?
            .parse::<Timestamp>()
            .map_err(|_| INVALID)?
            > Timestamp::now())
    }
    pub fn editable(&self, course: Option<&schedule::Course>) -> Result<bool> {
        Ok(self.snapshot["course_run_id"].is_null()
            || course.is_some_and(|c| {
                c.standalone(self.snapshot["job_id"].as_str().unwrap_or_default())
            }) && !flag(&self.row, "evidence")?)
    }
    pub fn correction(&self, a: &Actor, group: bool) -> Result<bool> {
        Ok(a.correction
            && self.staff
            && self.free
            && !group
            && self.future()?
            && self.snapshot["claim_status"] == "confirmed"
            && text(&self.row, "job_status")? == "filled"
            && !flag(&self.row, "company_internal")?
            && !super::external_request(&self.row)?
            && self.row.try_get::<i32, _>("capacity")? == 1)
    }
    pub fn retirements(&self, a: &Actor, c: Option<&schedule::Course>) -> Result<Vec<Value>> {
        let mut result = Vec::new();
        let Some(course) = c else { return Ok(result) };
        if !a.correction
            || !self.price(a)
            || !self.free
            || self.snapshot["claim_status"] != "confirmed"
        {
            return Ok(result);
        }
        let sessions = self.snapshot["sessions"].as_array().ok_or(INVALID)?;
        if sessions.len() < 2 {
            return Ok(result);
        }
        let old = amounts::amount(&self.snapshot["total_amount"])?;
        for (i, s) in self.snapshot["session_evidence"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .enumerate()
        {
            if self.protected.contains(s["id"].as_str().ok_or(INVALID)?)
                || self.snapshot["lecturer_id"] != s["lecturer_id"]
            {
                continue;
            }
            let time = |k: &str| {
                s[k].as_str()
                    .ok_or(INVALID)?
                    .parse::<Timestamp>()
                    .map_err(|_| INVALID)
            };
            if !course.retire(
                text(&self.row, "job_id")?,
                (time("starts_at")?, time("ends_at")?),
            ) {
                continue;
            }
            let mut next = sessions.clone();
            next.remove(i);
            let total = amounts::total(&self.snapshot, &Value::Array(next))?;
            if total < 0 || (total != old && (total == 0 || !self.authority(a))) {
                continue;
            }
            result.push(json!({"session_id":s["id"],"starts_at":s["starts_at"],"ends_at":s["ends_at"],"proposed_total_amount":amounts::cash(total)?}));
        }
        Ok(result)
    }
}
pub(super) async fn load(
    db: &mut PgConnection,
    claims: &[String],
) -> Result<HashMap<String, Source>> {
    let mut sources = HashMap::new();
    if claims.is_empty() {
        return Ok(sources);
    }
    let mut jobs = BTreeSet::new();
    for r in bounded(sqlx::query("select id::text,job_id::text,lecturer_id::text,course_run_id::text,staff,commissioned,
 claim_status::text,title,time_zone,delivery_type,location,description,lifecycle_version,job_status::text,capacity::integer,company_internal,
 amount::text,total_amount::text,currency,rate_unit,terms,display_name,version,accepted::text,effective_rate,effective_total,requires_contract,teacher,replacement,released,submitted,readiness_version,meeting_url,
 gross_amount::text,gross_total_amount::text,gross_currency,ledger_company::text,run_company::text,disclosed,sibling,invoiced,billed,under_review,reserved,requested,request_kind_matches,request_run_matches,evidence
 from private.change_source_v3 where id=any($1::text[]::uuid[]) limit 50001").bind(claims).fetch_all(&mut *db).await?)?{
 jobs.insert(text(&r,"job_id")?.to_owned());
 sources.insert(text(&r,"id")?.to_owned(),Source::from_row(r)?);
 }
    for r in bounded(sqlx::query("select id::text,claim_id::text,lecturer_id::text,starts_at::text,ends_at::text,protected from private.change_allocations s where claim_id=any($1::text[]::uuid[]) order by s.starts_at,s.id limit 50001").bind(claims).fetch_all(&mut *db).await?)?{
 let key=text(&r,"claim_id")?;
 let source=sources.get_mut(key).ok_or(STALE)?;
 let start=instant(text(&r,"starts_at")?)?;
 let end=instant(text(&r,"ends_at")?)?;
 let uid=text(&r,"id")?;
 if flag(&r,"protected")?{source.protected.insert(uid.into());}
 source.snapshot["sessions"].as_array_mut().ok_or(INVALID)?.push(json!({"starts_at":start,"ends_at":end}));
 source.snapshot["session_evidence"].as_array_mut().ok_or(INVALID)?.push(json!({"id":uid,"claim_id":key,"lecturer_id":text(&r,"lecturer_id")?,"starts_at":start,"ends_at":end,"released_at":null}));
 }
    let mut offers = HashMap::<String, Vec<Value>>::new();
    for r in bounded(sqlx::query("select id::text,job_id::text,course_session_id::text,starts_at::text,ends_at::text from private.change_source_times s where job_id=any($1::text[]::uuid[]) order by s.starts_at,s.id limit 50001").bind(jobs.into_iter().collect::<Vec<_>>()).fetch_all(db).await?)?{
 let job=text(&r,"job_id")?;
 offers.entry(job.into()).or_default().push(json!({"id":text(&r,"id")?,"job_id":job,"course_session_id":optional(&r,"course_session_id")?,"starts_at":instant(text(&r,"starts_at")?)?,"ends_at":instant(text(&r,"ends_at")?)?}));
 }
    for source in sources.values_mut() {
        let r = &source.row;
        if let Some(times) = offers.get(text(r, "job_id")?) {
            source.snapshot["offer_sessions"] = json!(times);
        }
        source.eligible = source.snapshot["claim_status"] == "confirmed"
            && r.try_get::<i32, _>("capacity")? == 1
            && matches!(text(r, "job_status")?, "published" | "filled")
            && !flag(r, "sibling")?
            && source.future()?;
    }
    Ok(sources)
}

impl Source {
    // Keep the accepted numeric scale when fingerprinting a pre-existing claim.
    // The former editor hashed the JSONB representation, including trailing zeros.
    pub fn encoded(&self) -> Result<String> {
        use crate::invoice_repository::canonical::canonical;
        let mut entries = self
            .snapshot
            .as_object()
            .ok_or(INVALID)?
            .iter()
            .collect::<Vec<_>>();
        entries.sort_unstable_by_key(|(k, _)| (k.len(), k.as_str()));
        let mut pieces = Vec::with_capacity(entries.len());
        for (k, v) in entries {
            let encoded = match k.as_str() {
                "amount" | "total_amount" => {
                    let effective = if k == "amount" {
                        "effective_rate"
                    } else {
                        "effective_total"
                    };
                    let decimal = optional(&self.row, effective)?.unwrap_or(text(&self.row, k)?);
                    if cents(decimal)? != amounts::amount(v)? {
                        return Err(INVALID);
                    }
                    decimal.to_owned()
                }
                _ => canonical(v),
            };
            pieces.push(format!("{}: {encoded}", json!(k)));
        }
        Ok(format!("{{{}}}", pieces.join(", ")))
    }
}

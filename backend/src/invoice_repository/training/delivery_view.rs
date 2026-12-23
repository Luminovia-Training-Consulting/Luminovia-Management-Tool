use super::{
    BTreeSet, Deserialize, InvoiceRepository, InvoiceSession, LIMIT, PgConnection, ReadError, Row,
    Timestamp, Value, bounded, json, parse_uuid_bytes,
    readiness::delivery::{effective, parse},
    stamp, utc,
};
use crate::invoice_repository::arguments;
mod dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TrainingOfferDeliveryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Job {
    p_job_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TrainingDeliveryViewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Run {
    p_course_run_id: String,
}
enum Operation {
    View(String),
    Offer(String),
    Edit(super::delivery_plan::Edit),
    Venue(super::venues::Save),
}
pub struct DeliveryRequest(Operation);
impl DeliveryRequest {
    pub fn parse(body: &[u8], offer: bool) -> Option<Self> {
        let id = if offer {
            arguments::<Job>(body)?.p_job_id
        } else {
            arguments::<Run>(body)?.p_course_run_id
        };
        parse_uuid_bytes(&id).ok()?;
        Some(Self(if offer {
            Operation::Offer(id)
        } else {
            Operation::View(id)
        }))
    }
    pub fn edit(body: &[u8], venue: bool) -> Option<Self> {
        Some(Self(if venue {
            Operation::Venue(arguments(body)?)
        } else {
            Operation::Edit(arguments(body)?)
        }))
    }
}
#[derive(Default)]
struct Modes(BTreeSet<String>);
impl Modes {
    fn add(&mut self, mode: Option<&str>) {
        if let Some(mode) = mode {
            self.0.insert(mode.into());
        }
    }
    fn result(&self) -> Option<&str> {
        if self.0.len() > 1 {
            Some("mixed")
        } else {
            self.0.first().map(String::as_str)
        }
    }
}
#[derive(Default)]
struct Summary {
    modes: Modes,
    locations: BTreeSet<(Option<String>, Option<String>)>,
    count: usize,
}
impl Summary {
    fn add(&mut self, mode: Option<&str>, city: Option<&str>, country: Option<&str>) {
        self.count += 1;
        self.modes.add(mode);
        if matches!(mode, Some("onsite" | "hybrid")) {
            self.locations
                .insert((city.map(str::to_owned), country.map(str::to_owned)));
        }
    }
    fn render(self) -> Value {
        if self.count == 0 {
            return Value::Null;
        }
        let locations: Vec<_> = self
            .locations
            .into_iter()
            .map(|(city, country)| json!({"city":city,"country":country}))
            .collect();
        json!({"mode":self.modes.result(),"locations":locations})
    }
}
pub(in crate::invoice_repository) async fn summaries(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<std::collections::HashMap<String, Value>, ReadError> {
    use std::collections::HashMap;
    let mut summaries: HashMap<String, Summary> = HashMap::new();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    for (id, sessions) in bounded(dao::offer_sessions(db, ids, LIMIT).await?)? {
        let mut summary = Summary::default();
        if let Some(raw) = sessions.as_deref() {
            for session in
                bounded(serde_json::from_str::<Vec<Value>>(raw).map_err(|_| ReadError::Invalid)?)?
            {
                let config = &session["config"];
                summary.add(
                    config["mode"].as_str(),
                    config["venue"]["city"].as_str(),
                    config["venue"]["country"].as_str(),
                );
            }
        }
        summaries.insert(id, summary);
    }
    let pending: Vec<_> = summaries
        .iter()
        .filter(|(_, s)| s.count == 0)
        .map(|(id, _)| id.clone())
        .collect();
    if !pending.is_empty() {
        for row in bounded(dao::fallback_places(db, &pending, LIMIT).await?)? {
            let enabled: bool = row.try_get(3)?;
            let fallback: Option<&str> = row.try_get(0)?;
            let mode = if enabled {
                row.try_get::<Option<&str>, _>(4)?.or(fallback)
            } else {
                fallback
            };
            let changed = enabled && row.try_get::<Option<bool>, _>(5)?.unwrap_or(false);
            summaries
                .get_mut(row.try_get::<&str, _>(8)?)
                .ok_or(ReadError::Invalid)?
                .add(
                    mode,
                    row.try_get(if changed { 6 } else { 1 })?,
                    row.try_get(if changed { 7 } else { 2 })?,
                );
        }
    }
    Ok(summaries
        .into_iter()
        .map(|(k, s)| (k, s.render()))
        .collect())
}
async fn offer(db: &mut PgConnection, id: &str) -> Result<Value, ReadError> {
    summaries(db, &[id.to_owned()])
        .await?
        .remove(id)
        .ok_or(ReadError::Denied)
}
struct Slot {
    id: String,
    start: Timestamp,
    end: Timestamp,
    instructor: bool,
    overrides: Option<String>,
}
struct Audience {
    manager: bool,
    learner: bool,
    open: bool,
}
impl Audience {
    fn filter(&self, config: &Value, instructor: bool) -> Value {
        let visible = self.manager || self.learner || instructor;
        let meeting = (self.manager || instructor || (self.learner && self.open))
            && config["mode"] != "onsite";
        let mut venue = Value::Null;
        if visible && config["mode"] != "online" {
            venue = config["venue"].clone();
            if !self.manager
                && let Some(fields) = venue.as_object_mut()
            {
                for key in ["notes", "contact_name", "contact_phone", "contact_email"] {
                    fields.remove(key);
                }
            }
        }
        let show = |key: &str| meeting.then_some(&config[key]);
        json!({"mode":config["mode"],"venue":venue,"meeting_platform":show("meeting_platform"),"meeting_url":show("meeting_url"),
 "meeting_id":show("meeting_id"),"meeting_access":show("meeting_access"),"teaching_instructions":visible.then_some(&config["teaching_instructions"])})
    }
}
pub(super) async fn delivery(db: &mut PgConnection, id: &str) -> Result<Value, ReadError> {
    render(db, id, false).await.map(|(value, _, _)| value)
}
pub(super) async fn for_plan(
    db: &mut PgConnection,
    id: &str,
) -> Result<(Value, bool, bool), ReadError> {
    render(db, id, true).await
}
async fn is_company_manager(
    db: &mut PgConnection,
    organisation_id: Option<&str>,
) -> Result<bool, ReadError> {
    let Some(org_id) = organisation_id else {
        return Ok(false);
    };
    use sea_query::{Expr, ExprTrait, Query};
    let (sql, args) = crate::invoice_repository::builder::statement(
        Query::select().expr(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "dashboard_memberships"), "m")
                .and_where(
                    Expr::col(("m", "organisation_id"))
                        .eq(crate::invoice_repository::builder::uuid(org_id)),
                )
                .and_where(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "reader_roles"))
                        .and_where(Expr::col("role").eq("client"))
                        .take(),
                ))
                .and_where(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from(("private", "installation_identity"))
                        .and_where(Expr::col("edition").eq("internal"))
                        .take(),
                ))
                .take(),
        )),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}
async fn render(
    db: &mut PgConnection,
    id: &str,
    require_manager: bool,
) -> Result<(Value, bool, bool), ReadError> {
    let r = dao::run(db, id).await?.ok_or(ReadError::Denied)?;
    let org_id = r.try_get::<Option<&str>, _>("organisation_id")?;
    let manager = r.try_get::<bool, _>("manager")? || is_company_manager(db, org_id).await?;
    if require_manager && !manager {
        return Err(ReadError::Denied);
    }
    let learner = r.try_get::<Option<bool>, _>("learner")?.unwrap_or_default();
    let published = r.try_get("published")?;
    let company = r
        .try_get::<Option<bool>, _>("company_platform")?
        .unwrap_or_default();
    let defaults = r
        .try_get::<Option<&str>, _>("defaults")?
        .map(parse)
        .transpose()?;
    if defaults.is_none() && !manager {
        return Ok((Value::Null, published, company));
    }
    let enabled = r
        .try_get::<Option<bool>, _>("overrides_enabled")?
        .unwrap_or_default();
    let mut locked = r.try_get::<bool, _>("offered")? || r.try_get::<bool, _>("enrolled")?;
    let now = Timestamp::now();
    let mut slots = vec![];
    for (id, start, end, instructor, overrides) in bounded(dao::slots(db, id, LIMIT).await?)? {
        slots.push(Slot {
            id,
            start: stamp(&start)?,
            end: stamp(&end)?,
            instructor,
            overrides,
        });
    }
    let audience = Audience {
        manager,
        learner,
        open: slots.iter().any(|s| s.end > now),
    };
    let mut modes = Modes::default();
    let mut sessions = Vec::with_capacity(slots.len());
    for slot in slots {
        locked |= slot.start <= now;
        let details = if let Some(base) = defaults.as_ref() {
            let config = effective(base, slot.overrides.as_deref(), enabled, company)?;
            modes.add(config["mode"].as_str());
            audience.filter(&config, slot.instructor)
        } else {
            Value::Null
        };
        let custom = if manager {
            slot.overrides.as_deref().map(parse).transpose()?
        } else {
            None
        };
        sessions.push(json!({"id":slot.id,"starts_at":utc(slot.start),"ends_at":utc(slot.end),"effective":details,"override":custom}));
    }
    let delivery_type: &str = r.try_get("delivery_type")?;
    let base = defaults.unwrap_or_else(|| json!({"mode":delivery_type}));
    let mode = modes
        .result()
        .or_else(|| base["mode"].as_str())
        .unwrap_or(delivery_type);
    Ok((
        json!({"organisation_id":if manager{org_id}else{None},
 "revision":r.try_get::<Option<i32>,_>("revision")?.unwrap_or_default(),"mode":mode,"can_edit":manager&&!locked,
 "overrides_enabled":enabled,"defaults":manager.then_some(&base),"sessions":sessions}),
        published,
        company,
    ))
}
impl InvoiceRepository {
    pub async fn delivery(
        &self,
        session: InvoiceSession,
        request: DeliveryRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let (path, write) = match &request.0 {
            Operation::Offer(_) => ("/rpc/training_offer_delivery", false),
            Operation::View(_) => ("/rpc/training_delivery_view", false),
            Operation::Edit(_) => ("/rpc/save_training_delivery", true),
            Operation::Venue(_) => ("/rpc/save_training_venue", true),
        };
        let mut tx = self.transaction(&session, false, path, write).await?;
        let response = match request.0 {
            Operation::Offer(id) => offer(&mut tx, &id).await?,
            Operation::View(id) => delivery(&mut tx, &id).await?,
            Operation::Edit(req) => super::delivery_plan::save(&mut tx, req).await?,
            Operation::Venue(req) => super::venues::save(&mut tx, req).await?,
        };
        tx.commit().await?;
        serde_json::to_vec(&response).map_err(|_| ReadError::Invalid)
    }
}
pub(in crate::invoice_repository) async fn in_plan(
    db: &mut PgConnection,
    name: &str,
    args: Value,
) -> Result<Value, ReadError> {
    use crate::invoice_repository::nested::decode;
    let bad = ReadError::BadRequest;
    match name {
        "training_delivery_view" => {
            let run: Run = decode(args).ok_or(bad)?;
            parse_uuid_bytes(&run.p_course_run_id).map_err(|_| ReadError::BadRequest)?;
            delivery(db, &run.p_course_run_id).await
        }
        "save_training_delivery" => super::delivery_plan::save(db, decode(args).ok_or(bad)?).await,
        "save_training_venue" => super::venues::save(db, decode(args).ok_or(bad)?).await,
        _ => Err(bad),
    }
}

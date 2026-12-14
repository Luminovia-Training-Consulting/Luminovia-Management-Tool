//! Versioned calendar packages. Validate the whole command list before
//! acquiring event locks. Receipts and the actual writes commit together.
use super::super::calendar_effects;
use super::*;

#[derive(Clone, Copy, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
    Personal,
    Availability,
    Global,
}
impl Scope {
    async fn authorize(self, db: &mut PgConnection) -> Result<String> {
        let (actor, staff, manager): (String, bool, bool) =
            sqlx::query_as("select id::text,staff,manager from private.planner_access")
                .fetch_optional(db)
                .await?
                .ok_or(DENIED)?;
        if (self == Self::Global && !manager) || (self == Self::Availability && !staff) {
            return Err(DENIED);
        }
        Ok(actor)
    }
    fn fields(self) -> [&'static str; 3] {
        match self {
            Self::Personal => ["title", "description", "meeting_url"],
            Self::Availability => ["kind", "notes", "share_with_management"],
            Self::Global => ["title", "description", "link_url"],
        }
    }
    fn defaults(self) -> Value {
        match self {
            Self::Personal => json!({"description":"","meeting_url":""}),
            Self::Availability => json!({"notes":"","share_with_management":false}),
            Self::Global => json!({"description":"","link_url":""}),
        }
    }
    fn values(self, r: &PgRow) -> Result<Value> {
        let mut data = json!({"starts_at":date(r,"starts_at")?,"ends_at":date(r,"ends_at")?,"time_zone":text(r,"time_zone")?});
        for field in self.fields() {
            data[field] = if field == "share_with_management" {
                json!(r.try_get::<bool, _>(field)?)
            } else {
                json!(text(r, field)?)
            };
        }
        Ok(data)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Snapshot {
    p_scope: Scope,
    p_from: String,
    p_to: String,
}
pub(in super::super) async fn snapshot(db: &mut PgConnection, p: Snapshot) -> Result<Value> {
    let scope = p.p_scope;
    scope.authorize(db).await?;
    let (a, b) = span(&p.p_from, &p.p_to)?;
    if b.as_microsecond() - a.as_microsecond() > (93 * 24 + 2) * 3600000000i64 {
        return Err(BAD);
    }
    let sql=match scope{
 Scope::Personal=>"select id::text,title,description,meeting_url,starts_at::text,ends_at::text,time_zone,edit_version as version
 from private.planner_personal e where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz order by e.starts_at,e.id limit 501",
 Scope::Availability=>"select id::text,kind,notes,share_with_management,starts_at::text,ends_at::text,time_zone,version
 from private.personal_availability e where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz order by e.starts_at,e.id limit 501",
 Scope::Global=>"select id::text,title,description,link_url,starts_at::text,ends_at::text,time_zone,version,published,archived_at is not null as archived
 from private.planner_global e where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz order by e.starts_at,e.id limit 501"
 };
    let rows = sqlx::query(sql)
        .bind(utc(a))
        .bind(utc(b))
        .fetch_all(db)
        .await?;
    if rows.len() > 500 {
        return Err(BAD);
    }
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let mut item = scope.values(&r)?;
        item["id"] = json!(text(&r, "id")?);
        item["version"] = json!(r.try_get::<i32, _>("version")?);
        if scope == Scope::Global {
            item["published"] = json!(r.try_get::<bool, _>("published")?);
            item["archived"] = json!(r.try_get::<bool, _>("archived")?);
        }
        items.push(item);
    }
    Ok(json!({"format":"luminovia.calendar.snapshot","version":1,"scope":scope,"items":items}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Request {
    p_request_id: String,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    format: String,
    version: u8,
    scope: Scope,
    operations: Vec<Value>,
}
struct Operation {
    action: String,
    id: Option<String>,
    expected: i32,
    changes: Value,
}
impl Operation {
    fn parse(scope: Scope, entry: Value) -> Result<Self> {
        let object = entry.as_object().ok_or(BAD)?;
        if object
            .keys()
            .any(|k| !matches!(k.as_str(), "action" | "id" | "expected_version" | "values"))
        {
            return Err(BAD);
        }
        let action = entry["action"].as_str().ok_or(BAD)?;
        let write = matches!(action, "create" | "update");
        if !write
            && !match scope {
                Scope::Global => matches!(action, "publish" | "unpublish" | "archive" | "recover"),
                _ => action == "delete",
            }
        {
            return Err(BAD);
        }
        let (id, expected) = if action == "create" {
            if object.contains_key("id") || object.contains_key("expected_version") {
                return Err(BAD);
            }
            (None, 0)
        } else {
            let version = entry["expected_version"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .filter(|v| *v > 0)
                .ok_or(BAD)?;
            (Some(key(entry["id"].as_str().ok_or(BAD)?)?), version)
        };
        if write != object.contains_key("values") {
            return Err(BAD);
        }
        if write {
            let fields = scope.fields();
            let obj = entry["values"]
                .as_object()
                .filter(|v| !v.is_empty())
                .ok_or(BAD)?;
            for (k, v) in obj {
                let name = k.as_str();
                if matches!(name, "starts_at" | "ends_at") {
                    moment(v.as_str().ok_or(BAD)?)?;
                } else if !(fields.contains(&name) || name == "time_zone")
                    || !(if name == "share_with_management" {
                        v.is_boolean()
                    } else {
                        v.is_string()
                    })
                {
                    return Err(BAD);
                }
            }
            if id.is_none()
                && ["starts_at", "ends_at", "time_zone", fields[0]]
                    .iter()
                    .any(|k| !obj.contains_key(*k))
            {
                return Err(BAD);
            }
        }
        Ok(Self {
            action: action.into(),
            id,
            expected,
            changes: entry["values"].clone(),
        })
    }
    async fn previous(&self, scope: Scope, db: &mut PgConnection) -> Result<(Value, bool)> {
        let Some(id) = &self.id else {
            return Ok((scope.defaults(), false));
        };
        let row=match scope{
 Scope::Personal=>sqlx::query("select title,description,meeting_url,starts_at::text,ends_at::text,time_zone,edit_version as version
 from private.planner_write_events where id=$1::text::uuid").bind(id).fetch_optional(db).await?.ok_or(DENIED)?,
 Scope::Global=>global::lock(db,id).await?,
 Scope::Availability=>sqlx::query("select kind,notes,share_with_management,starts_at::text,ends_at::text,time_zone,version
 from private.personal_write_availability where id=$1::text::uuid").bind(id).fetch_optional(db).await?.ok_or(DENIED)?
 };
        if row.try_get::<i32, _>("version")? != self.expected {
            return Err(STALE);
        }
        let archived = scope == Scope::Global && date(&row, "archived_at")?.is_some();
        Ok((scope.values(&row)?, archived))
    }
}
fn uuid(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(36);
    for (i, b) in bytes.iter().take(16).enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-')
        }
        use std::fmt::Write;
        write!(&mut out, "{b:02x}").expect("writing to a String");
    }
    out
}
async fn personal_event(
    db: &mut PgConnection,
    op: &Operation,
    values: &Value,
    calendar: &mut calendar_effects::Validation,
) -> Result<(String, Option<i32>)> {
    if op.action == "delete" {
        let id = op.id.clone().ok_or(BAD)?;
        let done = sqlx::query(
            "delete from private.planner_write_events where id=$1::text::uuid and edit_version=$2",
        )
        .bind(&id)
        .bind(op.expected)
        .execute(db)
        .await?;
        if done.rows_affected() != 1 {
            return Err(STALE);
        }
        return Ok((id, None));
    }
    let get = |k: &str| values[k].as_str().ok_or(BAD);
    let (title, description, meeting, tz) = (
        get("title")?.trim_matches(' '),
        get("description")?,
        get("meeting_url")?,
        get("time_zone")?,
    );
    personal::validate(title, description, meeting)?;
    calendar_effects::check_zone(tz)?;
    let (a, b) = span(get("starts_at")?, get("ends_at")?)?;
    calendar.available(db, false, a, b).await?;
    let next = op.expected.checked_add(1).ok_or(STALE)?;
    let sql = if op.id.is_some() {
        crate::calendar_effects_sql::EDIT
    } else {
        crate::calendar_effects_sql::ADD
    };
    let mut q = sqlx::query_as(sql)
        .bind(title)
        .bind(description)
        .bind(meeting)
        .bind(utc(a))
        .bind(utc(b))
        .bind(tz);
    if let Some(id) = &op.id {
        q = q.bind(next).bind(id).bind(op.expected)
    }
    let (id, stored): (String, i32) = q.fetch_optional(db).await?.ok_or(STALE)?;
    if stored != next {
        return Err(STALE);
    }
    Ok((id, Some(stored)))
}
async fn apply_one(
    db: &mut PgConnection,
    scope: Scope,
    op: &Operation,
    actor: &str,
    request: &str,
    position: usize,
    calendar: &mut calendar_effects::Validation,
) -> Result<(String, Option<i32>)> {
    let write = matches!(op.action.as_str(), "create" | "update");
    let values = if write {
        let (old, archived) = op.previous(scope, db).await?;
        let mut merged = old.clone();
        for (k, v) in op.changes.as_object().ok_or(BAD)? {
            merged[k] = v.clone()
        }
        if !archived
            && merged == old
            && let Some(id) = &op.id
        {
            return Ok((id.clone(), Some(op.expected)));
        }
        merged
    } else {
        json!({})
    };
    match scope {
        Scope::Personal => personal_event(db, op, &values, calendar).await,
        Scope::Global => {
            // Preserve existing replay keys for operations already recorded by Supabase.
            let id = crate::invoice_repository::request_keys::stable(&format!(
                "calendar-json-global:{request}:{position}"
            ));
            let row = global::manage(
                db,
                global::Command {
                    p_id: op.id.clone(),
                    p_action: if write {
                        "save".into()
                    } else {
                        op.action.clone()
                    },
                    p_expected_version: op.expected,
                    p_request_id: id,
                    p_payload: values,
                },
            )
            .await?;
            Ok((
                row["id"].as_str().ok_or(INVALID)?.into(),
                Some(
                    row["version"]
                        .as_i64()
                        .and_then(|v| i32::try_from(v).ok())
                        .ok_or(INVALID)?,
                ),
            ))
        }
        Scope::Availability => {
            let id = op.id.clone().unwrap_or_else(|| {
                let mut bytes = Sha256::digest(format!(
                    "calendar-availability:{actor}:{request}:{position}"
                ));
                bytes[6] = (bytes[6] & 15) | 0x80;
                bytes[8] = (bytes[8] & 63) | 0x80;
                uuid(&bytes)
            });
            let mut input = json!({"p_id":id,"p_version":op.expected});
            if op.action == "delete" {
                availability::remove_locked(db, serde_json::from_value(input).map_err(|_| BAD)?)
                    .await?;
                return Ok((id, None));
            }
            input["p_payload"] = values;
            availability::save_locked(
                db,
                serde_json::from_value(input).map_err(|_| BAD)?,
                calendar,
            )
            .await?;
            Ok((id, Some(op.expected.checked_add(1).ok_or(STALE)?)))
        }
    }
}
pub(in super::super) async fn apply(db: &mut PgConnection, p: Request) -> Result<Value> {
    let request = key(&p.p_request_id)?;
    let bytes = canonical(&p.p_payload);
    if bytes.len() > 1024 * 1024 {
        return Err(BAD);
    }
    let package: Package = serde_json::from_value(p.p_payload).map_err(|_| BAD)?;
    if package.format != "luminovia.calendar.commands"
        || package.version != 1
        || !(1..=100).contains(&package.operations.len())
    {
        return Err(BAD);
    }
    let scope = package.scope;
    // A replay waits for account administration and the original command.
    calendar_effects::profile(db).await?;
    let actor = scope.authorize(db).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("calendar-json:{actor}:{request}"))
        .execute(&mut *db)
        .await?;
    let hash = Sha256::digest(bytes.as_bytes()).to_vec();
    if let Some((saved, result)) = sqlx::query_as::<_, (Vec<u8>, String)>(
        "select request_digest,result::text from private.planner_write_commands
 where request_id=$1::text::uuid",
    )
    .bind(&request)
    .fetch_optional(&mut *db)
    .await?
    {
        if hash != saved {
            return Err(BAD);
        }
        return serde_json::from_str(&result).map_err(|_| INVALID);
    }
    let operations = package
        .operations
        .into_iter()
        .map(|op| Operation::parse(scope, op))
        .collect::<Result<Vec<_>>>()?;
    // Personal edits lock the ordered event rows before the actor mutex.
    // Availability follows the inverse order used by its individual RPCs.
    if scope == Scope::Availability {
        calendar_effects::actor_mutex(db).await?;
    }
    let ids = operations
        .iter()
        .filter_map(|op| op.id.as_deref())
        .collect::<Vec<_>>();
    if !ids.is_empty() {
        let lock = match scope {
            Scope::Personal => {
                "select id::text from private.planner_write_events e where id=any($1::text[]::uuid[]) order by e.id for update"
            }
            Scope::Availability => {
                "select id::text from private.personal_write_availability e where id=any($1::text[]::uuid[]) order by e.id for update"
            }
            Scope::Global => {
                "select id::text from private.planner_write_global e where id=any($1::text[]::uuid[]) order by e.id for update"
            }
        };
        sqlx::query(lock).bind(ids).fetch_all(&mut *db).await?;
    }
    let mut calendar = calendar_effects::Validation::default();
    if scope == Scope::Personal {
        calendar_effects::actor_mutex(db).await?;
    }
    if scope != Scope::Global && operations.len() > 1 {
        let mut bounds: Option<(Timestamp, Timestamp)> = None;
        for op in &operations {
            if let (Some(a), Some(b)) = (
                op.changes["starts_at"].as_str(),
                op.changes["ends_at"].as_str(),
            ) {
                let (a, b) = span(a, b)?;
                bounds = Some(bounds.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
            }
        }
        if let Some((start, end)) = bounds {
            calendar
                .preload(db, scope == Scope::Availability, start, end)
                .await?;
        }
    }
    let mut results = Vec::with_capacity(operations.len());
    for (index, op) in operations.iter().enumerate() {
        let (id, version) =
            apply_one(db, scope, op, &actor, &request, index + 1, &mut calendar).await?;
        results.push(json!({"action":op.action,"id":id,"version":version}));
    }
    let result = json!({"scope":scope,"results":results});
    sqlx::query(
        "insert into private.planner_write_commands(actor_id,request_id,request_digest,result)
 values(auth.uid(),$1::text::uuid,$2,$3::text::jsonb)",
    )
    .bind(request)
    .bind(hash)
    .bind(result.to_string())
    .execute(db)
    .await?;
    Ok(result)
}

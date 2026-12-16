//! Map the portable calendar plan to the versioned calendar batch command.
//! Single-entry and window reads expose the same editable fields.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Personal,
    Availability,
    Global,
}

impl Scope {
    fn parse(kind: &str) -> Result<Self> {
        match kind {
            "calendar_personal" => Ok(Self::Personal),
            "calendar_availability" => Ok(Self::Availability),
            "calendar_global" => Ok(Self::Global),
            _ => Err(BAD),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Availability => "availability",
            Self::Global => "global",
        }
    }

    async fn authorize(self, db: &mut PgConnection) -> Result<()> {
        let (staff, manager): (bool, bool) =
            crate::invoice_repository::projection_dao::planner_access_by_staff()
                .record_optional(db)
                .await?
                .ok_or(DENIED)?;
        if (self == Self::Availability && !staff) || (self == Self::Global && !manager) {
            return Err(DENIED);
        }
        Ok(())
    }

    async fn entry(self, db: &mut PgConnection, key: &str) -> Result<Value> {
        let query = match self {
            Self::Personal => "select edit_version version,starts_at::text,ends_at::text,time_zone,title,description,meeting_url
                from private.planner_personal where id=$1::text::uuid",
            Self::Availability => "select version,starts_at::text,ends_at::text,time_zone,kind::text,notes,share_with_management
                from private.personal_availability where id=$1::text::uuid",
            Self::Global => "select version,starts_at::text,ends_at::text,time_zone,title,description,link_url,published,
                archived_at::text from private.planner_global where id=$1::text::uuid",
        };
        let row = sqlx::query(query)
            .bind(key)
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
        let version: i32 = row.try_get("version")?;
        // Match the window snapshot's UTC offset and fractional precision.
        let instant = |field: &str| -> Result<Option<String>> {
            row.try_get::<Option<&str>, _>(field)?
                .map(crate::invoice_repository::records::instant)
                .transpose()
        };
        let mut values = json!({
            "starts_at": instant("starts_at")?,
            "ends_at": instant("ends_at")?,
            "time_zone": row.try_get::<Option<&str>, _>("time_zone")?,
        });
        let text_fields: &[&str] = match self {
            Self::Personal => &["title", "description", "meeting_url"],
            Self::Availability => &["kind", "notes"],
            Self::Global => &["title", "description", "link_url"],
        };
        for &field in text_fields {
            values[field] = json!(row.try_get::<Option<&str>, _>(field)?);
        }
        if self == Self::Availability {
            values["share_with_management"] =
                json!(row.try_get::<Option<bool>, _>("share_with_management")?);
        } else if self == Self::Global {
            values["published"] = json!(row.try_get::<bool, _>("published")?);
            values["archived"] = json!(row.try_get::<Option<&str>, _>("archived_at")?.is_some());
        }
        Ok(json!({"id": key, "revision": version.to_string(), "values": values}))
    }
}

fn offset(value: &Value) -> Result<String> {
    let value = value.as_str().ok_or(BAD)?;
    let explicit = value.ends_with('Z')
        || value.as_bytes().last_chunk::<6>().is_some_and(|s| {
            matches!(s[0], b'+' | b'-')
                && s[3] == b':'
                && [s[1], s[2], s[4], s[5]].iter().all(u8::is_ascii_digit)
        });
    (explicit && !value.contains('\0'))
        .then_some(value)
        .ok_or(BAD)?;
    Ok(super::super::period::calendar_precision(value.parse().map_err(|_| BAD)?)?.to_string())
}

fn expected(value: Option<&str>) -> Result<i32> {
    let value = value.ok_or(BAD)?;
    if value.starts_with('0') || value.len() > 10 || !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err(BAD);
    }
    value.parse::<i32>().ok().filter(|n| *n > 0).ok_or(BAD)
}

async fn calendar_window(db: &mut PgConnection, scope: Scope, values: &Value) -> Result<Value> {
    let fields = values.as_object().ok_or(BAD)?;
    if fields.len() != 2 {
        return Err(BAD);
    }
    let from = offset(&values["from"])?;
    let to = offset(&values["to"])?;
    // The target Rust snapshot handler parses both explicit instants,
    // checks ordering and applies the same 93-day plus DST allowance.
    let snapshot = call(
        db,
        "json_calendar_snapshot",
        json!({
            "p_scope": scope.name(),
            "p_from": from,
            "p_to": to,
        }),
    )
    .await?;
    let rows = snapshot["items"].as_array().ok_or(INVALID)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let mut values = row.as_object().ok_or(INVALID)?.clone();
        let key = values.remove("id").ok_or(INVALID)?;
        let version = values
            .remove("version")
            .and_then(|v| v.as_i64())
            .ok_or(INVALID)?;
        items.push(json!({"id": key, "revision": version.to_string(), "values": values}));
    }
    Ok(json!({"values": {"items": items}}))
}

pub(super) async fn apply(db: &mut PgConnection, op: Operation<'_>) -> Result<Value> {
    let scope = Scope::parse(op.kind)?;
    if !matches!(op.action, "read" | "create" | "update" | "archive") || !op.values.is_object() {
        return Err(BAD);
    }
    scope.authorize(db).await?;
    let key = op.id.map(id).transpose()?;
    if op.action == "read" {
        if op.revision.is_some() {
            return Err(BAD);
        }
        return if let Some(key) = key {
            if op.values != json!({}) {
                return Err(BAD);
            }
            scope.entry(db, &key).await
        } else {
            calendar_window(db, scope, &op.values).await
        };
    }

    let request = id(op.request)?;
    let command = if op.action == "create" {
        if key.is_some() || op.revision.is_some() {
            return Err(BAD);
        }
        json!({"action": "create", "values": op.values})
    } else {
        let key = key.ok_or(BAD)?;
        let version = expected(op.revision)?;
        let mut command = json!({"action": op.action, "id": key, "expected_version": version});
        if op.action == "update" {
            command["values"] = op.values;
        } else if scope != Scope::Global || op.values != json!({}) {
            return Err(BAD);
        }
        command
    };
    let receipt = call(
        db,
        "apply_json_calendar_commands",
        json!({
            "p_request_id": request,
            "p_payload": {
                "format": "luminovia.calendar.commands",
                "version": 1,
                "scope": scope.name(),
                "operations": [command],
            },
        }),
    )
    .await?;
    let row = receipt["results"].get(0).ok_or(INVALID)?;
    let key = row["id"].as_str().ok_or(INVALID)?;
    let version = row["version"].as_i64().ok_or(INVALID)?;
    Ok(json!({"id": key, "revision": version.to_string()}))
}

//! Single-writer draft revisions. Saving, duplicating, discarding and
//! confirming tolerate a lost response without creating another vacancy.
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Change {
    p_course_run_id: Option<String>,
    p_draft_id: String,
    p_expected_revision: i32,
    p_action: String,
    p_payload: Value,
}
struct Draft {
    key: String,
    revision: i32,
    updated: String,
    state: String,
    payload: Value,
    job: Option<String>,
    confirmation: Option<String>,
}
impl Draft {
    async fn lock(db: &mut PgConnection, run: Option<&str>, key: &str) -> Result<Option<Self>> {
        let Some(r)=sqlx::query("select revision,updated_at::text,state,payload::text,job_id::text,confirmation_hash from private.creator_drafts where id=$1::text::uuid and course_run_id is not distinct from $2::text::uuid for update")
 .bind(key).bind(run).fetch_optional(db).await? else{return Ok(None)};
        Ok(Some(Self {
            key: key.into(),
            revision: r.try_get("revision")?,
            updated: instant(r.try_get("updated_at")?)?,
            state: r.try_get("state")?,
            payload: serde_json::from_str(r.try_get("payload")?).map_err(|_| INVALID)?,
            job: r.try_get("job_id")?,
            confirmation: r.try_get("confirmation_hash")?,
        }))
    }
    fn receipt(&self) -> Value {
        json!({"id":self.key,"revision":self.revision,"updated_at":self.updated,"state":self.state,"job_id":self.job,
 "title":self.payload["values"]["title"].as_str().unwrap_or_default(),"payload":(self.state=="editing").then_some(&self.payload)})
    }
    async fn insert(
        db: &mut PgConnection,
        run: Option<&str>,
        key: &str,
        payload: &Value,
    ) -> Result<Value> {
        if crate::invoice_repository::quota::reached(
            db,
            sqlx::query(
                "select 1 from private.creator_drafts where state='editing' limit 1 offset $1",
            ),
            100,
        )
        .await?
        {
            return Err(BAD);
        }
        sqlx::query("insert into private.creator_drafts(id,owner_id,course_run_id,payload) values($1::text::uuid,auth.uid(),$2::text::uuid,$3::text::jsonb)").bind(key).bind(run).bind(payload.to_string()).execute(&mut *db).await?;
        Ok(Self::lock(db, run, key).await?.ok_or(STALE)?.receipt())
    }
    async fn publish(&self, db: &mut PgConnection, run: Option<&str>, p: &Value) -> Result<Value> {
        let mut args = json!({"p_payload":p["offer"],"p_platform_percent":p["commission"]});
        if !p["offer"].is_object() {
            return Err(BAD);
        }
        if let Some(run) = run {
            if p["offer"]["source_revision"] != self.payload["source_revision"] {
                return Err(STALE);
            }
            args["p_client_id"] = json!(self.key);
            args["p_course_run_id"] = json!(run);
            if p["preset_id"].is_null() {
                return linked(db, serde_json::from_value(args).map_err(|_| BAD)?).await;
            }
            args["p_preset_id"] = p["preset_id"].clone();
            args["p_preset_revision"] = p["preset_revision"].clone();
            return preset(db, serde_json::from_value(args).map_err(|_| BAD)?).await;
        }
        args["p_request_id"] = json!(self.key);
        args["p_capacity"] = p["capacity"].clone();
        args["p_organisation_id"] = p["organisation_id"].clone();
        capacity(db, serde_json::from_value(args).map_err(|_| BAD)?).await
    }
}
pub(in crate::invoice_repository::jobs) async fn action(
    db: &mut PgConnection,
    p: Change,
) -> Result<Value> {
    let run = p.p_course_run_id.as_deref().map(id).transpose()?;
    let run = run.as_deref();
    let key = id(&p.p_draft_id)?;
    let version = p.p_expected_revision;
    let data = p.p_payload;
    let op = p.p_action.as_str();
    if version < 0
        || !data.is_object()
        || !matches!(op, "save" | "duplicate" | "discard" | "commit")
    {
        return Err(BAD);
    }
    let encoded = canonical(&data);
    if encoded.len() > 65536 {
        return Err(BAD);
    }
    if op == "save" {
        fields(
            &data,
            &[
                "values",
                "commission",
                "internal_only",
                "preset",
                "source_revision",
            ],
        )?;
        if data["values"]["title"].as_str().ok_or(BAD)?.chars().count() > 200 {
            return Err(BAD);
        }
        if run.is_some() {
            let token = data["source_revision"].as_str().ok_or(BAD)?;
            if token.len() != 64
                || !token
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return Err(BAD);
            }
        }
    }
    authorize(db, Scope::Manager, true).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('training-offer-draft:'||auth.uid()::text,0))").execute(&mut *db).await?;
    let access = Access::load(db).await?;
    if run.is_some() && !access.course {
        return Err(DENIED);
    }
    let Some(draft) = Draft::lock(db, run, &key).await? else {
        if op == "save" && version == 0 {
            return Draft::insert(db, run, &key, &data).await;
        }
        return Err(DENIED);
    };
    let digest = (op == "commit").then(|| format!("{:x}", Sha256::digest(encoded.as_bytes())));
    if (draft.revision == version || draft.revision == version.saturating_add(1))
        && match op {
            "save" => draft.state == "editing" && draft.payload == data,
            "commit" => draft.state == "created" && draft.confirmation == digest,
            "discard" => draft.state == "discarded",
            _ => false,
        }
    {
        return Ok(draft.receipt());
    }
    if draft.state != "editing" || draft.revision != version {
        return Err(STALE);
    }
    let (payload, state, job) = match op {
        "duplicate" => {
            fields(&data, &["new_id"])?;
            let copy = id(data["new_id"].as_str().ok_or(BAD)?)?;
            if copy == key {
                return Err(BAD);
            }
            if let Some(other) = Draft::lock(db, run, &copy).await? {
                return if other.state == "editing"
                    && other.revision == 1
                    && other.payload == draft.payload
                {
                    Ok(other.receipt())
                } else {
                    Err(STALE)
                };
            }
            return Draft::insert(db, run, &copy, &draft.payload).await;
        }
        "commit" => {
            let job = draft.publish(db, run, &data).await?;
            (
                json!({"values":{"title":draft.payload["values"]["title"]}}),
                "created",
                Some(job.as_str().ok_or(INVALID)?.to_owned()),
            )
        }
        "discard" => (json!({}), "discarded", None),
        _ => (data, "editing", None),
    };
    let n=sqlx::query("update private.creator_drafts set revision=$2,updated_at=$3::text::timestamptz,payload=$4::text::jsonb,state=$5,confirmation_hash=$6,job_id=$7::text::uuid where id=$1::text::uuid and revision=$8 and state='editing'")
 .bind(&key).bind(version.checked_add(1).ok_or(STALE)?).bind(utc(Timestamp::now())).bind(payload.to_string()).bind(state).bind(digest).bind(job).bind(version).execute(&mut *db).await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    Ok(Draft::lock(db, run, &key).await?.ok_or(STALE)?.receipt())
}

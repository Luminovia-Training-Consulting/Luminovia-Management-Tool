use super::*;
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Publish {
    Legacy {
        p_run_id: String,
        p_expected_version: i32,
        p_description: String,
        p_objectives: String,
        p_joining_instructions: String,
    },
    Full {
        p_run_id: String,
        p_expected_version: i32,
        p_payload: Value,
    },
}
const BASIC: [&str; 3] = ["description", "objectives", "joining_instructions"];
const EXTRA: [&str; 4] = [
    "heading",
    "welcome_message",
    "schedule_information",
    "contact_instructions",
];
struct Revision {
    version: i32,
    content: Value,
    attachments: Vec<String>,
    protected: bool,
    at: Option<String>,
}
impl Revision {
    async fn current(db: &mut PgConnection) -> Result<Self> {
        let current = super::super::ordered_rows::number(
            db,
            sqlx::query("select version::int from private.enrol_welcome"),
        )
        .await?;
        let row=sqlx::query("select version::int,description,objectives,joining_instructions,heading,welcome_message,schedule_information,contact_instructions,protect_instructions,attachment_ids::text[],published_at::text
 from private.enrol_welcome where version=$1")
 .bind(current).fetch_optional(db).await?;
        let mut content = json!({});
        for key in BASIC.into_iter().chain(EXTRA) {
            content[key] = if let Some(r) = &row {
                json!(text(r, key)?)
            } else {
                json!("")
            };
        }
        if let Some(r) = row {
            Ok(Self {
                version: r.try_get("version")?,
                content,
                attachments: r.try_get("attachment_ids")?,
                protected: flag(&r, "protect_instructions")?,
                at: Some(instant(&text(&r, "published_at")?)?),
            })
        } else {
            Ok(Self {
                version: 0,
                content,
                attachments: Vec::new(),
                protected: false,
                at: None,
            })
        }
    }
    async fn visible(mut self, db: &mut PgConnection) -> Result<Value> {
        let allowed = access(db, &self.attachments).await?;
        self.attachments.retain(|id| allowed.get(id) == Some(&true));
        self.content["attachment_ids"] = json!(self.attachments);
        self.content["version"] = json!(self.version);
        self.content["published_at"] = json!(self.at);
        self.content["protect_instructions"] = json!(self.protected);
        Ok(self.content)
    }
    fn apply(&mut self, data: &Value, legacy: bool, can_protect: bool) -> Result<()> {
        let fields = data.as_object().ok_or(BAD)?;
        if !legacy
            && fields.keys().any(|k| {
                !BASIC.contains(&k.as_str())
                    && !EXTRA.contains(&k.as_str())
                    && !matches!(k.as_str(), "protect_instructions" | "attachment_ids")
            })
        {
            return Err(BAD);
        }
        let protect = if legacy {
            self.protected
        } else {
            data["protect_instructions"].as_bool().ok_or(BAD)?
        };
        if !can_protect && protect != self.protected {
            return Err(DENIED);
        }
        for key in BASIC.into_iter().chain(EXTRA) {
            if legacy && EXTRA.contains(&key) {
                continue;
            }
            let value = data[key].as_str().ok_or(BAD)?;
            if value.chars().count() > if key == "heading" { 120 } else { 4000 } {
                return Err(BAD);
            }
            let value = value.trim_matches(' ');
            if !can_protect
                && self.protected
                && matches!(
                    key,
                    "joining_instructions" | "schedule_information" | "contact_instructions"
                )
                && self.content[key] != value
            {
                return Err(DENIED);
            }
            self.content[key] = json!(value);
        }
        self.protected = protect;
        Ok(())
    }
    async fn merge_files(&mut self, db: &mut PgConnection, ids: &Value) -> Result<()> {
        let list = ids.as_array().ok_or(BAD)?;
        if list.len() > 12 {
            return Err(BAD);
        }
        let mut selected = list
            .iter()
            .map(|value| id(value.as_str().ok_or(BAD)?))
            .collect::<Result<Vec<_>>>()?;
        if selected.iter().collect::<HashSet<_>>().len() != selected.len() {
            return Err(BAD);
        }
        let mut all = self.attachments.clone();
        all.extend(selected.iter().cloned());
        let allowed = access(db, &all).await?;
        if selected.iter().any(|key| allowed.get(key) != Some(&true)) {
            return Err(DENIED);
        }
        // A company editor may have no access to participant-only materials.
        // Unchanged visible selections preserve the original mixed order.
        self.attachments.retain(|key| allowed.contains_key(key));
        if !self
            .attachments
            .iter()
            .filter(|key| allowed[*key])
            .eq(selected.iter())
        {
            selected.extend(
                self.attachments
                    .iter()
                    .filter(|key| !allowed[*key])
                    .cloned(),
            );
            if selected.len() > 12 {
                return Err(BAD);
            }
            self.attachments = selected;
        }
        Ok(())
    }
    async fn insert(self, db: &mut PgConnection, run: &str) -> Result<()> {
        let next = self.version.checked_add(1).ok_or(STALE)?;
        let field = |key: &str| self.content[key].as_str().ok_or(INVALID);
        sqlx::query("insert into private.enrol_publish_welcome(course_run_id,version,description,objectives,joining_instructions,heading,welcome_message,schedule_information,contact_instructions,protect_instructions,attachment_ids,published_by)
 values($1::text::uuid,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11::text[]::uuid[],auth.uid())")
 .bind(run).bind(next).bind(field("description")?).bind(field("objectives")?).bind(field("joining_instructions")?)
 .bind(field("heading")?).bind(field("welcome_message")?).bind(field("schedule_information")?).bind(field("contact_instructions")?)
 .bind(self.protected).bind(self.attachments).execute(db).await?;
        Ok(())
    }
}
// Absent resources have ceased to be eligible. A false value marks an eligible
// attachment the caller must neither see nor remove from the welcome.
async fn access(db: &mut PgConnection, keys: &[String]) -> Result<HashMap<String, bool>> {
    let mut allowed = HashMap::new();
    if keys.is_empty() {
        return Ok(allowed);
    }
    for r in sqlx::query("select f.id::text,f.audience::text,f.staff,f.learner,x.id is not null as fenced
 from private.enrol_welcome_files f left join private.enrol_resource_fences x using(id) where f.id=any($1::text[]::uuid[])")
 .bind(keys).fetch_all(db).await?{
 let visible=!flag(&r,"fenced")?&&(flag(&r,"staff")?||flag(&r,"learner")?||text(&r,"audience")?=="all");
 allowed.insert(text(&r,"id")?,visible);
 }
    Ok(allowed)
}
pub(super) async fn read(db: &mut PgConnection, q: Run) -> Result<Value> {
    Context::load(db, &q.p_run_id).await?.content()?;
    Revision::current(db).await?.visible(db).await
}
pub(super) async fn publish(db: &mut PgConnection, q: Publish) -> Result<Value> {
    let (run, expected, data, legacy) = match q {
        Publish::Legacy {
            p_run_id,
            p_expected_version,
            p_description,
            p_objectives,
            p_joining_instructions,
        } => (
            p_run_id,
            p_expected_version,
            json!({"description":p_description,"objectives":p_objectives,"joining_instructions":p_joining_instructions}),
            true,
        ),
        Publish::Full {
            p_run_id,
            p_expected_version,
            p_payload,
        } => (p_run_id, p_expected_version, p_payload, false),
    };
    let ctx = Context::load(db, &run).await?;
    ctx.content()?;
    if !ctx.staff && !ctx.client {
        return Err(DENIED);
    }
    ctx.lock_access(db).await?;
    sqlx::query("select id from private.enrol_publish_course for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if ctx.internal {
        sqlx::query("select singleton from private.path_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.enrol_publish_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if ctx.internal {
        sqlx::query("select organisation_id from private.enrol_publish_settings for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    if expected < 0
        || BASIC
            .iter()
            .any(|k| data[*k].as_str().is_none_or(|v| v.chars().count() > 4000))
    {
        return Err(BAD);
    }
    let mut current = Revision::current(db).await?;
    if current.version != expected || expected == i32::MAX {
        return Err(STALE);
    }
    current.apply(&data, legacy, ctx.manager || ctx.client)?;
    if !legacy {
        current.merge_files(db, &data["attachment_ids"]).await?
    }
    current.insert(db, &ctx.run).await?;
    Revision::current(db).await?.visible(db).await
}

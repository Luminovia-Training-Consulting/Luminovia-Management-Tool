use super::*;
#[path = "portfolio_write/dao.rs"]
mod dao;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Command {
    p_action: String,
    p_payload: Value,
    p_expected_revision: i32,
    p_entry_id: String,
}

struct Entry {
    id: String,
    state: i32,
    archived: bool,
    deleted: bool,
    revision: i32,
    title: String,
    body: String,
    reflection: Value,
}
impl Entry {
    async fn lock(db: &mut PgConnection, id: String) -> Result<Self> {
        let row = dao::lock_entry(db, &id).await?;
        let (state, archived, deleted) = row.unwrap_or_default();
        let (revision, title, body, reflection) = dao::latest(db, &id)
            .await?
            .unwrap_or_else(|| (0, String::new(), String::new(), "{}".into()));
        Ok(Self {
            id,
            state,
            archived,
            deleted,
            revision,
            title,
            body,
            reflection: parse(&reflection)?,
        })
    }
    fn result(&self) -> Value {
        json!({"revision":self.revision})
    }
    async fn transition(
        &self,
        db: &mut PgConnection,
        action: &str,
        data: &Value,
        expected: i32,
    ) -> Result<Value> {
        let delete = action == "delete";
        let archive = action == "archive";
        let state = number(data, "state_revision", 0)?;
        if delete {
            fields(data, &["state_revision", "title"])?;
            string(data, "title")?;
        } else {
            fields(data, &["state_revision"])?;
        }
        if self.deleted {
            return if delete && self.state == state + 1 {
                Ok(json!({"deleted":true}))
            } else {
                Err(DENIED)
            };
        }
        if self.revision != expected {
            return Err(STALE);
        }
        if !delete && self.state == state + 1 && archive == self.archived {
            return Ok(self.result());
        }
        if state != self.state {
            return Err(STALE);
        }
        let changed_at = jiff::Timestamp::now().to_string();
        if delete {
            if !self.archived || data["title"] != self.title {
                return Err(BAD);
            }
            // Deleting revisions cascades to shares and links. Keep the opaque tombstone.
            dao::delete_revisions(db, &self.id).await?;
            dao::tombstone(db, &self.id, state + 1, &changed_at).await?;
            return Ok(json!({"deleted":true}));
        }
        if archive && !self.archived {
            dao::archive(db, &self.id, state + 1, &changed_at).await?;
            dao::revoke_all(db, &self.id, &changed_at).await?;
        } else if !archive && self.archived {
            dao::restore(db, &self.id, state + 1).await?;
        }
        Ok(self.result())
    }
    async fn save(mut self, db: &mut PgConnection, data: &Value, expected: i32) -> Result<Value> {
        fields(data, &["title", "body", "reflection"])?;
        let title = string(data, "title")?.trim_matches(' ');
        let body = string(data, "body")?.trim_matches(' ');
        if !(1..=140).contains(&title.chars().count())
            || !(1..=4000).contains(&body.chars().count())
        {
            return Err(BAD);
        }
        let mut reflection = self.reflection.clone();
        if let Some(obj) = data.get("reflection") {
            fields(obj, &["goal", "outcome", "next_step"])?;
            reflection = json!({});
            for (key, value) in obj.as_object().ok_or(BAD)? {
                let s = value.as_str().ok_or(BAD)?.trim_matches(' ');
                if s.chars().count() > 1200 {
                    return Err(BAD);
                }
                if !s.is_empty() {
                    reflection[key.as_str()] = json!(s)
                }
            }
        }
        if self.title == title && self.body == body && self.reflection == reflection {
            return Ok(self.result());
        }
        if expected != self.revision {
            return Err(STALE);
        }
        if self.revision == 0 {
            const MAX_ENTRIES: i64 = 40;
            if dao::at_quota(db, None, MAX_ENTRIES).await? {
                return Err(BAD);
            }
            let insert = dao::create(db, &self.id).await;
            if let Err(e) = insert {
                if e.as_database_error()
                    .is_some_and(|db| db.is_unique_violation())
                {
                    return Err(DENIED);
                }
                return Err(e.into());
            }
        }
        self.title = title.into();
        self.body = body.into();
        self.reflection = reflection;
        self.append(db, None).await
    }
    async fn change(
        &self,
        db: &mut PgConnection,
        data: &Value,
        expected: i32,
        link: bool,
    ) -> Result<Value> {
        fields(data, &["version_id"])?;
        let file = id(string(data, "version_id")?)?;
        if link
            && !dao::file_owned(db, &file).await? {
                return Err(DENIED);
            }
        let versions = dao::evidence_versions(db, &self.id, self.revision).await?;
        if versions.contains(&file) == link
            && (expected == self.revision || expected == self.revision - 1)
        {
            return Ok(self.result());
        }
        if expected != self.revision {
            return Err(STALE);
        }
        if link && versions.len() >= 5 {
            return Err(BAD);
        }
        self.append(db, Some((file, link))).await
    }
    async fn append(&self, db: &mut PgConnection, change: Option<(String, bool)>) -> Result<Value> {
        if self.revision >= 30 {
            return Err(BAD);
        }
        let next = self.revision + 1;
        dao::insert_revision(
            db,
            &self.id,
            next,
            &self.title,
            &self.body,
            &self.reflection,
        )
        .await?;
        dao::copy_evidence(
            db,
            &self.id,
            self.revision,
            next,
            change.as_ref().map(|(key, _)| key.as_str()),
        )
        .await?;
        if let Some((file, true)) = change {
            dao::insert_link(db, &self.id, next, &file).await?;
        }
        Ok(json!({"revision":next}))
    }
    async fn share(&self, db: &mut PgConnection, data: &Value, expected: i32) -> Result<Value> {
        fields(data, &["course_id", "teacher_id"])?;
        let run = id(string(data, "course_id")?)?;
        let teacher = id(string(data, "teacher_id")?)?;
        if !dao::share_allowed(db, &run, &teacher).await? {
            return Err(DENIED);
        }
        if self.revision != expected {
            return Err(STALE);
        }
        let existing = dao::share_existing(db, &self.id, expected, &run, &teacher).await?;
        if let Some(key) = existing {
            return Ok(json!({"share_id":key}));
        }
        const MAX_SHARES: i64 = 40;
        if dao::at_quota(db, Some(&self.id), MAX_SHARES).await? {
            return Err(BAD);
        }
        let key = dao::insert_share(db, &self.id, expected, &run, &teacher).await?;
        Ok(json!({"share_id":key}))
    }
}
pub(super) async fn command(db: &mut PgConnection, q: Command) -> Result<Value> {
    let expected = q.p_expected_revision;
    let data = &q.p_payload;
    let action = q.p_action.as_str();
    if expected < 0
        || !data.is_object()
        || !matches!(
            action,
            "archive" | "restore" | "delete" | "save" | "share" | "revoke" | "link" | "unlink"
        )
    {
        return Err(BAD);
    }
    let key = id(&q.p_entry_id)?;
    let who = text(&enrol::write_actor(db).await?, "id")?;
    if !dao::premium(db).await? {
        return Err(DENIED);
    }
    crate::invoice_repository::row_dao::path_lock_profile_on_id_by_id_actor_share()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::context_dao::Lock::key(format!("learning-portfolio:{}", who))
        .acquire(&mut *db)
        .await?;
    let entry = Entry::lock(db, key).await?;
    if entry.revision == 0 && !entry.deleted && action != "save" {
        return Err(DENIED);
    }
    if matches!(action, "archive" | "restore" | "delete") {
        return entry.transition(db, action, data, expected).await;
    }
    if entry.deleted {
        return Err(DENIED);
    }
    if entry.archived && action != "revoke" {
        return Err(STALE);
    }
    match action {
        "save" => entry.save(db, data, expected).await,
        "share" => entry.share(db, data, expected).await,
        "link" | "unlink" => entry.change(db, data, expected, action == "link").await,
        "revoke" => {
            fields(data, &["share_id"])?;
            let receipt = id(string(data, "share_id")?)?;
            // The per-owner advisory lock serializes changes. Never rewrite a previously
            // revoked share or change its original revocation timestamp.
            if !dao::revoke(db, &receipt, &entry.id, &jiff::Timestamp::now().to_string()).await?
                && !dao::revoked(db, &receipt, &entry.id).await?
            {
                return Err(DENIED);
            }
            Ok(json!({"share_id":receipt}))
        }
        _ => Err(BAD),
    }
}

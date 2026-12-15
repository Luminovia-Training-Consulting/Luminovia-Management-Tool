use super::*;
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
        let row:Option<(i32,bool,bool)>=sqlx::query_as("select state_revision::int,archived_at is not null,deleted_at is not null from private.path_port_entries where id=$1::text::uuid for update")
 .bind(&id).fetch_optional(&mut *db).await?;
        let (state, archived, deleted) = row.unwrap_or_default();
        let latest=super::super::ordered_rows::latest(db,sqlx::query("select revision::int from private.path_port_revisions where entry_id=$1::text::uuid").bind(&id),"revision").await?;
        let (revision, title, body, reflection): (i32, String, String, String) = if let Some(row) =
            latest
        {
            sqlx::query_as("select revision::int,title,body,reflection::text from private.path_port_revisions where entry_id=$1::text::uuid and revision=$2")
                .bind(&id).bind(row.try_get::<i32,_>("revision")?).fetch_optional(db).await?.ok_or(STALE)?
        } else {
            (0, String::new(), String::new(), "{}".into())
        };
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
            sqlx::query("delete from private.path_port_revisions where entry_id=$1::text::uuid")
                .bind(&self.id)
                .execute(&mut *db)
                .await?;
            sqlx::query("update private.path_port_entries set deleted_at=$3::text::timestamptz,archived_at=null,state_revision=$2 where id=$1::text::uuid").bind(&self.id).bind(state+1).bind(&changed_at).execute(db).await?;
            return Ok(json!({"deleted":true}));
        }
        if archive && !self.archived {
            sqlx::query("update private.path_port_entries set archived_at=$3::text::timestamptz,state_revision=$2 where id=$1::text::uuid").bind(&self.id).bind(state+1).bind(&changed_at).execute(&mut *db).await?;
            sqlx::query("update private.path_port_shares set revoked_at=$2::text::timestamptz where entry_id=$1::text::uuid and revoked_at is null").bind(&self.id).bind(&changed_at).execute(db).await?;
        } else if !archive && self.archived {
            sqlx::query("update private.path_port_entries set archived_at=null,state_revision=$2 where id=$1::text::uuid").bind(&self.id).bind(state+1).execute(db).await?;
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
            if crate::invoice_repository::quota::reached(
                db,
                sqlx::query("select 1 from private.paths_entries limit 1 offset $1"),
                MAX_ENTRIES,
            )
            .await?
            {
                return Err(BAD);
            }
            let insert=sqlx::query("insert into private.path_port_entries(id,owner_id) values($1::text::uuid,auth.uid())").bind(&self.id).execute(&mut *db).await;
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
        if link {
            sqlx::query("select id from private.paths_files where id=$1::text::uuid and owner_id=auth.uid()").bind(&file).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        }
        let versions:Vec<String>=sqlx::query_scalar("select version_id::text from private.path_port_evidence where entry_id=$1::text::uuid and revision=$2")
 .bind(&self.id).bind(self.revision).fetch_all(&mut *db).await?;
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
        sqlx::query("insert into private.path_port_revisions(entry_id,revision,title,body,reflection) values($1::text::uuid,$2,$3,$4,$5::text::jsonb)")
 .bind(&self.id).bind(next).bind(&self.title).bind(&self.body).bind(self.reflection.to_string()).execute(&mut *db).await?;
        sqlx::query("insert into private.path_port_evidence(entry_id,revision,version_id) select entry_id,$3,version_id from private.path_port_evidence where entry_id=$1::text::uuid and revision=$2 and version_id is distinct from $4::text::uuid")
 .bind(&self.id).bind(self.revision).bind(next).bind(change.as_ref().map(|(key,_)|key.as_str())).execute(&mut *db).await?;
        if let Some((file, true)) = change {
            sqlx::query("insert into private.path_port_evidence(entry_id,revision,version_id) values($1::text::uuid,$2,$3::text::uuid)").bind(&self.id).bind(next).bind(file).execute(db).await?;
        }
        Ok(json!({"revision":next}))
    }
    async fn share(&self, db: &mut PgConnection, data: &Value, expected: i32) -> Result<Value> {
        fields(data, &["course_id", "teacher_id"])?;
        let run = id(string(data, "course_id")?)?;
        let teacher = id(string(data, "teacher_id")?)?;
        sqlx::query("select l.run from private.paths_learners l join private.paths_teachers t using(run)
 where l.learner=auth.uid() and t.teacher<>auth.uid() and l.run=$1::text::uuid and t.teacher=$2::text::uuid")
 .bind(&run).bind(&teacher).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        if self.revision != expected {
            return Err(STALE);
        }
        let existing:Option<String>=sqlx::query_scalar("select id::text from private.path_port_shares where entry_id=$1::text::uuid and revision=$2 and course_id=$3::text::uuid and teacher_id=$4::text::uuid and revoked_at is null")
 .bind(&self.id).bind(expected).bind(&run).bind(&teacher).fetch_optional(&mut *db).await?;
        if let Some(key) = existing {
            return Ok(json!({"share_id":key}));
        }
        const MAX_SHARES: i64 = 40;
        if crate::invoice_repository::quota::reached(db, sqlx::query(
            "select 1 from private.path_port_shares where entry_id=$1::text::uuid limit 1 offset $2",
        )
        .bind(&self.id), MAX_SHARES).await? {
            return Err(BAD);
        }
        let key:String=sqlx::query_scalar("insert into private.path_port_shares(entry_id,revision,course_id,teacher_id) values($1::text::uuid,$2,$3::text::uuid,$4::text::uuid) returning id::text")
 .bind(&self.id).bind(expected).bind(run).bind(teacher).fetch_one(db).await?;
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
    sqlx::query("select id from private.paths_course_access where premium")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.path_lock_profile where id=auth.uid() for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('learning-portfolio:'||$1,0))")
        .bind(who)
        .execute(&mut *db)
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
            let updated = sqlx::query(
                "update private.path_port_shares set revoked_at=$3::text::timestamptz
                where id=$1::text::uuid and entry_id=$2::text::uuid and revoked_at is null",
            )
            .bind(&receipt)
            .bind(&entry.id)
            .bind(jiff::Timestamp::now().to_string())
            .execute(&mut *db)
            .await?;
            if updated.rows_affected() == 0 {
                sqlx::query("select id from private.path_port_shares where id=$1::text::uuid and entry_id=$2::text::uuid and revoked_at is not null")
                    .bind(&receipt).bind(&entry.id).fetch_optional(db).await?.ok_or(DENIED)?;
            }
            Ok(json!({"share_id":receipt}))
        }
        _ => Err(BAD),
    }
}

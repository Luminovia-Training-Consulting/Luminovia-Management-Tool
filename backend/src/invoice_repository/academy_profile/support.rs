//! Support grants deliberately expose only an installation or course diagnostic.
use super::{BAD, CONFLICT, DENIED, INVALID, Result, context, lock, uuid};
use crate::invoice_repository::period::{stamp, utc};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Command {
    p_action: String,
    #[serde(default = "empty")]
    p_payload: Value,
}

fn empty() -> Value {
    json!({})
}

struct Subject {
    id: String,
    installation: String,
    edition: String,
    email: Option<String>,
    release: Option<String>,
    admin: bool,
    recipient: bool,
    licensed: bool,
}

impl Subject {
    async fn read(db: &mut PgConnection) -> Result<Self> {
        let row = sqlx::query("select id::text,installation_id::text,edition,email,release,local_admin,recipient,licensed from private.academy_support_actor")
            .fetch_optional(db).await?.ok_or(DENIED)?;
        Ok(Self {
            id: row.try_get("id")?,
            installation: row.try_get("installation_id")?,
            edition: row.try_get("edition")?,
            email: row.try_get("email")?,
            release: row.try_get("release")?,
            admin: row.try_get("local_admin")?,
            recipient: row.try_get("recipient")?,
            licensed: row.try_get("licensed")?,
        })
    }

    fn decision(&self, action: &str, grant: &str) -> Value {
        json!({"action":action,"installation_id":self.installation,"id":grant})
    }
}

struct Grant {
    id: String,
    recipient: String,
    email: String,
    granted_by: String,
    scope: String,
    course: Option<String>,
    purpose: String,
    duration: i32,
    granted: Timestamp,
    expires: Timestamp,
    revoked: Option<Timestamp>,
    revoked_by: Option<String>,
}

impl Grant {
    fn from_row(row: &PgRow) -> Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            recipient: row.try_get("grantee_id")?,
            email: row.try_get("grantee_email")?,
            granted_by: row.try_get("granted_by")?,
            scope: row.try_get("scope")?,
            course: row.try_get("course_id")?,
            purpose: row.try_get("purpose")?,
            duration: row.try_get("duration_minutes")?,
            granted: stamp(row.try_get("granted_at")?)?,
            expires: stamp(row.try_get("expires_at")?)?,
            revoked: row
                .try_get::<Option<&str>, _>("revoked_at")?
                .map(stamp)
                .transpose()?,
            revoked_by: row.try_get("revoked_by")?,
        })
    }

    fn summary(&self, now: Timestamp) -> Value {
        let status = if self.revoked.is_some() {
            "revoked"
        } else if self.expires <= now {
            "expired"
        } else {
            "active"
        };
        json!({
            "id":self.id,"grantee_id":self.recipient,"grantee_email":self.email,"granted_by":self.granted_by,
            "scope":self.scope,"course_id":self.course,"purpose":self.purpose,
            "granted_at":utc(self.granted),"expires_at":utc(self.expires),
            "revoked_by":self.revoked_by,"revoked_at":self.revoked.map(utc),"status":status,
        })
    }
}

async fn clock(db: &mut PgConnection) -> Result<Timestamp> {
    let value: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(db)
        .await?;
    stamp(&value)
}

pub(super) async fn execute(db: &mut PgConnection, input: Command) -> Result<Value> {
    let subject = Subject::read(db).await?;
    let payload = input.p_payload.as_object().ok_or(BAD)?;
    let action = input.p_action.as_str();
    if !matches!(action, "list" | "grant" | "revoke" | "audit" | "read") {
        return Err(BAD);
    }
    context(db, "luminovia.support_action", action).await?;
    if action == "list" {
        if !payload.is_empty() {
            return Err(BAD);
        }
        return list(db, subject).await;
    }
    let id = uuid(payload.get("id").and_then(Value::as_str).ok_or(BAD)?)?;
    context(db, "luminovia.support_grant", &id).await?;
    if action == "grant" {
        return grant(db, &id, input.p_payload).await;
    }
    if payload.len() != 1 {
        return Err(BAD);
    }
    if action == "revoke" {
        return revoke(db, &id).await;
    }
    if action == "read" {
        lock_licence(db).await?;
    }
    let row = sqlx::query(
        "select id::text,grantee_id::text,grantee_email,granted_by::text,scope,course_id::text,
        purpose,duration_minutes,granted_at::text,expires_at::text,revoked_at::text,revoked_by::text
        from private.academy_support_lock_grant for share",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let grant = Grant::from_row(&row)?;
    let now = clock(db).await?;
    if action == "audit" {
        return audit(db, subject, grant, now).await;
    }
    let subject = Subject::read(db).await?;
    read(db, subject, grant, now).await
}

async fn list(db: &mut PgConnection, subject: Subject) -> Result<Value> {
    let now: String = sqlx::query_scalar("select statement_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    let now = stamp(&now)?;
    let grants = sqlx::query("select g.id::text,g.grantee_id::text,g.grantee_email,g.granted_by::text,g.scope,g.course_id::text,
        g.purpose,g.duration_minutes,g.granted_at::text,g.expires_at::text,g.revoked_at::text,g.revoked_by::text
        from private.academy_support_visible g order by g.granted_at desc,g.id limit 100")
        .fetch_all(db).await?.iter()
        .map(|row| Grant::from_row(row).map(|grant| grant.summary(now)))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "action":"list","installation_id":subject.installation,
        "can_manage":subject.admin,"can_issue":subject.admin && subject.licensed,
        "can_read":!subject.admin && subject.licensed,"grants":grants,
    }))
}

async fn lock_licence(db: &mut PgConnection) -> Result<()> {
    lock(
        db,
        "select installation_id from private.academy_support_lock_installation for share",
    )
    .await
}

async fn lock_admin(db: &mut PgConnection) -> Result<Subject> {
    lock(
        db,
        "select id from private.academy_support_lock_profile for share",
    )
    .await?;
    sqlx::query("select role from private.academy_support_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    let subject = Subject::read(db).await?;
    subject.admin.then_some(subject).ok_or(DENIED)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    id: String,
    recipient_email: String,
    scope: String,
    course_id: Option<String>,
    purpose: String,
    duration_minutes: Value,
}

async fn grant(db: &mut PgConnection, id: &str, payload: Value) -> Result<Value> {
    lock_licence(db).await?;
    let subject = lock_admin(db).await?;
    let form: Issue = serde_json::from_value(payload).map_err(|_| BAD)?;
    if !subject.licensed || uuid(&form.id)? != id {
        return Err(DENIED);
    }
    let scope = form.scope.as_str();
    let purpose = form.purpose.trim_matches(' ');
    let email = form.recipient_email.trim_matches(' ').to_lowercase();
    let course = form.course_id.as_deref().map(uuid).transpose()?;
    let wire = form.duration_minutes.to_string();
    let raw = form.duration_minutes.as_str().unwrap_or(&wire);
    let minutes: i32 = raw.parse().map_err(|_| BAD)?;
    if !matches!(scope, "installation" | "course")
        || (scope == "course") != course.is_some()
        || !(8..=240).contains(&purpose.chars().count())
        || purpose.chars().any(char::is_control)
        || !(3..=254).contains(&email.chars().count())
        || raw.len() > 4
        || !raw.bytes().all(|c| c.is_ascii_digit())
        || !(15..=1440).contains(&minutes)
    {
        return Err(BAD);
    }
    if let Some(course) = course.as_deref() {
        context(db, "luminovia.support_course", course).await?;
        sqlx::query("select id from private.academy_support_course_facts")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    }
    context(db, "luminovia.support_recipient", &email).await?;
    let recipient: String =
        sqlx::query_scalar("select id::text from private.academy_support_recipient_lookup")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    let moment = clock(db).await?;
    let expires = moment
        .checked_add(jiff::SignedDuration::from_secs(i64::from(minutes) * 60))
        .map_err(|_| INVALID)?;
    sqlx::query("insert into private.academy_support_mutate_issue
        (id,installation_id,grantee_id,grantee_email,granted_by,scope,course_id,purpose,duration_minutes,granted_at,expires_at)
        values($1::text::uuid,$2::text::uuid,$3::text::uuid,$4,$5::text::uuid,$6,$7::text::uuid,$8,$9,$10::text::timestamptz,$11::text::timestamptz)
        on conflict do nothing")
        .bind(id).bind(&subject.installation).bind(&recipient).bind(&email).bind(&subject.id)
        .bind(scope).bind(&course).bind(purpose).bind(minutes).bind(utc(moment)).bind(utc(expires))
        .execute(&mut *db).await?;
    let row = sqlx::query(
        "select id::text,grantee_id::text,grantee_email,granted_by::text,scope,course_id::text,
        purpose,duration_minutes,granted_at::text,expires_at::text,revoked_at::text,revoked_by::text
        from private.academy_support_visible",
    )
    .fetch_optional(db)
    .await?
    .ok_or(CONFLICT)?;
    let existing = Grant::from_row(&row)?;
    if (
        existing.recipient.as_str(),
        existing.email.as_str(),
        existing.granted_by.as_str(),
        existing.scope.as_str(),
        existing.course.as_deref(),
        existing.purpose.as_str(),
        existing.duration,
    ) != (
        recipient.as_str(),
        email.as_str(),
        subject.id.as_str(),
        scope,
        course.as_deref(),
        purpose,
        minutes,
    ) {
        return Err(CONFLICT);
    }
    Ok(subject.decision("grant", id))
}

async fn revoke(db: &mut PgConnection, id: &str) -> Result<Value> {
    let subject = lock_admin(db).await?;
    lock(
        db,
        "select id from private.academy_support_mutate_revoke for update",
    )
    .await?;
    sqlx::query("update private.academy_support_mutate_revoke set revoked_at=clock_timestamp(),revoked_by=auth.uid()
        where revoked_at is null").execute(db).await?;
    Ok(subject.decision("revoke", id))
}

async fn audit(
    db: &mut PgConnection,
    subject: Subject,
    grant: Grant,
    now: Timestamp,
) -> Result<Value> {
    let mut events = vec![(grant.granted, 0_i64, "granted", Some(grant.granted_by))];
    if let Some(at) = grant.revoked {
        events.push((at, 0, "revoked", grant.revoked_by));
    }
    if grant.expires <= now && grant.revoked.is_none_or(|at| grant.expires <= at) {
        events.push((grant.expires, 0, "expired", None));
    }
    let reads = sqlx::query(
        "select id,actor_id::text,accessed_at::text from private.academy_support_audit_reads
          order by accessed_at desc,id desc limit 100",
    )
    .fetch_all(db)
    .await?;
    for row in reads {
        events.push((
            stamp(row.try_get("accessed_at")?)?,
            row.try_get("id")?,
            "read",
            Some(row.try_get("actor_id")?),
        ));
    }
    events.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    let mut reply = subject.decision("audit", &grant.id);
    reply["events"] = Value::Array(
        events
            .into_iter()
            .map(|(at, _, kind, actor)| json!({"kind":kind,"actor_id":actor,"at":utc(at)}))
            .collect(),
    );
    Ok(reply)
}

async fn read(
    db: &mut PgConnection,
    subject: Subject,
    grant: Grant,
    now: Timestamp,
) -> Result<Value> {
    if !subject.licensed
        || !subject.recipient
        || grant.recipient != subject.id
        || Some(grant.email.as_str()) != subject.email.as_deref()
        || grant.revoked.is_some()
        || grant.expires <= now
    {
        return Err(DENIED);
    }
    let diagnostic = match grant.scope.as_str() {
        "installation" => json!({
            "scope":"installation","edition":subject.edition,"release":subject.release.as_deref().ok_or(DENIED)?,"licence":"active",
        }),
        "course" => {
            let course = grant.course.as_deref().ok_or(DENIED)?;
            context(db, "luminovia.support_course", course).await?;
            let row = sqlx::query("select published from private.academy_support_course_facts")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
            let sessions = sqlx::query("select id from private.academy_support_sessions")
                .fetch_all(&mut *db)
                .await?;
            json!({"scope":"course","course_id":course,"published":row.try_get::<bool,_>("published")?,
                "session_count":sessions.len()})
        }
        _ => return Err(DENIED),
    };
    sqlx::query(
        "insert into private.academy_support_record_read(grant_id,actor_id,accessed_at)
        values($1::text::uuid,auth.uid(),$2::text::timestamptz)",
    )
    .bind(&grant.id)
    .bind(utc(now))
    .execute(db)
    .await?;
    let mut reply = subject.decision("read", &grant.id);
    reply["expires_at"] = json!(utc(grant.expires));
    reply["diagnostic"] = diagnostic;
    Ok(reply)
}

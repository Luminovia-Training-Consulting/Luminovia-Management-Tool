//! Support grants deliberately expose only an installation or course diagnostic.
use super::{BAD, CONFLICT, DENIED, Gate, INVALID, Result, context, lock, uuid};
use crate::invoice_repository::period::{stamp, utc};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademySupportAccessInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Command {
    p_action: String,
    #[serde(default = "empty")]
    #[cfg_attr(
        feature = "ts-bindings",
        ts(
            type = "AcademySupportGrant | { id: string } | Record<string, never>",
            optional
        )
    )]
    p_payload: Value,
}

mod dao;
pub use dao::support_grant_signatures;

fn empty() -> Value {
    json!({})
}

#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademySupportSubject"))]
pub(crate) struct Subject {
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
        dao::subject(db).await?.ok_or(DENIED)
    }

    fn decision(&self, action: &str, grant: &str) -> Value {
        json!({"action":action,"installation_id":self.installation,"id":grant})
    }
}

#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademySupportGrant"))]
pub(crate) struct Grant {
    id: String,
    recipient: String,
    email: String,
    granted_by: String,
    scope: String,
    course: Option<String>,
    purpose: String,
    duration: i32,
    #[cfg_attr(feature = "ts-bindings", ts(type = "string"))]
    granted: Timestamp,
    #[cfg_attr(feature = "ts-bindings", ts(type = "string"))]
    expires: Timestamp,
    #[cfg_attr(feature = "ts-bindings", ts(type = "string | null"))]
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
    let row = dao::lock_grant(db).await?.ok_or(DENIED)?;
    let grant = Grant::from_row(&row)?;
    let now = Timestamp::now();
    if action == "audit" {
        return audit(db, subject, grant, now).await;
    }
    let subject = Subject::read(db).await?;
    read(db, subject, grant, now).await
}

async fn list(db: &mut PgConnection, subject: Subject) -> Result<Value> {
    let now = jiff::Timestamp::now();
    let grants = dao::grants(db)
        .await?
        .iter()
        .map(|row| Grant::from_row(row).map(|grant| grant.summary(now)))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "action":"list","installation_id":subject.installation,
        "can_manage":subject.admin,"can_issue":subject.admin && subject.licensed,
        "can_read":!subject.admin && subject.licensed,"grants":grants,
    }))
}

async fn lock_licence(db: &mut PgConnection) -> Result<()> {
    lock(db, Gate::SupportInstallation).await
}

async fn lock_admin(db: &mut PgConnection) -> Result<Subject> {
    lock(db, Gate::SupportProfile).await?;
    dao::lock_roles(db).await?;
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
        if !dao::course_exists(db).await? {
            return Err(BAD);
        }
    }
    context(db, "luminovia.support_recipient", &email).await?;
    let recipient = dao::recipient(db).await?.ok_or(BAD)?;
    let moment = Timestamp::now();
    let expires = moment
        .checked_add(jiff::SignedDuration::from_secs(i64::from(minutes) * 60))
        .map_err(|_| INVALID)?;
    dao::issue(
        db,
        dao::Issue {
            id,
            installation: &subject.installation,
            actor: &subject.id,
            recipient: &recipient,
            email: &email,
            scope,
            course: course.as_deref(),
            purpose,
            minutes,
            now: utc(moment),
            expires: utc(expires),
        },
    )
    .await?;
    let row = dao::prior(db).await?.ok_or(CONFLICT)?;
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
    lock(db, Gate::SupportRevocation).await?;
    dao::revoke(db, crate::invoice_repository::period::write_time()).await?;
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
    for (id, actor, at) in dao::reads(db).await? {
        events.push((stamp(&at)?, id, "read", Some(actor)));
    }
    events.sort_by_key(|a| std::cmp::Reverse((a.0, a.1)));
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
            let published = dao::published(db).await?.ok_or(DENIED)?;
            let session_count = crate::invoice_repository::academy::session_count(db).await?;
            json!({"scope":"course","course_id":course,"published":published,
                "session_count":session_count})
        }
        _ => return Err(DENIED),
    };
    dao::record_read(db, &grant.id, utc(now)).await?;
    let mut reply = subject.decision("read", &grant.id);
    reply["expires_at"] = json!(utc(grant.expires));
    reply["diagnostic"] = diagnostic;
    Ok(reply)
}

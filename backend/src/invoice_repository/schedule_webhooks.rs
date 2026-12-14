//! Course visibility and timetable effects are committed with their source write.
use super::ReadError;
use sqlx::PgConnection;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) enum Notice {
    Cancel,
    Publish,
    Update,
    Schedule,
    TemplateTitle,
}

impl Notice {
    fn name(self) -> &'static str {
        match self {
            Self::Cancel => "cancel",
            Self::Publish => "course.published",
            Self::Update => "course.updated",
            Self::Schedule => "course.schedule_changed",
            Self::TemplateTitle => "template_title",
        }
    }
    fn delivery(self) -> &'static str {
        match self {
            Self::TemplateTitle => Self::Update.name(),
            other => other.name(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Write {
    Run,
    Sessions,
    Template,
}

pub(super) async fn arm(db: &mut PgConnection, write: Write) -> Result<(), ReadError> {
    let kind = match write {
        Write::Run => "run",
        Write::Sessions => "sessions",
        Write::Template => "template",
    };
    sqlx::query("select set_config('luminovia.schedule_hook_write',$1,true)")
        .bind(kind)
        .execute(db)
        .await?;
    Ok(())
}

/// Each (run, event) receives one random identifier, shared by all eligible
/// subscriptions. Concrete run changes need no additional database read.
/// Only template edits need a lookup to expand the authorised course set.
async fn enqueue(db: &mut PgConnection, changes: &[(&str, Notice)]) -> Result<(), ReadError> {
    let mut events = BTreeSet::new();
    let mut templates = false;
    for &(target, action) in changes {
        match action {
            Notice::Cancel => continue,
            Notice::TemplateTitle => templates = true,
            other => {
                events.insert((target.to_ascii_lowercase(), other.delivery()));
            }
        }
    }
    if templates {
        let event = Notice::TemplateTitle.delivery();
        let runs=super::period::bounded(sqlx::query_scalar::<_, String>(
            "select distinct course_id::text from private.schedule_hook_recipients where event_type=$1 limit 50001")
            .bind(event).fetch_all(&mut *db).await?)?;
        events.extend(runs.into_iter().map(|id| (id, event)));
    }
    let mut ids = Vec::with_capacity(events.len());
    let mut runs = Vec::with_capacity(events.len());
    let mut kinds = Vec::with_capacity(events.len());
    for (run, kind) in events {
        ids.push(super::request_keys::fresh()?);
        runs.push(run);
        kinds.push(kind);
    }
    // Re-evaluate issuer, release and subscriber permissions in the final
    // statement. A new, unrecognised template target must abort via the
    // event_id NOT NULL constraint rather than be silently omitted.
    sqlx::query(
        "insert into private.schedule_hook_queue(event_id,subscription_id,course_id,event_type,academy_release_commit)
         select e.id,s.subscription_id,s.course_id,s.event_type,s.academy_release
         from private.schedule_hook_recipients s
         left join unnest($1::text[]::uuid[], $2::text[]::uuid[], $3::text[]) e(id,course_id,event_type)
           on e.course_id=s.course_id and e.event_type=s.event_type
         order by s.course_id,s.event_type,s.subscription_id
         on conflict do nothing")
         .bind(ids).bind(runs).bind(kinds).execute(db).await?;
    Ok(())
}

pub(super) fn visibility(
    before_published: bool,
    before_archived: bool,
    published: bool,
    archived: bool,
) -> Option<Notice> {
    if !published || archived {
        Some(Notice::Cancel)
    } else if !before_published || before_archived {
        Some(Notice::Publish)
    } else {
        None
    }
}

pub(super) async fn finish_one(
    db: &mut PgConnection,
    run: &str,
    notice: Option<Notice>,
) -> Result<(), ReadError> {
    if let Some(notice) = notice {
        finish(db, &[(run, notice)]).await
    } else {
        finish(db, &[]).await
    }
}

pub(super) async fn finish(
    db: &mut PgConnection,
    changes: &[(&str, Notice)],
) -> Result<(), ReadError> {
    // Keep the initiating action separate from the event sent to subscribers.
    // A template update may affect several runs. Expand it only in the
    // caller's authorised run set, never to an arbitrary target.
    let requests: Vec<_> = changes
        .iter()
        .map(|&(target, source)| (target, source.name(), source.delivery()))
        .collect();
    let wire = serde_json::to_string(&requests).map_err(|_| ReadError::BadRequest)?;
    sqlx::query(
        "select set_config('luminovia.schedule_hook_write','',true),
         set_config('luminovia.schedule_hook_events',$1,true)",
    )
    .bind(wire)
    .execute(&mut *db)
    .await?;
    if changes
        .iter()
        .any(|(_, event)| matches!(event, Notice::Cancel))
    {
        sqlx::query(
            "update private.schedule_hook_cancellations
             set state='cancelled',lease_token=null where state='pending'",
        )
        .execute(&mut *db)
        .await?;
    }
    if changes
        .iter()
        .any(|(_, event)| !matches!(event, Notice::Cancel))
    {
        enqueue(db, changes).await?;
    }
    if !changes.is_empty() {
        sqlx::query("select set_config('luminovia.schedule_hook_events','',true)")
            .execute(db)
            .await?;
    }
    Ok(())
}

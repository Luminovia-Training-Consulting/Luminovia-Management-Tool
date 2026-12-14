//! Course visibility and timetable effects are committed with their source write.
use super::ReadError;
use serde::Serialize;
use sqlx::PgConnection;

#[derive(Clone, Copy, Serialize)]
pub(super) enum Notice {
    #[serde(rename = "cancel")]
    Cancel,
    #[serde(rename = "course.published")]
    Publish,
    #[serde(rename = "course.updated")]
    Update,
    #[serde(rename = "course.schedule_changed")]
    Schedule,
    #[serde(rename = "template_title")]
    TemplateTitle,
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
        .map(|&(target, source)| {
            let event = match source {
                Notice::TemplateTitle => Notice::Update,
                other => other,
            };
            (target, source, event)
        })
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
        // A single event UUID is shared by its subscribers. The native unique
        // key still deduplicates all course changes within one transaction.
        sqlx::query(
            "with events as materialized (
              select gen_random_uuid() id, e.course_id,e.event_type,e.academy_release
              from (select distinct course_id,event_type,academy_release from private.schedule_hook_recipients) e
             )
             insert into private.schedule_hook_queue(event_id,subscription_id,course_id,event_type,academy_release_commit)
             select e.id,s.subscription_id,e.course_id,e.event_type,e.academy_release
             from events e join private.schedule_hook_recipients s using(course_id,event_type)
             on conflict do nothing",
        )
        .execute(&mut *db)
        .await?;
    }
    if !changes.is_empty() {
        sqlx::query("select set_config('luminovia.schedule_hook_events','',true)")
            .execute(db)
            .await?;
    }
    Ok(())
}

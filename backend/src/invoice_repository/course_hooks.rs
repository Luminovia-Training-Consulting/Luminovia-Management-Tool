//! Course milestones belong to the same transaction as the command. No URL,
//! signing key or message content crosses this boundary.
use super::ReadError;
use sqlx::{PgConnection, Row};

#[derive(Clone, Copy)]
pub(super) enum Milestone {
    Assigned,
    Released,
    Enrolment,
    ExamDocument,
    ExamSetting,
    TextExam,
    Attendance,
    Completion,
    Material,
}
#[must_use]
pub(super) struct Pending(Option<Milestone>);
impl Milestone {
    fn source(self) -> &'static str {
        match self {
            Self::Assigned => "assigned",
            Self::Released => "released",
            Self::Enrolment => "enrolment",
            Self::ExamDocument => "exam_document",
            Self::ExamSetting => "exam_setting",
            Self::TextExam => "text_exam",
            Self::Attendance => "attendance",
            Self::Completion => "completion",
            Self::Material => "material",
        }
    }

    fn event(self) -> &'static str {
        match self {
            Self::Assigned | Self::Released => "course.assignment_changed",
            Self::Enrolment => "course.enrolment_changed",
            Self::ExamDocument | Self::ExamSetting | Self::TextExam => "course.exam_published",
            Self::Attendance => "course.attendance_changed",
            Self::Completion => "course.completion_changed",
            Self::Material => "course.material_published",
        }
    }

    // Call only after locking and comparing the previous row. An unmarked
    // operation continues through the installed trigger, including no-ops.
    pub(super) async fn arm(
        self,
        db: &mut PgConnection,
        changed: bool,
    ) -> Result<Pending, ReadError> {
        if changed {
            sqlx::query("select set_config('luminovia.milestone_write',$1,true)")
                .bind(self.source())
                .execute(db)
                .await?;
        }
        Ok(Pending(changed.then_some(self)))
    }
}

impl Pending {
    pub(super) async fn finish(self, db: &mut PgConnection, key: &str) -> Result<(), ReadError> {
        let Some(kind) = self.0 else { return Ok(()) };
        // Clear the write marker before any other commands. The source view
        // independently verifies the row, the source command and the transaction.
        sqlx::query("select set_config('luminovia.milestone_write','',true),
            set_config('luminovia.milestone_kind',$1,true),
            set_config('luminovia.milestone_key',case when $1='released' then current_setting('luminovia.release_id',true) else $2 end,true),
            set_config('luminovia.milestone_event',gen_random_uuid()::text,true)")
            .bind(kind.source()).bind(key).execute(&mut *db).await?;
        enqueue(db, kind).await?;
        sqlx::query("select set_config('luminovia.milestone_kind','',true),set_config('luminovia.milestone_key','',true),
            set_config('luminovia.milestone_event','',true)").execute(db).await?;
        Ok(())
    }
}

async fn enqueue(db: &mut PgConnection, kind: Milestone) -> Result<(), ReadError> {
    let Some(row) = sqlx::query(
        "select course_id::text, internal, standard_only, installed_release,
         enabled,activation,webhook_access_epoch,version,audience,clean,required
         from private.course_hook_source",
    )
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(());
    };
    let internal: bool = row.try_get("internal")?;
    let allowed = match kind {
        Milestone::ExamDocument | Milestone::ExamSetting => {
            row.try_get::<bool, _>("required")? && row.try_get::<bool, _>("clean")?
        }
        Milestone::Material => {
            row.try_get::<bool, _>("clean")?
                && match row.try_get::<&str, _>("audience")? {
                    "all" | "client" => true,
                    "participants" => !internal,
                    _ => false,
                }
        }
        _ => true,
    };
    if !allowed {
        return Ok(());
    }
    let premium = !matches!(kind, Milestone::Assigned | Milestone::Released);
    let mut epoch = None;
    let mut release = None;
    if internal {
        if premium {
            if row.try_get::<Option<bool>, _>("enabled")? != Some(true)
                || row.try_get::<Option<bool>, _>("activation")? != Some(true)
            {
                return Ok(());
            }
            epoch = Some(
                row.try_get::<Option<i32>, _>("webhook_access_epoch")?
                    .unwrap_or(row.try_get::<i32, _>("version")?),
            );
        }
    } else {
        if row.try_get::<bool, _>("standard_only")?
            && matches!(
                kind,
                Milestone::ExamDocument
                    | Milestone::ExamSetting
                    | Milestone::TextExam
                    | Milestone::Completion
            )
        {
            return Ok(());
        }
        release = Some(row.try_get::<&str, _>("installed_release")?);
    }
    // One UUID per event, shared across subscriptions. The table's unique
    // source_transaction key collapses repeated changes and legacy side effects.
    sqlx::query("insert into private.course_hook_queue(event_id,subscription_id,course_id,event_type,premium_version,academy_release_commit)
        select current_setting('luminovia.milestone_event')::uuid,id,$1::text::uuid,$2,$3,$4
        from private.course_hook_recipients where not $5 or premium_events on conflict do nothing")
        .bind(row.try_get::<&str,_>("course_id")?).bind(kind.event()).bind(epoch).bind(release).bind(premium)
        .execute(db).await?;
    Ok(())
}

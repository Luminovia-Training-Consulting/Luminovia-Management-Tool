use super::super::{LIMIT, PgConnection, PgRow, ReadError, bounded};

async fn selected(
    db: &mut PgConnection,
    q: &'static str,
    ids: &[String],
) -> Result<Vec<PgRow>, ReadError> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    bounded(sqlx::query(q).bind(ids).bind(LIMIT).fetch_all(db).await?)
}

pub(super) enum Input {
    Settings,
    Contacts,
    Overrides,
    Prepared,
    AccessChecks,
    Outlines,
    StaffSlots,
    Exams,
}
impl Input {
    pub(super) async fn load(
        self,
        db: &mut PgConnection,
        ids: &[String],
    ) -> Result<Vec<PgRow>, ReadError> {
        let statement = match self {
            Self::Settings => READ_SETTINGS,
            Self::Contacts => READ_CONTACTS,
            Self::Overrides => READ_OVERRIDES,
            Self::Prepared => READ_PREPARED,
            Self::AccessChecks => READ_ACCESS_CHECKS,
            Self::Outlines => READ_OUTLINES,
            Self::StaffSlots => READ_STAFF_SLOTS,
            Self::Exams => crate::invoice_repository::exam_papers::TRAINING,
        };
        selected(db, statement, ids).await
    }
}
const READ_SETTINGS:&str="select run_id::text,time_zone,venue,delivery_type,preparation_deadline::text,meeting_url,confirmed_schedule,confirmed_staffing,
 company_platform,url,defaults::text,overrides_enabled,required,without_exam_version,version,written,timed
 from private.training_exam_settings where run_id=any($1::text[]::uuid[]) limit $2";
const READ_CONTACTS: &str = "select run_id::text,id::text,name,email,phone,own_id::text,configured::text,default_id::text from private.training_contacts where run_id=any($1::text[]::uuid[]) limit $2";
const READ_OVERRIDES: &str = "select run_id::text,id::text,config::text from private.training_overrides where run_id=any($1::text[]::uuid[]) limit $2";
const READ_PREPARED: &str = "select run_id::text,lecturer_id::text,teaching_day::text,schedule_key from private.training_prepared where run_id=any($1::text[]::uuid[]) limit $2";
const READ_ACCESS_CHECKS: &str = "select run_id::text,lecturer_id::text,access_key from private.training_access_checks where run_id=any($1::text[]::uuid[]) limit $2";
const READ_OUTLINES: &str = "select run_id::text,lecturer_id::text from private.training_outlines where run_id=any($1::text[]::uuid[]) limit $2";
const READ_STAFF_SLOTS: &str = "select run_id::text,job_id::text,starts_at::text,ends_at::text,course_session_id::text from private.training_staff_slots where run_id=any($1::text[]::uuid[]) limit $2";

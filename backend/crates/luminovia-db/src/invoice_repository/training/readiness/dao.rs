use super::super::{LIMIT, PgConnection, PgRow, ReadError, bounded};

use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::Query;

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
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let (table, columns): (_, &[(&str, bool)]) = match self {
            Self::Settings => (
                "training_exam_settings",
                &[
                    ("run_id", true),
                    ("time_zone", false),
                    ("venue", false),
                    ("delivery_type", false),
                    ("preparation_deadline", true),
                    ("meeting_url", false),
                    ("confirmed_schedule", false),
                    ("confirmed_staffing", false),
                    ("company_platform", false),
                    ("url", false),
                    ("defaults", true),
                    ("overrides_enabled", false),
                    ("required", false),
                    ("without_exam_version", false),
                    ("version", false),
                    ("written", false),
                    ("timed", false),
                ],
            ),
            Self::Contacts => (
                "training_contacts",
                &[
                    ("run_id", true),
                    ("id", true),
                    ("name", false),
                    ("email", false),
                    ("phone", false),
                    ("own_id", true),
                    ("configured", true),
                    ("default_id", true),
                ],
            ),
            Self::Overrides => (
                "training_overrides",
                &[("run_id", true), ("id", true), ("config", true)],
            ),
            Self::Prepared => (
                "training_prepared",
                &[
                    ("run_id", true),
                    ("lecturer_id", true),
                    ("teaching_day", true),
                    ("schedule_key", false),
                ],
            ),
            Self::AccessChecks => (
                "training_access_checks",
                &[
                    ("run_id", true),
                    ("lecturer_id", true),
                    ("access_key", false),
                ],
            ),
            Self::Outlines => (
                "training_outlines",
                &[("run_id", true), ("lecturer_id", true)],
            ),
            Self::StaffSlots => (
                "training_staff_slots",
                &[
                    ("run_id", true),
                    ("job_id", true),
                    ("starts_at", true),
                    ("ends_at", true),
                    ("course_session_id", true),
                ],
            ),
            Self::Exams => {
                use crate::invoice_repository::exam_papers::{Scope, dao};
                return bounded(dao::rows(db, Scope::Training, ids, LIMIT as u64).await?);
            }
        };
        let mut query = Query::select();
        for &(column, cast) in columns {
            if cast {
                query.expr_as(text(column), column);
            } else {
                query.column(column);
            }
        }
        let (sql, args) = statement(
            query
                .from(("private", table))
                .and_where(uuid_set("run_id", ids))
                .limit(LIMIT as u64),
        );
        bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
    }
}

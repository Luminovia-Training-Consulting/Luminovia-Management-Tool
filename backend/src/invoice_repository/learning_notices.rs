//! Notifications for committed LMS writes. Recipient facts and the write view
//! are pinned to the same course, operation and mutation within the transaction.
use super::ReadError;
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;

#[derive(Clone, Copy)]
pub(super) enum Notice<'a> {
    Preparation(&'a str),
    Question,
    Answer(&'a str),
    Resource {
        version: &'a str,
        audience: &'a str,
    },
    Quiz(i32),
    Attendance {
        session: &'a str,
        learner: &'a str,
    },
    CompletionIssued,
    CompletionRevoked(&'a str),
    Weighted {
        learner: &'a str,
        revision: i32,
    },
    TextExam {
        learner: &'a str,
        exam_revision: i32,
        revision: i32,
    },
    Enrolment(&'a str),
    Assignment(&'a str),
}

impl Notice<'_> {
    fn kind(self) -> &'static str {
        match self {
            Self::Preparation(..) => "course_preparation_updated",
            Self::Question => "course_question",
            Self::Answer(..) => "course_answer",
            Self::Resource { .. } => "course_resource_shared",
            Self::Quiz(..) => "course_quiz_published",
            Self::Attendance { .. } => "course_attendance_updated",
            Self::CompletionIssued => "course_completion_issued",
            Self::CompletionRevoked(..) => "course_completion_revoked",
            Self::Weighted { .. } => "course_weighted_grade_released",
            Self::TextExam { .. } => "course_text_exam_graded",
            Self::Enrolment(..) => "academy_course_enrolled",
            Self::Assignment(..) => "course_assignment_published",
        }
    }

    pub(super) async fn arm(self, db: &mut PgConnection, run: &str) -> Result<()> {
        let (row, person, revision, qualifier) = match self {
            Self::Preparation(id)
            | Self::Answer(id)
            | Self::CompletionRevoked(id)
            | Self::Assignment(id) => (id, "", None, String::new()),
            Self::Quiz(version) => ("", "", Some(version), String::new()),
            Self::Attendance { session, learner } => (session, learner, None, String::new()),
            Self::Enrolment(person) => ("", person, None, String::new()),
            Self::Weighted { learner, revision } => ("", learner, Some(revision), String::new()),
            Self::TextExam {
                learner,
                exam_revision,
                revision,
            } => ("", learner, Some(revision), exam_revision.to_string()),
            Self::Resource { version, audience } => (version, "", None, audience.to_owned()),
            Self::CompletionIssued | Self::Question => ("", "", None, String::new()),
        };
        sqlx::query("select set_config('luminovia.learning_notice_kind',$1,true),set_config('luminovia.learning_notice_run',$2,true),
         set_config('luminovia.learning_notice_row',$3,true),set_config('luminovia.learning_notice_person',$4,true),
         set_config('luminovia.learning_notice_revision',$5,true),set_config('luminovia.learning_notice_qualifier',$6,true),
         set_config('luminovia.learning_notice_resource','',true)")
            .bind(self.kind()).bind(run).bind(row).bind(person)
            .bind(revision.map(|v|v.to_string()).unwrap_or_default()).bind(qualifier)
            .execute(db).await?;
        Ok(())
    }

    pub(super) async fn emit(self, db: &mut PgConnection, resource: &str) -> Result<()> {
        sqlx::query("select set_config('luminovia.learning_notice_resource',$1,true)")
            .bind(resource)
            .execute(&mut *db)
            .await?;
        if super::notice_policy::optional(self.kind()) {
            let selected =
                super::notice_policy::recipients(db, "learning", self.kind(), resource, &[])
                    .await?;
            if !selected.is_empty() {
                sqlx::query("insert into private.learning_notice_write(user_id,kind,resource_id)
                select user_id,kind,resource_id from private.learning_notice_recipients where user_id=any($1::text[]::uuid[])
                on conflict(user_id,kind,resource_id) do update set read_at=null,created_at=$2::text::timestamptz")
                .bind(&selected).bind(jiff::Timestamp::now().to_string()).execute(&mut *db).await?;
            }
            return super::notice_policy::finish(db).await;
        }
        let statement = if matches!(self, Self::Assignment(..)) {
            sqlx::query("insert into private.learning_notice_write(user_id,kind,resource_id)
             select user_id,kind,resource_id from private.learning_notice_recipients on conflict do nothing")
        } else {
            sqlx::query("insert into private.learning_notice_write(user_id,kind,resource_id)
             select user_id,kind,resource_id from private.learning_notice_recipients
             on conflict(user_id,kind,resource_id) do update set read_at=null,created_at=$1::text::timestamptz").bind(jiff::Timestamp::now().to_string())
        };
        statement.execute(db).await?;
        Ok(())
    }
}

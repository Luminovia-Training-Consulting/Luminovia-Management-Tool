//! Signed-in Academy operations. The reader views delimit the active actor's
//! visibility. This module owns validation, state transitions and wire responses.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use sqlx::{PgConnection, Row};

mod administration;
mod chat;
mod course_write;
mod courses;
mod instructors;
mod member_roles;
mod reporting;
pub(super) mod seat_revision;
pub(super) mod seats;
mod timetable;

type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;

/// Both projections return a target marker even when neither related row
/// exists. Losing permission mid-command must never look like an empty course.
async fn related_rows(
    db: &mut PgConnection,
    query: &'static str,
    names: [&str; 2],
) -> Result<[bool; 2]> {
    let mut rows = sqlx::query(query).fetch(db);
    let mut seen = [false; 3];
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let name: &str = row.try_get("kind")?;
        let index = ["target", names[0], names[1]]
            .iter()
            .position(|&s| s == name)
            .ok_or(INVALID)?;
        if std::mem::replace(&mut seen[index], true) {
            return Err(INVALID);
        }
    }
    if !seen[0] {
        return Err(DENIED);
    }
    Ok([seen[1], seen[2]])
}

/// Stream a constant per authorized session. Diagnostics never need session IDs.
pub(super) async fn session_count(db: &mut PgConnection, query: &'static str) -> Result<u64> {
    let mut rows = sqlx::query(query).fetch(db);
    let mut count = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        row?;
        count += 1;
    }
    Ok(count)
}

super::api_routes::api_routes! {
    ACADEMY_ROUTES,AcademyRequest,academy;
    Administration(Empty),"academy_administration",false,administration::read;
    MemberRoles(administration::Member),"academy_member_roles",false,administration::roles;
    SetManagement(administration::Delegation),"academy_set_management",true,administration::set_management;
    SetMemberActive(administration::Activation),"academy_set_member_active",true,administration::set_active;
    SetMemberRole(member_roles::Change),"academy_set_member_role",true,member_roles::change;
    LicenceReceipt(Empty),"academy_licence_receipt",false,administration::licence_receipt;
    CreateOrganisation(administration::Organisation),"academy_create_organisation",true,administration::create_organisation;
    ArchiveCourses(courses::Archive),"academy_course_archive_runs",false,courses::archive;
    DraftOptions(courses::Search),"academy_course_draft_options",false,courses::options;
    DraftSchedule(Course),"academy_draft_schedule",false,courses::schedule;
    CoursePublication(Course),"academy_course_publication",false,courses::publication;
    PublishCourse(course_write::Publish),"academy_publish_course",true,course_write::publish;
    SetCapacity(course_write::Capacity),"academy_set_course_capacity",true,course_write::capacity;
    SaveSchedule(course_write::Schedule),"academy_save_draft_schedule",true,course_write::schedule;
    InstructorCandidates(courses::CandidateSearch),"academy_course_instructor_candidates",false,courses::candidates;
    AssignInstructor(instructors::Assign),"academy_assign_course_instructor",true,instructors::assign;
    ReleaseInstructor(instructors::Release),"academy_release_course_instructor",true,instructors::release;
    BlockOrganisations(Empty),"academy_lecturer_block_organisations",false,courses::block_organisations;
    Timetable(timetable::Window),"academy_timetable",false,timetable::read;
    ParticipationReport(reporting::Page),"academy_course_participation_report",false,reporting::participation;
    EnsureCourseChat(chat::CourseRoom),"academy_ensure_course_chat",true,chat::open;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Course {
    p_course_id: Option<String>,
}

struct Actor {
    id: String,
    active_licence: bool,
    operational: bool,
    participant: bool,
    courses: bool,
    jobs: bool,
    administrator: bool,
    admin: bool,
}

impl Actor {
    async fn read(db: &mut PgConnection) -> Result<Self> {
        let row = sqlx::query(
            "select id::text,expires_at::text,
             operational,participant,courses,jobs,administrator,admin from private.academy_actor",
        )
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
        Ok(Self {
            id: row.try_get("id")?,
            active_licence: jiff::Timestamp::now()
                < super::period::stamp(row.try_get("expires_at")?)?,
            operational: row.try_get("operational")?,
            participant: row.try_get("participant")?,
            courses: row.try_get("courses")?,
            jobs: row.try_get("jobs")?,
            administrator: row.try_get("administrator")?,
            admin: row.try_get("admin")?,
        })
    }

    fn require(self, allowed: impl FnOnce(&Self) -> bool) -> Result<Self> {
        allowed(&self).then_some(self).ok_or(DENIED)
    }
}

fn uuid(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn target(db: &mut PgConnection, key: &'static str, id: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(key)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

fn empty_search() -> Option<String> {
    Some(String::new())
}

fn search(value: Option<String>, max_chars: usize) -> Result<String> {
    let value = value.ok_or(BAD)?;
    (value.chars().count() <= max_chars)
        .then_some(value)
        .ok_or(BAD)
}

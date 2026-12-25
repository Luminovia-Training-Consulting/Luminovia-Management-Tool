//! Signed-in Academy operations. The reader views delimit the active actor's
//! visibility. This module owns validation, state transitions and wire responses.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use luminovia_domain::identifiers::uuid_lower;
use serde::Deserialize;
use sqlx::PgConnection;
mod dao;
pub(super) use dao::session_count;
use dao::target;
#[derive(Clone, Copy)]
enum Relation {
    Publication,
    StaffChat,
}

pub(crate) mod administration;
pub use administration::academy_manage_delegation_hooks;
mod chat;
pub(crate) mod course_write;
pub(crate) mod courses;
pub(crate) mod instructors;
pub(crate) mod member_roles;
pub use member_roles::{
    academy_assignment_signatures, academy_enrolment_signature, academy_removal_signature,
    academy_role_hooks,
};
pub(crate) mod reporting;
pub(super) mod seat_revision;
pub(super) mod seats;
pub(crate) mod timetable;

type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;

/// Both projections return a target marker even when neither related row
/// exists. Losing permission mid-command must never look like an empty course.
async fn related_rows(db: &mut PgConnection, relation: Relation) -> Result<[bool; 2]> {
    let names = match relation {
        Relation::Publication => ["session", "instructor"],
        Relation::StaffChat => ["assignment", "enrolment"],
    };
    let mut seen = [false; 3];
    for name in dao::kinds(db, relation).await? {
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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyCourseInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Course {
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
        let row = dao::identity(db).await?;
        Ok(Self {
            id: row.id,
            active_licence: jiff::Timestamp::now() < super::period::stamp(&row.expires_at)?,
            operational: row.operational,
            participant: row.participant,
            courses: row.courses,
            jobs: row.jobs,
            administrator: row.administrator,
            admin: row.admin,
        })
    }

    fn require(self, allowed: impl FnOnce(&Self) -> bool) -> Result<Self> {
        allowed(&self).then_some(self).ok_or(DENIED)
    }
}

fn uuid(value: &str) -> Result<String> {
    uuid_lower(value).map_err(|_| BAD)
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

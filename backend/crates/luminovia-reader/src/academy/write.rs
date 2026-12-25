//! A route authorizes one operation. Each writable relation remains scoped to
//! the actor, target and audit action derived by the corresponding reader.
use crate::commands::{Commands, filtered_member, member, path, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query};
use std::io::{self, Write};

const CREATE: &str = "/rpc/academy_create_organisation";
const MANAGE: &str = "/rpc/academy_set_management";
const ACTIVE: &str = "/rpc/academy_set_member_active";
const ROLE: &str = "/rpc/academy_set_member_role";
const PUBLISH: &str = "/rpc/academy_publish_course";
const CAPACITY: &str = "/rpc/academy_set_course_capacity";
const SCHEDULE: &str = "/rpc/academy_save_draft_schedule";
const ASSIGN: &str = "/rpc/academy_assign_course_instructor";
const RELEASE: &str = "/rpc/academy_release_course_instructor";
const MEMBERS: &str = "academy_members";
const COURSE: &str = "academy_target_course";
const STAFF: &str = "academy_staff_target";
const CHAT: &str = "academy_chat_course";
const TARGET: &str = "academy_role_target";

fn col(k: &'static str) -> Expr {
    Expr::col(k)
}
fn actor(k: &'static str) -> Expr {
    col(k).eq(uid())
}
fn exists(view: &'static str) -> Expr {
    Expr::exists(Query::select().expr(1).from(("private", view)).take())
}
fn access(permission: &'static str, routes: impl IntoIterator<Item = &'static str>) -> Expr {
    path().is_in(routes).and(Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "academy_actor"))
            .and_where(col(permission))
            .and_where(col("expires_at").gt(Func::cust("pg_catalog.statement_timestamp")))
            .take(),
    ))
}
fn installation() -> Expr {
    col("singleton").and(col("edition").ne("internal"))
}
fn event(route: &'static str, action: &'static str) -> Expr {
    path().eq(route).and(col("action").eq(action))
}
fn audit(view: &'static str) -> Expr {
    actor("actor_id").and(member("resource_id", view, "id"))
}
fn identity<const N: usize>(
    view: &'static str,
    keys: [&'static str; N],
    fields: [&'static str; N],
) -> Expr {
    Expr::tuple(keys.map(col)).in_subquery(
        Query::select()
            .columns(fields)
            .from(("private", view))
            .take(),
    )
}
fn draft(key: &'static str) -> Expr {
    filtered_member(
        key,
        "academy_target_draft",
        "id",
        col("published")
            .or(col("has_jobs"))
            .or(col("has_enrolments"))
            .or(col("has_attendance"))
            .not(),
    )
}
fn lecturer() -> Expr {
    col("roles").eq(Expr::val("{lecturer}").cast_as("text[]"))
}
fn manager() -> Expr {
    col("roles").eq(Expr::val("{lecturer,management}").cast_as("text[]"))
}
fn management() -> Expr {
    let enable = lecturer()
        .and(col("active"))
        .and(col("confirmed"))
        .and(col("delegated").not());
    let disable = manager().and(col("delegated"));
    col("role").eq("management").and(filtered_member(
        "user_id",
        MEMBERS,
        "id",
        enable.or(disable),
    ))
}
fn staff_room() -> Expr {
    let participants = col("kind")
        .eq("participant_course")
        .and(col("course_run_id").equals(("t", "id")));
    let teachers = path()
        .eq(RELEASE)
        .and(col("kind").eq("lecturer_course"))
        .and(col("job_id").equals(("t", "position_id")));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", STAFF), "t")
            .and_where(participants.or(teachers))
            .take(),
    )
}
fn chat_member() -> Expr {
    member("room_id", "academy_chat_open_room", "id").and(actor("user_id").or(member(
        "user_id",
        "academy_chat_seed",
        "user_id",
    )))
}
fn organisation(key: &'static str, role: &'static str) -> Expr {
    Expr::tuple([col(key), col("organisation_id")]).in_subquery(
        Query::select()
            .columns(["id", "organisation_id"])
            .from(("private", TARGET))
            .and_where(col("role").eq(role))
            .take(),
    )
}
fn enrolments() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", TARGET), "t")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "organisation_id")).equals(("t", "organisation_id")),
            )
            .and_where(Expr::col(("t", "role")).eq("participant"))
            .and_where(Expr::col(("r", "id")).equals(("course_enrolments", "course_run_id")))
            .and_where(Expr::col(("t", "id")).equals(("course_enrolments", "user_id")))
            .take(),
    )
}
pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    accounts(c)?;
    courses(c)?;
    staff(c)?;
    membership(c)
}
fn accounts(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "academy_admin_lock_",
        access("administrator", [CREATE, MANAGE, ACTIVE, ROLE]),
        &[
            (
                "installation",
                "installation_id",
                "private.installation_identity",
                installation(),
                "select,update(installation_id)",
            ),
            (
                "actor",
                "id",
                "public.profiles",
                actor("id").and(col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                actor("user_id"),
                "select,update(role)",
            ),
        ],
    )?;
    c.install_built(
        "academy_create_",
        access("administrator", [CREATE]),
        &[
            (
                "organisation",
                "id,name,time_zone",
                "public.organisations",
                col("archived_at").is_null(),
                "select,insert(name,time_zone)",
            ),
            (
                "requests",
                "actor_id,request_id,name,time_zone,organisation_id",
                "private.academy_organisation_requests",
                actor("actor_id"),
                "select,insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                actor("actor_id").and(col("action").eq("academy.organisation.created")),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "academy_manage_",
        access("admin", [MANAGE]),
        &[
            (
                "member_lock",
                "id",
                "public.profiles",
                member("id", MEMBERS, "id"),
                "select,update(id)",
            ),
            (
                "role_lock",
                "role",
                "public.user_roles",
                member("user_id", MEMBERS, "id"),
                "select,update(role)",
            ),
            (
                "management_role",
                "user_id,role",
                "public.user_roles",
                management(),
                "select,insert,delete",
            ),
            (
                "delegation",
                "user_id,enabled,version,updated_by,updated_at",
                "private.academy_management_delegations",
                filtered_member("user_id", MEMBERS, "id", lecturer().or(manager())),
                concat!(
                    "select,insert(user_id,enabled,version,updated_by),",
                    "update(enabled,version,updated_by,updated_at)",
                ),
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit(MEMBERS).and(
                    col("action")
                        .is_in(["academy.management.delegated", "academy.management.revoked"]),
                ),
                "insert",
            ),
        ],
    )
}
fn courses(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "academy_course_lock_",
        access("courses", [PUBLISH, CAPACITY, SCHEDULE, ASSIGN, RELEASE]),
        &[
            (
                "installation",
                "installation_id",
                "private.installation_identity",
                installation(),
                "select,update(installation_id)",
            ),
            (
                "actor",
                "id",
                "public.profiles",
                actor("id").and(col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                actor("user_id"),
                "select,update(role)",
            ),
            (
                "run",
                "id,published",
                "public.course_runs",
                member("id", COURSE, "id"),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                member("id", COURSE, "organisation_id"),
                "select,update(id)",
            ),
            (
                "draft",
                "run_id,learner_capacity,schedule_revision,last_schedule_digest",
                "private.academy_course_draft_requests",
                member("run_id", COURSE, "id"),
                "select,update(run_id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit(COURSE).and(
                    event(PUBLISH, "academy.course.published")
                        .or(event(CAPACITY, "academy.course.capacity_updated"))
                        .or(event(SCHEDULE, "academy.course.schedule_updated")),
                ),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "academy_publish_",
        access("courses", [PUBLISH]),
        &[(
            "run",
            "id,published",
            "public.course_runs",
            member("id", COURSE, "id"),
            "select,update(published)",
        )],
    )?;
    c.install_built(
        "academy_capacity_",
        access("courses", [PUBLISH, CAPACITY]),
        &[(
            "draft",
            "run_id,learner_capacity",
            "private.academy_course_draft_requests",
            member("run_id", COURSE, "id"),
            "select,update(learner_capacity)",
        )],
    )?;
    c.install_built(
        "academy_schedule_",
        access("courses", [SCHEDULE]),
        &[
            (
                "run",
                "id,time_zone,delivery_type,venue",
                "public.course_runs",
                draft("id"),
                "select,update(time_zone,delivery_type,venue)",
            ),
            (
                "draft",
                "run_id,schedule_revision,last_schedule_digest",
                "private.academy_course_draft_requests",
                draft("run_id"),
                "select,update(schedule_revision,last_schedule_digest)",
            ),
            (
                "slots",
                "id,course_run_id,starts_at,ends_at",
                "public.course_sessions",
                draft("course_run_id"),
                concat!(
                    "select,insert(course_run_id,starts_at,ends_at),",
                    "update(starts_at,ends_at),delete",
                ),
            ),
        ],
    )
}
fn staff(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "academy_staff_",
        exists(STAFF),
        &[
            (
                "teacher_lock",
                "id,active",
                "public.profiles",
                member("id", STAFF, "instructor_id"),
                "select,update(id)",
            ),
            (
                "position",
                concat!(
                    "id,course_run_id,title,customer_name,delivery_type,",
                    "location,time_zone,status,capacity,amount,currency,",
                    "rate_unit,total_amount,terms,requires_contract,",
                    "created_by",
                ),
                "public.jobs",
                identity(STAFF, ["id", "course_run_id"], ["position_id", "id"]).and(
                    path()
                        .eq(ASSIGN)
                        .and(actor("created_by"))
                        .or(path()
                            .eq(RELEASE)
                            .and(member("id", "academy_staff_link", "job_id"))),
                ),
                "select,insert,update(capacity,status)",
            ),
            (
                "claim",
                concat!(
                    "id,job_id,lecturer_id,idempotency_key,amount,",
                    "total_amount,currency,rate_unit,terms,",
                    "terms_version,status",
                ),
                "public.job_claims",
                identity(
                    STAFF,
                    ["id", "job_id", "lecturer_id"],
                    ["claim_id", "position_id", "instructor_id"],
                )
                .and(path().eq(ASSIGN).or(member(
                    "id",
                    "academy_staff_link",
                    "claim_id",
                ))),
                "select,insert,update(status)",
            ),
            (
                "sessions",
                "claim_id,lecturer_id,starts_at,ends_at,released_at",
                "public.assignment_sessions",
                identity(
                    STAFF,
                    ["claim_id", "lecturer_id"],
                    ["claim_id", "instructor_id"],
                )
                .and(exists("academy_staff_claim")),
                concat!(
                    "select,insert(claim_id,lecturer_id,starts_at,",
                    "ends_at),update(released_at)",
                ),
            ),
            (
                "allocation",
                "course_id,instructor_id,claim_id,assigned_by,request_id,released_at",
                "private.academy_course_instructors",
                identity(
                    STAFF,
                    ["course_id", "instructor_id", "claim_id"],
                    ["id", "instructor_id", "claim_id"],
                )
                .and(exists("academy_staff_claim"))
                .and(path().eq(RELEASE).or(identity(
                    STAFF,
                    ["assigned_by", "request_id"],
                    ["actor_id", "request_id"],
                ))),
                concat!(
                    "select,insert(course_id,instructor_id,claim_id,",
                    "assigned_by,request_id),update(released_at)",
                ),
            ),
            (
                "room",
                "id,kind,owner_id",
                "public.chat_rooms",
                staff_room(),
                "select,update(owner_id)",
            ),
            (
                "chat_members",
                "room_id,user_id,joined_at,removed_at",
                "public.chat_members",
                member("room_id", "academy_staff_room", "id").and(member(
                    "user_id",
                    STAFF,
                    "instructor_id",
                )),
                "select,insert(room_id,user_id),update(joined_at,removed_at)",
            ),
            (
                "chat_origins",
                "room_id,user_id,manual,assignment,unknown",
                "private.participant_chat_origins",
                filtered_member(
                    "room_id",
                    "academy_staff_room",
                    "id",
                    col("kind").eq("participant_course"),
                )
                .and(member("user_id", STAFF, "instructor_id")),
                concat!(
                    "select,insert(room_id,user_id,assignment,unknown),",
                    "update(assignment,manual,unknown)",
                ),
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                identity(STAFF, ["actor_id", "resource_id"], ["actor_id", "claim_id"])
                    .and(exists("academy_staff_claim"))
                    .and(
                        event(ASSIGN, "academy.instructor.assigned")
                            .or(event(RELEASE, "academy.instructor.released")),
                    ),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "academy_assign_",
        path().eq(ASSIGN).and(exists(STAFF)),
        &[(
            "job_sessions",
            "job_id,starts_at,ends_at",
            "public.job_sessions",
            member("job_id", "academy_staff_position", "id"),
            "select,insert",
        )],
    )?;
    c.install_built(
        "academy_release_",
        path().eq(RELEASE).and(exists(STAFF)),
        &[(
            "requests",
            "actor_id,request_id,claim_id,reason",
            "private.academy_instructor_release_requests",
            identity(
                STAFF,
                ["actor_id", "request_id"],
                ["actor_id", "request_id"],
            ),
            "select,insert",
        )],
    )
}
fn membership(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "academy_activation_",
        access("administrator", [ACTIVE, ROLE]),
        &[
            (
                "seat",
                "revision",
                "private.academy_seat_revision",
                col("singleton"),
                "select,update(revision)",
            ),
            (
                "member",
                "id,active",
                "public.profiles",
                path().eq(ACTIVE).and(member("id", MEMBERS, "id")),
                "select,update(active)",
            ),
            (
                "member_roles",
                "role",
                "public.user_roles",
                path().eq(ACTIVE).and(member("user_id", MEMBERS, "id")),
                "select,update(role)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit(MEMBERS).and(path().eq(ACTIVE)).and(
                    col("action")
                        .is_in(["academy.account.reactivated", "academy.account.suspended"]),
                ),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "academy_chat_open_",
        exists(CHAT),
        &[
            (
                "installation",
                "installation_id",
                "private.installation_identity",
                installation(),
                "select,update(installation_id)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                member("id", CHAT, "id"),
                "select,update(id)",
            ),
            (
                "organisation",
                "id",
                "public.organisations",
                member("id", CHAT, "organisation_id"),
                "select,update(id)",
            ),
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                col("enabled").and(Expr::exists(
                    Query::select()
                        .expr(1)
                        .from(("private", CHAT))
                        .and_where(col("edition").eq("internal"))
                        .take(),
                )),
                "select,update(enabled)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                col("enabled").and(col("activation")).and(filtered_member(
                    "organisation_id",
                    CHAT,
                    "organisation_id",
                    col("edition").eq("internal"),
                )),
                "select,update(organisation_id)",
            ),
            (
                "actor",
                "id",
                "public.profiles",
                actor("id").and(col("active")),
                "select,update(id)",
            ),
            (
                "room",
                "id,kind,title,owner_id,course_run_id",
                "public.chat_rooms",
                col("kind")
                    .eq("participant_course")
                    .and(member("course_run_id", CHAT, "id")),
                "select,insert(kind,title,owner_id,course_run_id),update(id)",
            ),
            (
                "members",
                "room_id,user_id,removed_at",
                "public.chat_members",
                chat_member(),
                "select,insert(room_id,user_id)",
            ),
            (
                "origins",
                "room_id,user_id,manual,assignment",
                "private.participant_chat_origins",
                chat_member(),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit("academy_chat_open_room").and(col("action").eq("course.chat.opened")),
                "insert",
            ),
        ],
    )?;
    c.install_built(
        "academy_role_",
        exists(TARGET),
        &[
            (
                "organisation",
                "id,archived_at",
                "public.organisations",
                filtered_member(
                    "id",
                    TARGET,
                    "organisation_id",
                    col("role").is_in(["client", "participant"]),
                ),
                "select,update(id)",
            ),
            (
                "member",
                "id",
                "public.profiles",
                member("id", TARGET, "id"),
                "select,update(id)",
            ),
            (
                "role_lock",
                "role",
                "public.user_roles",
                member("user_id", TARGET, "id"),
                "select,update(role)",
            ),
            (
                "assignment",
                "user_id,role",
                "public.user_roles",
                identity(TARGET, ["user_id", "role"], ["id", "role"]),
                "select,insert,delete",
            ),
            (
                "client",
                "user_id,organisation_id,removed_at",
                "public.client_organisation_memberships",
                organisation("user_id", "client"),
                "select,insert(user_id,organisation_id),update(removed_at)",
            ),
            (
                "participant_link",
                concat!(
                    "id,organisation_id,requested_by,request_id,",
                    "luminovia_user_id,target_user_id,status,expires_at",
                ),
                "private.company_participant_link_requests",
                actor("requested_by")
                    .and(col("status").eq("accepted"))
                    .and(organisation("target_user_id", "participant")),
                concat!(
                    "select,insert(organisation_id,requested_by,",
                    "request_id,luminovia_user_id,target_user_id,status,",
                    "expires_at)",
                ),
            ),
            (
                "participant",
                concat!(
                    "organisation_id,user_id,status,link_request_id,",
                    "invitation_id,invited_by,joined_at,removed_at,",
                    "version",
                ),
                "private.company_participant_memberships",
                organisation("user_id", "participant"),
                concat!(
                    "select,insert(organisation_id,user_id,status,",
                    "link_request_id,invited_by,joined_at),",
                    "update(status,link_request_id,invitation_id,",
                    "invited_by,joined_at,removed_at,version)",
                ),
            ),
            (
                "enrolments",
                "course_run_id,user_id,status,updated_at",
                "public.course_enrolments",
                enrolments(),
                "select,update(status,updated_at)",
            ),
            (
                "delegation",
                "user_id,enabled,version,updated_by,updated_at",
                "private.academy_management_delegations",
                filtered_member(
                    "user_id",
                    TARGET,
                    "id",
                    col("role").is_in(["lecturer", "management"]),
                ),
                concat!(
                    "select,insert(user_id,enabled,version,updated_by),",
                    "update(enabled,version,updated_by,updated_at)",
                ),
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                audit(TARGET).and(col("action").eq("academy.account.role_changed")),
                "insert",
            ),
        ],
    )
}

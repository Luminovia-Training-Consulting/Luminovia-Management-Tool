//! Intake rows are tied to the active installation release and the exact
//! metadata target. Only a retry by its uploader can recover a storage path.
use super::{
    Projection,
    commands::{
        Commands, distinct, filtered_member, member, path, scalar_field, setting, setting_uuid, uid,
    },
};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};
const MATERIAL: &str = "/rpc/reserve_academy_course_material";
const ATTENDANCE: &str = "/rpc/reserve_academy_attendance_pdf";
const CHAT: &str = "/rpc/reserve_academy_course_chat_file";
const EXAM: &str = "/rpc/reserve_academy_student_exam_pdf";
const KEY: &str = "/rpc/reserve_academy_answer_key_pdf";
const RESERVE: [&str; 5] = [CHAT, ATTENDANCE, MATERIAL, EXAM, KEY];
const MATERIAL_STATUS: &str = "/rpc/academy_course_material_status";
const ATTENDANCE_STATUS: &str = "/rpc/academy_attendance_upload_status";
const CHAT_STATUS: &str = "/rpc/course_chat_upload_status";
const SCOPE: &str = "academy_upload_scope";
const INTAKE: &str = "academy_course_material_intake";
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("academy_upload_scope", scope()),
    built_view!("academy_upload_status", status()),
    built_view!("academy_upload_prior", prior()),
];
fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}
fn selected() -> SelectStatement {
    let request = Query::select()
        .expr_as(col("a", "id"), "actor")
        .columns([("a", "operational"), ("a", "participant")])
        .expr_as(path(), "route")
        .expr_as(setting_uuid("luminovia.academy_upload_target"), "target")
        .from_as(("private", "reader_identity"), "a")
        .and_where(col("a", "operational").or(col("a", "participant")))
        .take();
    let room = col("k", "route").is_in([CHAT_STATUS, CHAT]);
    let session = col("k", "route").is_in([ATTENDANCE_STATUS, ATTENDANCE]);
    let run = Expr::case(room.clone(), col("r", "course_run_id"))
        .case(session.clone(), col("s", "course_run_id"))
        .case(
            col("k", "route").is_in([MATERIAL_STATUS, MATERIAL, EXAM, KEY]),
            col("k", "target"),
        );
    let exam = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_exam_settings"), "e")
            .and_where(col("e", "run_id").equals(("c", "id")))
            .and_where(col("e", "required"))
            .take(),
    );
    let staff = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "reader_roles"))
            .and_where(Expr::col("role").is_in(["management", "lecturer", "senior_lecturer"]))
            .take(),
    );
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "organisation_id"),
            ("c", "installed_release"),
        ])
        .expr_as(col("c", "edition").eq("internal"), "internal")
        .columns([
            ("c", "premium"),
            ("c", "manager"),
            ("c", "teacher"),
            ("c", "client"),
            ("c", "learner"),
            ("k", "route"),
            ("k", "actor"),
            ("k", "operational"),
            ("k", "participant"),
        ])
        .expr_as(col("s", "id"), "session_id")
        .expr_as(col("r", "id"), "room_id")
        .expr_as(exam, "exam")
        .expr_as(col("c", "client").and(staff.not()), "exam_client")
        .from_subquery(request, "k")
        .join_as(
            LeftJoin,
            ("public", "chat_rooms"),
            "r",
            col("r", "id")
                .equals(("k", "target"))
                .and(col("r", "kind").eq("participant_course"))
                .and(room),
        )
        .join_as(
            LeftJoin,
            ("public", "course_sessions"),
            "s",
            col("s", "id").equals(("k", "target")).and(session),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_file_context"),
            "c",
            col("c", "id").eq(run),
        )
        .and_where(col("c", "writable"))
        .and_where(
            col("c", "edition")
                .ne("internal")
                .or(col("k", "route").eq(CHAT_STATUS)),
        )
        .take()
}
fn a(k: &'static str) -> Expr {
    col("a", k)
}
fn chat_access() -> Expr {
    let member = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "chat_members"), "m")
            .and_where(col("m", "room_id").eq(a("room_id")))
            .and_where(col("m", "user_id").eq(a("actor")))
            .and_where(col("m", "removed_at").is_null())
            .take(),
    );
    let confirmed = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("auth", "users"), "u")
            .and_where(col("u", "id").eq(a("actor")))
            .and_where(col("u", "email_confirmed_at").is_not_null())
            .take(),
    );
    let learner = a("learner").and(
        a("internal")
            .and(a("participant"))
            .or(a("internal").not().and(confirmed)),
    );
    a("premium")
        .and(a("room_id").is_not_null())
        .and(member)
        .and(
            a("manager")
                .or(a("teacher"))
                .or(a("internal").and(a("client")))
                .or(learner),
        )
}
fn scope() -> SelectStatement {
    let purpose = || col("x", "column1");
    let staff = || a("manager").or(a("teacher"));
    let material = purpose()
        .eq("material")
        .and(a("route").is_in([MATERIAL_STATUS, MATERIAL]))
        .and(staff().or(a("client")));
    let exam_route = purpose()
        .eq("student_exam")
        .and(a("route").eq(EXAM))
        .or(purpose().eq("exam_staff").and(a("route").eq(KEY)));
    let exam = purpose()
        .is_in(["student_exam", "exam_staff"])
        .and(a("exam"))
        .and(
            a("route")
                .eq(MATERIAL_STATUS)
                .or(a("premium").and(exam_route)),
        )
        .and(staff().or(a("exam_client").and(purpose().eq("student_exam"))));
    let attendance = purpose()
        .eq("attendance_evidence")
        .and(a("session_id").is_not_null())
        .and(staff().or(a("exam_client")))
        .and(a("premium").or(a("route").eq(ATTENDANCE_STATUS)));
    let operational = a("operational").and(material.or(exam).or(attendance));
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "organisation_id"),
            ("a", "installed_release"),
            ("a", "internal"),
            ("a", "session_id"),
            ("a", "room_id"),
            ("a", "route"),
        ])
        .expr_as(purpose(), "purpose")
        .from_subquery(selected(), "a")
        .from_values(
            [
                "material",
                "student_exam",
                "exam_staff",
                "attendance_evidence",
                "course_chat",
            ],
            "x",
        )
        .and_where(operational.or(purpose().eq("course_chat").and(chat_access())))
        .take()
}
fn owned() -> Expr {
    col("d", "owner_id")
        .eq(uid())
        .and(col("d", "uploaded_by").eq(uid()))
        .and(col("d", "deleted_at").is_null())
}
fn unfenced() -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "learning_file_fences"), "f")
            .and_where(col("f", "id").equals(("d", "id")))
            .take(),
    )
    .not()
}
fn client_version() -> Expr {
    col("v", "uploaded_by").eq(uid()).and(
        col("v", "client_id")
            .cast_as("text")
            .eq(setting("luminovia.academy_upload_client")),
    )
}
fn matches_intake(t: &'static str) -> Expr {
    col(t, "version_id")
        .equals(("v", "id"))
        .and(col(t, "run_id").eq(a("id")))
        .and(col(t, "release_commit").eq(a("installed_release")))
        .and(col(t, "purpose").eq(a("purpose")))
}
fn exact(t: &'static str) -> Expr {
    matches_intake(t)
        .and(distinct(col(t, "room_id"), a("room_id")).not())
        .and(distinct(col(t, "session_id"), a("session_id")).not())
}
fn status() -> SelectStatement {
    let optional = |field| a(field).is_null().or(col("x", field).eq(a(field)));
    let chat = a("room_id")
        .is_not_null()
        .and(col("d", "room_id").eq(a("room_id")))
        .and(col("d", "scope").eq("room"))
        .and(col("d", "kind").eq("chat"))
        .and(col("d", "message_only"));
    let material = a("room_id")
        .is_null()
        .and(col("d", "scope").eq("personal"))
        .and(col("d", "kind").eq("material"));
    Query::select()
        .columns(
            [
                "owner_id",
                "uploaded_by",
                "scope",
                "kind",
                "room_id",
                "job_id",
                "original_name",
                "mime_type",
                "size_bytes",
                "status",
                "created_at",
            ]
            .map(|k| ("d", k)),
        )
        .columns([("v", "sha256"), ("a", "internal"), ("a", "purpose")])
        .expr_as(col("v", "status"), "version_status")
        .column(("x", "expected_sha256"))
        .expr_as(col("v", "mime_type"), "version_mime")
        .from_as(("private", SCOPE), "a")
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            owned().and(
                col("d", "id")
                    .cast_as("text")
                    .eq(setting("luminovia.academy_upload_doc")),
            ),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            col("v", "document_id")
                .equals(("d", "id"))
                .and(col("v", "id").equals(("d", "current_version_id")))
                .and(col("v", "version").eq(1))
                .and(
                    col("v", "id")
                        .cast_as("text")
                        .eq(setting("luminovia.academy_upload_version")),
                ),
        )
        .join_as(
            LeftJoin,
            ("private", INTAKE),
            "x",
            a("internal")
                .not()
                .and(matches_intake("x"))
                .and(optional("room_id"))
                .and(optional("session_id")),
        )
        .and_where(a("route").is_in([CHAT_STATUS, ATTENDANCE_STATUS, MATERIAL_STATUS]))
        .and_where(
            a("internal").or(col("x", "version_id")
                .is_not_null()
                .and(col("v", "uploaded_by").eq(uid()))),
        )
        .and_where(chat.or(material))
        .and_where(unfenced())
        .take()
}
fn prior() -> SelectStatement {
    let available = col("d", "id").is_not_null();
    Query::select()
        .expr_as(col("v", "id"), "version_id")
        .columns([
            ("v", "document_id"),
            ("x", "run_id"),
            ("x", "release_commit"),
            ("x", "expected_sha256"),
            ("x", "purpose"),
            ("x", "session_id"),
            ("x", "room_id"),
        ])
        .expr_as(available.clone(), "available")
        .expr_as(col("v", "version").cast_as("int"), "version")
        .columns([
            ("v", "original_name"),
            ("v", "mime_type"),
            ("v", "size_bytes"),
        ])
        .expr_as(
            Expr::case(
                available.and(col("x", "version_id").is_not_null()),
                col("v", "object_path"),
            ),
            "object_path",
        )
        .columns([("v", "status"), ("v", "sha256")])
        .expr_as(col("d", "room_id"), "document_room")
        .columns([("d", "kind"), ("d", "scope"), ("d", "message_only")])
        .expr_as(
            col("d", "current_version_id").equals(("v", "id")),
            "current_version",
        )
        .from_as(("private", SCOPE), "a")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            client_version(),
        )
        .join_as(
            LeftJoin,
            ("public", "documents"),
            "d",
            col("d", "id")
                .equals(("v", "document_id"))
                .and(owned())
                .and(col("d", "job_id").is_null())
                .and(unfenced()),
        )
        .join_as(LeftJoin, ("private", INTAKE), "x", exact("x"))
        .and_where(a("internal").not())
        .and_where(a("route").is_in(RESERVE))
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    const LOGO: &str = "/rpc/check_academy_logo_write";
    const ICON: &str = "/rpc/check_academy_pwa_icon_write";
    let lock = "academy_upload_lock_";
    let live = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "academy_actor"))
            .and_where(Expr::col("expires_at").gt(Func::cust("pg_catalog.statement_timestamp")))
            .take(),
    );
    let internal_logo_admin = path().eq(LOGO).and(Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "installation_identity"), "i")
            .join_as(
                InnerJoin,
                ("private", "reader_identity"),
                "a",
                Expr::col(("a", "operational")),
            )
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "edition")).eq("internal"))
            .and_where(crate::reader_scope::confirmed_course_admin(("a", "id")))
            .take(),
    ));
    let user = || Expr::col("user_id").eq(uid());
    let admin = |route: &'static str| {
        Expr::col("singleton")
            .and(path().eq(route))
            .and(scalar_field("academy_actor", "admin"))
    };
    c.install_built(
        lock,
        live.and(path().is_in(RESERVE.into_iter().chain([LOGO, ICON])))
            .or(internal_logo_admin.clone()),
        &[
            (
                "installation",
                "singleton,edition",
                "private.installation_identity",
                Expr::col("singleton").and(Expr::col("edition").ne("internal").or(path().eq(LOGO))),
                "select,update(singleton)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "user_id,role",
                "public.user_roles",
                user(),
                "select,update(user_id)",
            ),
            (
                "logo",
                "version",
                "private.academy_public_logo",
                admin(LOGO).or(Expr::col("singleton").and(internal_logo_admin)),
                "select",
            ),
            (
                "icon",
                "version",
                "private.academy_pwa_icon",
                admin(ICON),
                "select",
            ),
        ],
    )?;
    let reserve = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", SCOPE))
            .and_where(Expr::col("internal").not())
            .and_where(Expr::col("route").is_in(RESERVE))
            .take(),
    );
    let room =
        |target, source| filtered_member(target, SCOPE, source, Expr::col("room_id").is_not_null());
    let intake = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", SCOPE), "a")
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "v",
                client_version(),
            )
            .join_as(
                InnerJoin,
                ("public", "documents"),
                "d",
                col("d", "id")
                    .equals(("v", "document_id"))
                    .and(col("d", "current_version_id").equals(("v", "id")))
                    .and(owned()),
            )
            .and_where(exact(INTAKE))
            .take(),
    );
    c.install_built(
        lock,
        reserve,
        &[
            (
                "course",
                "id",
                "public.course_runs",
                member("id", SCOPE, "id"),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                member("id", SCOPE, "organisation_id"),
                "select,update(id)",
            ),
            (
                "client",
                "user_id",
                "public.client_organisation_memberships",
                user().and(member("organisation_id", SCOPE, "organisation_id")),
                "select,update(user_id)",
            ),
            (
                "session",
                "id",
                "public.course_sessions",
                member("id", SCOPE, "session_id"),
                "select,update(id)",
            ),
            (
                "participant",
                "user_id",
                "private.company_participant_memberships",
                user()
                    .and(Expr::col("status").eq("active"))
                    .and(room("organisation_id", "organisation_id")),
                "select,update(user_id)",
            ),
            (
                "enrolment",
                "user_id",
                "public.course_enrolments",
                user()
                    .and(Expr::col("status").is_in(["enrolled", "completed"]))
                    .and(room("course_run_id", "id")),
                "select,update(user_id)",
            ),
            (
                "room",
                "id",
                "public.chat_rooms",
                member("id", SCOPE, "room_id"),
                "select,update(id)",
            ),
            (
                "member",
                "user_id",
                "public.chat_members",
                member("room_id", SCOPE, "room_id")
                    .and(user())
                    .and(Expr::col("removed_at").is_null()),
                "select,update(user_id)",
            ),
            (
                "intake",
                "version_id,run_id,release_commit,expected_sha256,purpose,session_id,room_id",
                "private.academy_course_material_intake",
                intake,
                "insert",
            ),
        ],
    )
}

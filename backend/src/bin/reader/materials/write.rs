use crate::commands::{Commands, member, path, uid};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
fn rows(relation: &'static str) -> SelectStatement {
    Query::select().from(("private", relation)).take()
}
fn course(predicate: Expr) -> Expr {
    Expr::exists(rows("materials_course").expr(1).and_where(predicate).take())
}
fn visible_version(relation: &'static str, runtime: bool) -> Expr {
    let mut versions = rows(relation);
    versions
        .column("version_id")
        .and_where(Expr::col("published_at").is_not_null())
        .and_where(Expr::col("withdrawn_at").is_null());
    if runtime {
        versions.and_where(Expr::col("playback").eq("runtime"));
    }
    Expr::col("version_id").in_subquery(versions)
}
fn writable_runs(staff: bool) -> Expr {
    let mut runs = rows("materials_course");
    runs.column("id").and_where(Expr::col("writable"));
    if staff {
        runs.and_where(Expr::col("staff"));
    }
    Expr::col("run_id").in_subquery(runs)
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let draft = member("course_run_id", "materials_course", "id");
    let reviews = member("run_id", "materials_course", "id");
    let versions =
        member("course_run_id", "materials_course", "id").and(Expr::col("published_by").eq(uid()));
    let enrolled =
        Expr::col("status")
            .eq("enrolled")
            .and(member("course_run_id", "materials_course", "id"));
    c.install_built(
        "materials_edit_",
        path()
            .eq("/rpc/course_content_action")
            .and(course(Expr::col("staff").and(Expr::col("writable")))),
        &[
            (
                "draft",
                "course_run_id,version,base_version,content,updated_by,updated_at",
                "private.course_content_drafts",
                draft,
                "select,insert,update(version,base_version,content,updated_by,updated_at),delete",
            ),
            (
                "reviews",
                "run_id,published_version,draft_version,state,publish_at,scheduler_id",
                "private.course_curriculum_reviews",
                reviews,
                "select,insert,update(state,publish_at,scheduler_id)",
            ),
            (
                "versions",
                "course_run_id,version,content,published_by",
                "private.course_content_revisions",
                versions,
                "insert",
            ),
            (
                "enrolled",
                "user_id,course_content_version",
                "public.course_enrolments",
                enrolled,
                "select,update(course_content_version)",
            ),
        ],
    )?;
    let h5p = writable_runs(false).and(member("version_id", "materials_h5p", "version_id"));
    let practice = writable_runs(true);
    let score = Expr::col("user_id")
        .eq(uid())
        .and(visible_version("materials_h5p", false))
        .and(course(Expr::col("writable").and(Expr::col("learner"))));
    c.install_built(
        "materials_do_",
        path().eq("/rpc/course_h5p_action"),
        &[
            (
                "h5p",
                "version_id",
                "private.course_h5p_packages",
                h5p,
                "select,update(version_id)",
            ),
            (
                "practice",
                "version_id,title,practice,published_at,withdrawn_at",
                "private.course_h5p_packages",
                practice,
                "select,update(title,practice,published_at,withdrawn_at)",
            ),
            (
                "score",
                "version_id,user_id,completed_at,best_score,updated_at",
                "private.course_h5p_progress",
                score,
                "select,insert,update(completed_at,best_score,updated_at)",
            ),
        ],
    )?;
    let scorm = writable_runs(false).and(member("version_id", "materials_scorm", "version_id"));
    let publish = path()
        .eq("/rpc/course_scorm_action")
        .and(writable_runs(true));
    let completed = Expr::col("user_id")
        .eq(uid())
        .and(visible_version("materials_scorm", false))
        .and(course(Expr::col("learner").and(Expr::col("writable"))));
    let runtime = path()
        .eq("/rpc/save_course_scorm_runtime")
        .and(Expr::col("user_id").eq(uid()))
        .and(visible_version("materials_scorm", true))
        .and(course(
            Expr::col("learner")
                .and(Expr::col("premium"))
                .and(Expr::col("writable")),
        ));
    c.install_built("materials_do_",path().is_in(["/rpc/course_scorm_action","/rpc/save_course_scorm_runtime"]), &[
(
"scorm",
"version_id",
"private.course_scorm_packages",
scorm,
"select,update(version_id)",
),
(
"publish",
"version_id,title,lessons,published_at,playback,withdrawn_at",
"private.course_scorm_packages",
publish,
"select,update(title,lessons,published_at,playback,withdrawn_at)",
),
(
"completed",
"version_id,user_id,item_id,reportable",
"private.course_scorm_progress",
completed,
"select,insert",
),
(
"runtime",
"version_id,user_id,item_id,revision,cmi,session_id,session_elapsed_cs,total_elapsed_cs",
"private.course_scorm_runtime_state",
runtime,
"select,insert,update(revision,cmi,session_id,session_elapsed_cs,total_elapsed_cs)",
),
],)
}

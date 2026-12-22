//! Package and curriculum visibility. No file contents, storage keys, or
//! other learners' progress cross the database boundary.
use super::{Projection, commands::Commands};
mod content {
    //! Course file, package progress, and curriculum content projections.
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn materials_clean() -> SelectStatement {
        let scoped_package = |table| {
            Expr::exists(
                Query::select()
                    .expr(1)
                    .from_as(("private", table), "p")
                    .join_as(
                        JoinType::InnerJoin,
                        ("private", "materials_course"),
                        "c",
                        Expr::col(("c", "id")).equals(("p", "run_id")),
                    )
                    .and_where(Expr::col(("p", "version_id")).equals(("v", "id")))
                    .take(),
            )
        };
        let deletion = Query::select()
            .expr(1)
            .from_as(("private", "deletion_operations"), "op")
            .and_where(
                Expr::col(("op", "kind"))
                    .eq("document")
                    .and(Expr::col(("op", "target_id")).equals(("d", "id")))
                    .or(Expr::col(("op", "status")).ne("completed").and(
                        Expr::col(("op", "kind"))
                            .eq("account")
                            .and(Expr::col(("op", "target_id")).is_in([
                                Expr::col(("d", "owner_id")),
                                Expr::col(("d", "uploaded_by")),
                            ]))
                            .or(Expr::col(("op", "kind"))
                                .eq("job")
                                .and(Expr::col(("op", "target_id")).equals(("d", "job_id"))))
                            .or(Expr::col(("op", "kind"))
                                .eq("chat_room")
                                .and(Expr::col(("op", "target_id")).equals(("d", "room_id")))),
                    )),
            )
            .take();
        let fenced = Query::select()
            .expr(1)
            .from_as(("public", "document_versions"), "dv")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_storage_fences"),
                "fence",
                Expr::col(("fence", "path"))
                    .equals(("dv", "object_path"))
                    .and(
                        Expr::col(("fence", "bucket")).is_in(["portal-clean", "portal-quarantine"]),
                    ),
            )
            .and_where(Expr::col(("dv", "document_id")).equals(("d", "id")))
            .take();
        Query::select()
            .columns([
                ("v", "id"),
                ("v", "sha256"),
                ("v", "status"),
                ("v", "mime_type"),
                ("v", "scanner_version"),
            ])
            .expr_as(Expr::col(("d", "status")), "document_status")
            .column(("d", "kind"))
            .from_as(("public", "document_versions"), "v")
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id"))
                    .equals(("v", "document_id"))
                    .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
            )
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(
                scoped_package("course_h5p_packages").or(scoped_package("course_scorm_packages")),
            )
            .and_where(Expr::exists(deletion).not())
            .and_where(Expr::exists(fenced).not())
            .take()
    }
    pub(super) fn materials_h5p() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "version_id"),
                ("p", "title"),
                ("p", "expected_sha256"),
                ("p", "practice"),
                ("p", "published_at"),
                ("p", "withdrawn_at"),
            ])
            .expr_as(Expr::col(("x", "version_id")), "progress")
            .columns([("x", "completed_at"), ("x", "best_score")])
            .from_as(("private", "course_h5p_packages"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_course"),
                "c",
                Expr::col(("c", "id")).equals(("p", "run_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_h5p_progress"),
                "x",
                Expr::col(("x", "version_id"))
                    .equals(("p", "version_id"))
                    .and(Expr::col(("x", "user_id")).eq(crate::commands::uid())),
            )
            .and_where(
                Expr::col(("c", "staff")).or(Expr::col(("p", "published_at"))
                    .is_not_null()
                    .and(Expr::col(("p", "withdrawn_at")).is_null())
                    .and(Expr::col(("p", "practice")).or(Expr::col(("c", "premium"))))),
            )
            .take()
    }
    pub(super) fn materials_scorm() -> SelectStatement {
        Query::select()
            .columns([
                ("p", "version_id"),
                ("p", "title"),
                ("p", "expected_sha256"),
                ("p", "playback"),
                ("p", "lessons"),
                ("p", "published_at"),
                ("p", "withdrawn_at"),
            ])
            .from_as(("private", "course_scorm_packages"), "p")
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_course"),
                "c",
                Expr::col(("c", "id")).equals(("p", "run_id")),
            )
            .and_where(
                Expr::col(("c", "staff")).or(Expr::col(("p", "published_at"))
                    .is_not_null()
                    .and(Expr::col(("p", "withdrawn_at")).is_null())
                    .and(
                        Expr::col(("p", "playback"))
                            .eq("static")
                            .or(Expr::col(("c", "premium"))),
                    )),
            )
            .take()
    }
    pub(super) fn materials_completed() -> SelectStatement {
        Query::select()
            .columns([("x", "version_id"), ("x", "item_id")])
            .from_as(("private", "course_scorm_progress"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_scorm"),
                "p",
                Expr::col(("p", "version_id")).equals(("x", "version_id")),
            )
            .and_where(Expr::col(("x", "user_id")).eq(crate::commands::uid()))
            .take()
    }
    pub(super) fn materials_resume() -> SelectStatement {
        Query::select()
            .columns([
                ("x", "version_id"),
                ("x", "item_id"),
                ("x", "revision"),
                ("x", "cmi"),
                ("x", "total_elapsed_cs"),
            ])
            .from_as(("private", "course_scorm_runtime_state"), "x")
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_scorm"),
                "p",
                Expr::col(("p", "version_id")).equals(("x", "version_id")),
            )
            .and_where(Expr::col(("x", "user_id")).eq(crate::commands::uid()))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "materials_course"))
                    .and_where(Expr::col("learner"))
                    .and_where(Expr::col("premium"))
                    .take(),
            ))
            .take()
    }
    pub(super) fn materials_revisions() -> SelectStatement {
        Query::select()
            .columns([("r", "version"), ("r", "content"), ("r", "published_at")])
            .from_as(("private", "course_content_revisions"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_course"),
                "c",
                Expr::col(("c", "id")).equals(("r", "course_run_id")),
            )
            .and_where(
                Expr::col(("c", "staff")).or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("public", "course_enrolments"), "e")
                        .and_where(Expr::col(("e", "course_run_id")).equals(("c", "id")))
                        .and_where(Expr::col(("e", "user_id")).eq(crate::commands::uid()))
                        .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
                        .and_where(
                            Expr::col(("e", "course_content_version")).equals(("r", "version")),
                        )
                        .take(),
                )),
            )
            .take()
    }
    pub(super) fn materials_draft() -> SelectStatement {
        Query::select()
            .columns([
                ("d", "version"),
                ("d", "base_version"),
                ("d", "content"),
                ("r", "state"),
                ("r", "publish_at"),
            ])
            .from_as(("private", "course_content_drafts"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_course"),
                "c",
                Expr::col(("c", "id"))
                    .equals(("d", "course_run_id"))
                    .and(Expr::col(("c", "staff"))),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_curriculum_reviews"),
                "r",
                Expr::col(("r", "run_id"))
                    .equals(("d", "course_run_id"))
                    .and(
                        Expr::col(("r", "published_version"))
                            .equals(("d", "base_version"))
                            .and(Expr::col(("r", "draft_version")).equals(("d", "version"))),
                    ),
            )
            .take()
    }
}
mod lock {
    use crate::commands::{Commands, path, uid};
    use sea_query::{Expr, ExprTrait, JoinType, Query};

    pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let paths = [
            "/rpc/course_content_action",
            "/rpc/course_h5p_action",
            "/rpc/course_scorm_action",
            "/rpc/save_course_scorm_runtime",
        ];
        let material_course = |filter: Option<Expr>| {
            let mut q = Query::select();
            q.column("id").from(("private", "materials_course"));
            if let Some(expr) = filter {
                q.and_where(expr);
            }
            q.take()
        };
        let companies = Query::select()
            .column("organisation_id")
            .from(("private", "materials_course"))
            .take();
        let claims = Query::select()
            .column(("j", "id"))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_course"),
                "c",
                Expr::col(("c", "id")).equals(("j", "course_run_id")),
            )
            .take();
        let gate = path().is_in(paths).and(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "materials_course"))
                .and_where(Expr::col("writable"))
                .take(),
        ));
        c.install_built(
            "materials_lock_",
            gate,
            &[
                (
                    "installation",
                    "singleton",
                    "private.installation_identity",
                    Expr::col("singleton"),
                    "select,update(singleton)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    Expr::col("id").in_subquery(material_course(None)),
                    "select,update(id)",
                ),
                (
                    "platform",
                    "enabled",
                    "private.platform_lms_settings",
                    Expr::col("enabled"),
                    "select,update(enabled)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    Expr::col("id").in_subquery(companies.clone()),
                    "select,update(id)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    Expr::col("organisation_id")
                        .in_subquery(companies)
                        .and(Expr::col("enabled"))
                        .and(Expr::col("activation")),
                    "select,update(organisation_id)",
                ),
                (
                    "account",
                    "id",
                    "auth.users",
                    Expr::col("id").eq(uid()),
                    "select,update(id)",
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
                    Expr::col("user_id").eq(uid()),
                    "select,update(user_id)",
                ),
                (
                    "client",
                    "user_id",
                    "public.client_organisation_memberships",
                    Expr::col("user_id").eq(uid()).and(
                        Expr::col("organisation_id").in_subquery(
                            Query::select()
                                .column("organisation_id")
                                .from(("private", "materials_course"))
                                .take(),
                        ),
                    ),
                    "select,update(user_id)",
                ),
                (
                    "claims",
                    "id",
                    "public.job_claims",
                    Expr::col("lecturer_id")
                        .eq(uid())
                        .and(Expr::col("status").eq("confirmed"))
                        .and(Expr::col("job_id").in_subquery(claims)),
                    "select,update(id)",
                ),
                (
                    "learner",
                    "user_id",
                    "public.course_enrolments",
                    Expr::col("user_id")
                        .eq(uid())
                        .and(Expr::col("status").is_in(["enrolled", "completed"]))
                        .and(
                            Expr::col("course_run_id")
                                .in_subquery(material_course(Some(Expr::col("learner")))),
                        ),
                    "select,update(user_id)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    Expr::col("actor_id")
                        .eq(uid())
                        .and(
                            Expr::col("resource_id")
                                .in_subquery(material_course(Some(Expr::col("staff")))),
                        )
                        .and(Expr::col("action").like("course.content.%").or(
                            Expr::col("action").is_in([
                                "course.scorm_publish",
                                "course.scorm_withdraw",
                                "course.h5p_publish",
                                "course.h5p_withdraw",
                            ]),
                        )),
                    "insert",
                ),
            ],
        )
    }
}
mod scope {
    use crate::commands::{path, setting_uuid};
    use crate::reader_scope::{grant, material_learner, material_teacher};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
    fn exists(q: SelectStatement) -> Expr {
        Expr::exists(q)
    }
    pub(super) fn reader_materials_scope() -> SelectStatement {
        let teacher_claim = material_teacher();
        let learner = material_learner();
        let installation_premium = exists(
            Query::select()
                .expr(1)
                .from_as(("private", "company_premium_settings"), "p")
                .and_where(Expr::col(("p", "organisation_id")).equals(("r", "organisation_id")))
                .and_where(Expr::col(("p", "enabled")))
                .and_where(Expr::col(("p", "activation")))
                .take(),
        );
        let licensed_modules = Expr::col(("l", "terms"))
            .binary(PgBinOper::GetJsonField, "modules")
            .eq(Expr::val(r#"["lms"]"#).cast_as("jsonb"));
        let premium = Expr::col(("i", "edition"))
            .eq("internal")
            .and(installation_premium)
            .or(Expr::col(("i", "edition"))
                .ne("internal")
                .and(Func::coalesce([licensed_modules, Expr::val(false)])));
        let fenced = exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "reader_fenced_runs"), "f")
                .and_where(Expr::col(("f", "id")).equals(("r", "id")))
                .take(),
        );
        let allowed = Expr::col(("r", "id"))
            .eq(setting_uuid("luminovia.materials_run"))
            .or(path().eq("/rpc/course_curriculum_catalogue").and(
                Expr::col(("r", "published")).and(
                    Expr::col(("r", "organisation_id")).eq(Expr::from(
                        Query::select()
                            .column("organisation_id")
                            .from_as(("public", "course_runs"), "origin")
                            .and_where(
                                Expr::col(("origin", "id"))
                                    .eq(setting_uuid("luminovia.materials_run")),
                            )
                            .take(),
                    )),
                ),
            ));
        let now = || Func::cust("statement_timestamp");
        let identity = exists(
            Query::select()
                .expr(1)
                .from(("private", "reader_identity"))
                .and_where(Expr::col("operational").or(Expr::col("participant")))
                .take(),
        );
        let internal = Expr::col(("i", "edition")).eq("internal");
        let external_access = Expr::col(("i", "edition"))
            .ne("internal")
            .and(Expr::col(("l", "starts_at")).lte(now()))
            .and(Expr::col(("l", "grace_until")).gt(now()))
            .and(
                Expr::col(("l", "terms"))
                    .binary(PgBinOper::CastJsonField, "release_commit")
                    .eq(Expr::col(("a", "release_commit"))),
            );
        Query::select()
            .columns([("r", "id"), ("r", "organisation_id"), ("i", "edition")])
            .expr_as(grant("courses.manage"), "manager")
            .expr_as(teacher_claim, "teacher")
            .expr_as(learner, "learner")
            .expr_as(premium, "premium")
            .expr_as(
                internal
                    .clone()
                    .or(Expr::col(("l", "expires_at")).gt(now())),
                "writable",
            )
            .from_as(("public", "course_runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "o",
                Expr::col(("o", "id"))
                    .equals(("r", "organisation_id"))
                    .and(Expr::col(("o", "archived_at")).is_null()),
            )
            .join_as(
                JoinType::CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "platform_lms_settings"),
                "s",
                Expr::col(("s", "singleton")).equals(("i", "singleton")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "installation_verified_licence"),
                "l",
                Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
            )
            .join_as(
                JoinType::LeftJoin,
                ("private", "academy_course_access"),
                "a",
                Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
            )
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .and_where(fenced.not())
            .and_where(identity)
            .and_where(
                internal
                    .and(Expr::col(("s", "enabled")))
                    .or(external_access),
            )
            .and_where(allowed)
            .take()
    }
    pub(super) fn materials_course() -> SelectStatement {
        Query::select()
            .column(("s", Asterisk))
            .expr_as(
                Expr::col(("s", "teacher")).or(Expr::col(("s", "manager"))),
                "staff",
            )
            .from_as(("private", "reader_materials_scope"), "s")
            .and_where(
                Expr::col(("s", "teacher"))
                    .or(Expr::col(("s", "manager")).or(Expr::col(("s", "learner")))),
            )
            .and_where(Expr::col(("s", "id")).eq(setting_uuid("luminovia.materials_run")))
            .take()
    }
}
mod source {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

    pub(super) fn materials_source_scope() -> SelectStatement {
        let published = Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_content_revisions"), "v")
            .and_where(Expr::col(("v", "course_run_id")).equals(("s", "id")))
            .take();
        Query::select()
            .columns([("s", "id"), ("t", "title")])
            .expr_as(Expr::exists(published), "published_content")
            .from_as(("private", "reader_materials_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_runs"),
                "r",
                Expr::col(("r", "id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("r", "published")).eq(true)),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_templates"),
                "t",
                Expr::col(("t", "id")).equals(("r", "template_id")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "materials_course"),
                "c",
                Expr::col(("c", "staff"))
                    .eq(true)
                    .and(Expr::col(("c", "premium")).eq(true))
                    .and(Expr::col(("c", "id")).ne(Expr::col(("r", "id"))))
                    .and(Expr::col(("c", "organisation_id")).equals(("r", "organisation_id"))),
            )
            .and_where(
                Expr::col(("s", "manager"))
                    .eq(true)
                    .or(Expr::col(("s", "teacher")).eq(true)),
            )
            .and_where(Expr::col(("s", "premium")).eq(true))
            .and_where(crate::commands::path().eq("/rpc/course_curriculum_catalogue"))
            .take()
    }
    pub(super) fn materials_source_versions() -> SelectStatement {
        Query::select()
            .columns([("s", "id"), ("v", "version")])
            .from_as(("private", "materials_source_scope"), "s")
            .join_as(
                JoinType::LeftJoin,
                ("private", "course_content_revisions"),
                "v",
                Expr::col(("v", "course_run_id")).equals(("s", "id")),
            )
            .take()
    }
    pub(super) fn materials_source_payload() -> SelectStatement {
        Query::select()
            .columns([
                ("s", "id"),
                ("s", "title"),
                ("v", "version"),
                ("v", "content"),
            ])
            .from_as(("private", "materials_source_scope"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_content_revisions"),
                "v",
                Expr::col(("v", "course_run_id")).equals(("s", "id")),
            )
            .take()
    }
}
mod write {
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
        let versions = member("course_run_id", "materials_course", "id")
            .and(Expr::col("published_by").eq(uid()));
        let enrolled = Expr::col("status").eq("enrolled").and(member(
            "course_run_id",
            "materials_course",
            "id",
        ));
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
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_materials_scope", scope::reader_materials_scope()),
    built_view!("materials_course", scope::materials_course()),
    built_view!("materials_clean", content::materials_clean()),
    built_view!("materials_h5p", content::materials_h5p()),
    built_view!("materials_scorm", content::materials_scorm()),
    built_view!("materials_completed", content::materials_completed()),
    built_view!("materials_resume", content::materials_resume()),
    built_view!("materials_revisions", content::materials_revisions()),
    built_view!("materials_draft", content::materials_draft()),
    built_view!("materials_source_scope", source::materials_source_scope()),
    built_view!(
        "materials_source_versions",
        source::materials_source_versions()
    ),
    built_view!(
        "materials_source_payload",
        source::materials_source_payload()
    ),
    built_view!("materials_resources", materials_resources()),
];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    lock::commands(c)?;
    write::commands(c)
}

// Shared by the course materials and welcome-resource projections.
// Both callers bind resources as x, versions as v, documents as d, and context as c.
pub(super) fn material_file_filters() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, extension::postgres::PgBinOper};
    let allowed = Expr::col(("c", "edition"))
        .eq("internal")
        .or(crate::outline_dao::outside_exam_and_attendance());
    Expr::col(("x", "removed_at"))
        .is_null()
        .and(Expr::col(("x", "category")).eq("material"))
        .and(Expr::col(("x", "audience")).is_in(["all", "participants"]))
        .and(Expr::col(("v", "status")).eq("clean"))
        .and(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
        .and(Expr::col(("d", "deleted_at")).is_null())
        .and(crate::file_receipts::outside_support_and_billing())
        .and(allowed)
        .and(crate::outline_dao::deletion_operation().not())
        .and(crate::outline_dao::storage_fence().not())
}

fn materials_resources() -> sea_query::SelectStatement {
    use sea_query::{Expr, ExprTrait, JoinType, Query};

    let scoped_run = |relation| {
        Expr::col(("x", "run_id")).in_subquery(
            Query::select()
                .column("id")
                .from(("private", relation))
                .take(),
        )
    };
    let evidence = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_attendance_evidence"), "e")
            .and_where(
                Expr::col(("e", "resource_id"))
                    .equals(("x", "id"))
                    .or(Expr::col(("e", "version_id")).equals(("v", "id"))),
            )
            .take(),
    );
    let exam = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "e")
            .and_where(Expr::col(("e", "version_id")).equals(("v", "id")))
            .take(),
    );
    Query::select()
        .columns([("x", "id"), ("x", "run_id"), ("x", "version_id")])
        .from_as(("private", "course_resources"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("x", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_materials_scope"),
            "c",
            Expr::col(("c", "id")).equals(("x", "run_id")).and(
                Expr::col(("c", "teacher"))
                    .or(Expr::col(("c", "manager")))
                    .or(Expr::col(("c", "learner"))),
            ),
        )
        .and_where(scoped_run("materials_course").or(scoped_run("materials_source_scope")))
        .and_where(material_file_filters())
        .and_where(
            Expr::col(("c", "premium")).or(Expr::col(("d", "kind"))
                .eq("material")
                .and(evidence.not())
                .and(exam.not())),
        )
        .take()
}

#[test]
fn material_packages_require_course_scope_and_historical_file_fences() {
    use sea_query::PostgresQueryBuilder;
    let clean = content::materials_clean().to_string(PostgresQueryBuilder);
    assert!(clean.contains(r#""private"."materials_course""#));
    assert!(clean.contains(r#""op"."kind" = 'document'"#));
    assert!(clean.contains(r#""fence"."path" = "dv"."object_path""#));
    assert!(clean.contains(r#""dv"."document_id" = "d"."id""#));
    let scope = scope::reader_materials_scope().to_string(PostgresQueryBuilder);
    assert!(scope.contains(r#""s"."singleton" = "i"."singleton""#));
    assert!(scope.contains(r#"CAST('["lms"]' AS jsonb)"#));
}

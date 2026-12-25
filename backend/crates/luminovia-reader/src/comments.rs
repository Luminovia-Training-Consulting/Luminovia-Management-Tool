//! Teaching team discussion, scoped before staff-only notes leave storage.
use crate::{
    Projection,
    commands::{path, setting_uuid},
};
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Order, Query, SelectStatement,
};
mod scope {
    use super::{ADD, EDIT, LIST, MODERATE, WITHDRAW, col};
    use crate::{
        commands::{path, setting, setting_uuid},
        knowledge::template_client,
        reader_scope::{grant, teaching_role},
    };
    use sea_query::{
        CommonTableExpression, Expr, ExprTrait, Func,
        JoinType::{CrossJoin, InnerJoin, LeftJoin},
        Query, SelectStatement, UnionType, WithClause,
    };

    // On edits, infer the target only from the pinned comment, never from
    // caller-supplied resource metadata.
    fn requested() -> SelectStatement {
        let mutation = path().is_in([EDIT, MODERATE, WITHDRAW]);
        let kind = Expr::case(col("c", "job_id").is_not_null(), "job").finally("template");
        let id: Expr = Expr::case(mutation.clone(), col("c", "id")).into();
        Query::select()
            .expr_as(col("a", "id"), "actor_id")
            .expr_as(grant("jobs.manage"), "jobs")
            .expr_as(grant("courses.manage"), "courses")
            .expr_as(teaching_role(), "teacher")
            .expr_as(id, "comment_id")
            .expr_as(
                Expr::case(mutation.clone(), kind).finally(setting("luminovia.comment_kind")),
                "kind",
            )
            .expr_as(
                Expr::case(
                    mutation.clone(),
                    Func::coalesce([col("c", "job_id"), col("c", "template_id")]),
                )
                .finally(setting_uuid("luminovia.comment_resource")),
                "resource_id",
            )
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .join_as(
                LeftJoin,
                ("private", "resource_comments"),
                "c",
                mutation.and(col("c", "id").eq(setting_uuid("luminovia.comment_id"))),
            )
            .and_where(col("a", "operational"))
            .and_where(col("i", "edition").eq("internal"))
            .and_where(path().is_in([LIST, "/rpc/comment_context", ADD, EDIT, MODERATE, WITHDRAW]))
            .take()
    }

    fn assigned() -> Expr {
        let blocked = Query::select()
            .expr(1)
            .from_as(("private", "reader_company_blocks"), "b")
            .and_where(col("b", "organisation_id").equals(("r", "organisation_id")))
            .take();
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("public", "course_runs"), "r")
                .join_as(
                    InnerJoin,
                    ("public", "jobs"),
                    "j",
                    col("j", "course_run_id").equals(("r", "id")),
                )
                .join_as(
                    InnerJoin,
                    ("public", "job_claims"),
                    "c",
                    col("c", "job_id")
                        .equals(("j", "id"))
                        .and(col("c", "lecturer_id").equals(("a", "actor_id")))
                        .and(col("c", "status").eq("confirmed")),
                )
                .and_where(col("r", "template_id").equals(("t", "id")))
                .and_where(
                    col("t", "owner_organisation_id")
                        .is_null()
                        .or(col("r", "organisation_id").equals(("t", "owner_organisation_id"))),
                )
                .and_where(Expr::exists(blocked).not())
                .take(),
        )
    }

    fn target(kind: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .columns([("a", "actor_id"), ("a", "comment_id"), ("a", "kind")])
            .expr_as(col(alias, "id"), "resource_id")
            .from_as("requested", "a")
            .join_as(
                InnerJoin,
                ("public", table),
                alias,
                col("a", "kind")
                    .eq(kind)
                    .and(col(alias, "id").equals(("a", "resource_id"))),
            )
            .take()
    }

    pub(super) fn resource() -> SelectStatement {
        let cte = CommonTableExpression::new()
            .table_name("requested")
            .query(requested())
            .to_owned();
        let templates = target("template", "course_templates", "t")
            .expr_as(col("t", "archived_at").is_not_null(), "archived")
            .expr_as(col("a", "courses"), "moderator")
            .and_where(
                col("a", "courses").or(col("a", "teacher").and(template_client().or(assigned()))),
            )
            .take();
        target("job", "jobs", "j")
            .expr_as(col("j", "status").eq("archived"), "archived")
            .expr_as(col("a", "jobs"), "moderator")
            .join_as(
                InnerJoin,
                ("private", "reader_visible_jobs"),
                "v",
                col("v", "id").equals(("j", "id")),
            )
            .and_where(col("a", "jobs").or(col("a", "teacher")))
            .union(UnionType::All, templates)
            .with_cte(WithClause::new().cte(cte).to_owned())
            .take()
    }
}
mod teaching {
    use super::{EXAM, OUTLINE, col};
    use crate::{
        commands::{path, setting, setting_uuid},
        reader_scope::{grant, lecturer},
    };
    use sea_query::{
        Expr, ExprTrait, Func,
        JoinType::{CrossJoin, InnerJoin},
        Query, SelectStatement,
    };

    pub(super) fn run() -> SelectStatement {
        Query::select()
            .columns([("r", "id"), ("r", "time_zone")])
            .expr_as(col("a", "id"), "actor_id")
            .expr_as(grant("courses.manage"), "manager")
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                col("r", "id").eq(setting_uuid("luminovia.comment_teaching_run")),
            )
            .and_where(col("a", "operational"))
            .and_where(col("i", "edition").eq("internal"))
            .and_where(col("r", "archived_at").is_null())
            .and_where(
                path()
                    .eq(OUTLINE)
                    .or(path().eq(EXAM).and(col("i", "enabled"))),
            )
            .take()
    }
    fn teacher() -> Expr {
        let roles = || {
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "u")
                .and_where(col("u", "user_id").equals(("p", "id")))
                .take()
        };
        let admin = roles().and_where(col("u", "role").eq("admin")).take();
        let jobs = roles()
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "rp",
                col("rp", "role").equals(("u", "role")),
            )
            .and_where(col("rp", "permission").eq("jobs.manage"))
            .take();
        lecturer(("p", "id")).or(Expr::exists(admin).and(Expr::exists(jobs)))
    }
    fn outline() -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "course_teaching_outlines"), "o")
                .join_as(
                    InnerJoin,
                    ("public", "document_versions"),
                    "v",
                    col("v", "id")
                        .equals(("o", "version_id"))
                        .and(col("v", "uploaded_by").equals(("o", "lecturer_id"))),
                )
                .and_where(col("o", "course_run_id").equals(("r", "id")))
                .and_where(col("o", "lecturer_id").equals(("p", "id")))
                .and_where(
                    col("o", "version_id").eq(setting_uuid("luminovia.comment_teaching_version")),
                )
                .take(),
        )
    }
    pub(super) fn candidates() -> SelectStatement {
        Query::select()
            .column(("r", "id"))
            .expr_as(col("p", "id"), "lecturer_id")
            .expr_as(col("s", "id"), "slot_id")
            .columns([("s", "starts_at"), ("s", "ends_at"), ("r", "time_zone")])
            .from_as(("private", "comment_teaching_run"), "r")
            .join_as(
                InnerJoin,
                ("public", "jobs"),
                "j",
                col("j", "course_run_id")
                    .equals(("r", "id"))
                    .and(col("j", "status").ne("archived")),
            )
            .join_as(
                InnerJoin,
                ("public", "job_claims"),
                "c",
                col("c", "job_id")
                    .equals(("j", "id"))
                    .and(col("c", "status").eq("confirmed")),
            )
            .join_as(
                InnerJoin,
                ("public", "profiles"),
                "p",
                col("p", "id")
                    .equals(("c", "lecturer_id"))
                    .and(col("p", "active")),
            )
            .join_as(
                InnerJoin,
                ("public", "assignment_sessions"),
                "s",
                col("s", "claim_id")
                    .equals(("c", "id"))
                    .and(col("s", "released_at").is_null()),
            )
            .and_where(
                col("p", "id")
                    .equals(("r", "actor_id"))
                    .or(col("r", "manager").and(path().eq(OUTLINE))),
            )
            .and_where(teacher())
            .and_where(col("s", "starts_at").lt(col("s", "ends_at")))
            .and_where(path().eq(EXAM).or(outline()))
            .take()
    }

    // Recheck the exact slot and zone that Rust authorised.
    pub(super) fn staff() -> SelectStatement {
        let instant =
            |key| Expr::from(Func::cust("NULLIF").arg(setting(key)).arg("")).cast_as("timestamptz");
        Query::select()
            .columns(["id", "lecturer_id"])
            .from(("private", "comment_teaching_candidates"))
            .and_where(Expr::col("slot_id").eq(setting_uuid("luminovia.comment_slot_id")))
            .and_where(Expr::col("lecturer_id").eq(setting_uuid("luminovia.comment_teacher")))
            .and_where(Expr::col("starts_at").eq(instant("luminovia.comment_start")))
            .and_where(Expr::col("ends_at").eq(instant("luminovia.comment_end")))
            .and_where(Expr::col("time_zone").eq(setting("luminovia.comment_zone")))
            .take()
    }
    pub(super) fn comment_teaching_outline() -> sea_query::SelectStatement {
        use crate::commands::{path, setting_uuid};
        use sea_query::{Expr, ExprTrait, JoinType, Query, extension::postgres::PgBinOper};

        Query::select()
            .expr_as(Expr::col(("v", "id")), "version_id")
            .expr_as(Expr::col(("v", "original_name")), "name")
            .columns([("v", "mime_type"), ("v", "size_bytes"), ("v", "sha256")])
            .from_as(("private", "comment_teaching_staff"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_teaching_outlines"),
                "o",
                Expr::col(("o", "course_run_id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("o", "lecturer_id")).equals(("s", "lecturer_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "document_versions"),
                "v",
                Expr::col(("v", "id"))
                    .equals(("o", "version_id"))
                    .and(Expr::col(("v", "uploaded_by")).equals(("o", "lecturer_id"))),
            )
            .join_as(
                JoinType::InnerJoin,
                ("public", "documents"),
                "d",
                Expr::col(("d", "id")).equals(("v", "document_id")),
            )
            .and_where(path().eq(OUTLINE))
            .and_where(
                Expr::col(("v", "id")).eq(setting_uuid("luminovia.comment_teaching_version")),
            )
            .and_where(Expr::col(("d", "scope")).eq("personal"))
            .and_where(Expr::col(("d", "kind")).eq("material"))
            .and_where(Expr::col(("d", "owner_id")).equals(("o", "lecturer_id")))
            .and_where(Expr::col(("d", "uploaded_by")).equals(("o", "lecturer_id")))
            .and_where(Expr::col(("d", "deleted_at")).is_null())
            .and_where(Expr::col(("v", "status")).eq("clean"))
            .and_where(Expr::col(("v", "sha256")).binary(PgBinOper::Regex, "^[0-9a-f]{64}$"))
            .and_where(crate::file_receipts::unfenced())
            .and_where(crate::file_receipts::outside_support_and_billing())
            .take()
    }
}
mod write {
    use super::{ADD, EDIT, EXAM, MODERATE, SCOPE, col};
    use crate::commands::{Commands, filtered_member, member, path, setting_uuid, uid};
    use sea_query::{Expr, ExprTrait, Query};

    fn gate(route: &'static str, condition: Expr) -> Expr {
        path().eq(route).and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", SCOPE))
                .and_where(condition)
                .take(),
        ))
    }
    fn live() -> Expr {
        Expr::col("archived").not()
    }
    fn actor() -> Expr {
        Expr::col("actor_id").eq(uid())
    }
    fn author() -> Expr {
        Expr::col("author_id").eq(uid())
    }
    fn linked(key: &'static str, source: &'static str) -> Expr {
        filtered_member(key, source, "id", Expr::col("deleted_at").is_null())
    }
    fn creation() -> Expr {
        let target = |kind: &'static str, key, other| {
            col("a", "kind")
                .eq(kind)
                .and(col("resource_comments", key).equals(("a", "resource_id")))
                .and(col("resource_comments", other).is_null())
        };
        let scope = Query::select()
            .expr(1)
            .from_as(("private", SCOPE), "a")
            .and_where(col("a", "archived").not())
            .and_where(target("job", "job_id", "template_id").or(target(
                "template",
                "template_id",
                "job_id",
            )))
            .take();
        author()
            .and(Expr::col("request_id").eq(setting_uuid("luminovia.comment_request")))
            .and(Expr::exists(scope))
    }
    pub(crate) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
        let own = || Expr::col("lecturer_id").eq(uid());
        let moderator = || Expr::col("moderator");
        let exam = path().eq(EXAM).and(Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", "comment_teaching_run"))
                .take(),
        ));
        let preparation = Expr::tuple([Expr::col("run_id"), Expr::col("lecturer_id")]).in_subquery(
            Query::select()
                .columns(["id", "lecturer_id"])
                .from(("private", "comment_teaching_staff"))
                .and_where(own())
                .take(),
        );
        let defs = [
            (
                "row",
                "id,job_id,template_id,author_id,request_id,body",
                "private.resource_comments",
                creation(),
                "select(id),insert(job_id,template_id,author_id,request_id,body)",
            ),
            (
                "audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                actor()
                    .and(Expr::col("action").eq("comment.created"))
                    .and(member("resource_id", "comment_actor_receipt", "id")),
                "insert",
            ),
        ];
        c.install_built("comment_add_", gate(ADD, live()), &defs)?;
        let defs = [
            (
                "row",
                "id,version,body,hidden,moderation_reason,deleted_at,updated_at",
                "private.resource_comments",
                author().and(filtered_member("id", SCOPE, "comment_id", live())),
                "select,update(version,body,updated_at)",
            ),
            (
                "revision",
                "comment_id,version,actor_id,previous_body,action",
                "private.resource_comment_revisions",
                actor()
                    .and(Expr::col("action").eq("edit"))
                    .and(linked("comment_id", "comment_edit_row")),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id",
                "public.audit_events",
                actor()
                    .and(Expr::col("action").eq("comment.edited"))
                    .and(linked("resource_id", "comment_edit_row")),
                "insert",
            ),
        ];
        c.install_built("comment_edit_", gate(EDIT, live()), &defs)?;
        let defs = [
            (
                "row",
                "id,version,body,hidden,moderation_reason,deleted_at,updated_at",
                "private.resource_comments",
                filtered_member("id", SCOPE, "comment_id", moderator()),
                "select,update(version,hidden,moderation_reason,updated_at)",
            ),
            (
                "revision",
                "comment_id,version,actor_id,previous_body,action,reason",
                "private.resource_comment_revisions",
                actor()
                    .and(Expr::col("action").is_in(["hide", "restore"]))
                    .and(linked("comment_id", "comment_moderate_row")),
                "insert",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                actor()
                    .and(Expr::col("action").is_in(["comment.hidden", "comment.restored"]))
                    .and(linked("resource_id", "comment_moderate_row")),
                "insert",
            ),
        ];
        c.install_built("comment_moderate_", gate(MODERATE, moderator()), &defs)?;
        let defs = [
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "exam",
                "run_id,version",
                "private.course_exam_settings",
                Expr::col("required").and(filtered_member(
                    "run_id",
                    "comment_teaching_staff",
                    "id",
                    own(),
                )),
                "select,update(run_id)",
            ),
            (
                "preparation",
                "run_id,lecturer_id,exam_version,prepared_at",
                "private.course_exam_preparation",
                preparation,
                "select,insert(run_id,lecturer_id,exam_version),update(exam_version,prepared_at)",
            ),
        ];
        c.install_built("comment_teaching_write_", exam, &defs)?;
        Ok(())
    }
}
pub(super) use write::commands;

const LIST: &str = "/rpc/resource_comments";
const ADD: &str = "/rpc/add_resource_comment";
const EDIT: &str = "/rpc/edit_resource_comment";
const MODERATE: &str = "/rpc/moderate_resource_comment";
const WITHDRAW: &str = "/rpc/withdraw_resource_comment";
const SCOPE: &str = "comment_resource_scope";
const EXAM: &str = "/rpc/mark_course_exam_prepared";
const OUTLINE: &str = "/rpc/course_teaching_outline_access";

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("comment_resource_scope", scope::resource()),
    built_view!("comment_visible", visible()),
    built_view!("comment_actor_receipt", receipt()),
    built_view!("comment_author_times", author_times()),
    built_view!("comment_teaching_run", teaching::run()),
    built_view!("comment_teaching_candidates", teaching::candidates()),
    built_view!("comment_teaching_staff", teaching::staff()),
    built_view!(
        "comment_teaching_outline",
        teaching::comment_teaching_outline()
    ),
];
fn col(a: &'static str, k: &'static str) -> Expr {
    Expr::col((a, k))
}
fn visible() -> SelectStatement {
    let own = col("c", "author_id").equals(("a", "actor_id"));
    let privileged = own.clone().or(col("a", "moderator"));
    let linked = |kind: &'static str, key| {
        col("a", "kind")
            .eq(kind)
            .and(col("c", key).equals(("a", "resource_id")))
    };
    Query::select()
        .columns([("c", "id"), ("c", "author_id")])
        .expr_as(col("p", "display_name"), "author_name")
        .expr_as(
            Expr::case(col("c", "deleted_at").is_null(), col("c", "body")).finally(""),
            "body",
        )
        .columns([("c", "version"), ("c", "hidden")])
        .expr_as(col("c", "deleted_at").is_not_null(), "withdrawn")
        .expr_as(
            Expr::case(
                col("c", "hidden").and(privileged.clone()),
                col("c", "moderation_reason"),
            )
            .finally(""),
            "moderation_reason",
        )
        .columns([("c", "created_at"), ("c", "updated_at")])
        .expr_as(own, "mine")
        .from_as(("private", SCOPE), "a")
        .join_as(
            InnerJoin,
            ("private", "resource_comments"),
            "c",
            linked("job", "job_id").or(linked("template", "template_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            col("p", "id").equals(("c", "author_id")),
        )
        .and_where(col("c", "hidden").not().or(privileged))
        .and_where(path().eq(LIST))
        .take()
}
fn adding() -> SelectStatement {
    Query::select()
        .from_as(("private", SCOPE), "a")
        .and_where(col("a", "archived").not())
        .and_where(path().eq(ADD))
        .take()
}
fn receipt() -> SelectStatement {
    adding()
        .columns(["id", "job_id", "template_id", "body", "version"].map(|k| ("c", k)))
        .join_as(
            InnerJoin,
            ("private", "resource_comments"),
            "c",
            col("c", "author_id")
                .equals(("a", "actor_id"))
                .and(col("c", "request_id").eq(setting_uuid("luminovia.comment_request"))),
        )
        .take()
}
fn author_times() -> SelectStatement {
    let recent = Query::select()
        .column("created_at")
        .from(("private", "resource_comments"))
        .and_where(Expr::col("author_id").equals(("a", "actor_id")))
        .order_by("created_at", Order::Desc)
        .limit(100)
        .take();
    adding()
        .column(("c", "created_at"))
        .join_lateral(LeftJoin, recent, "c", Expr::val(true))
        .take()
}

#[test]
fn mutations_derive_the_resource_from_the_comment() {
    let sql = scope::resource().to_string(sea_query::PostgresQueryBuilder);
    for term in [
        EDIT,
        MODERATE,
        WITHDRAW,
        "luminovia.comment_id",
        "COALESCE",
        "reader_visible_jobs",
        "reader_company_blocks",
    ] {
        assert!(sql.contains(term), "{sql}");
    }
}
#[test]
fn teaching_access_binds_the_original_slot_and_zone() {
    let sql = teaching::staff().to_string(sea_query::PostgresQueryBuilder);
    for pin in ["slot_id", "teacher", "start", "end", "zone"] {
        assert!(sql.contains(&format!("luminovia.comment_{pin}")), "{sql}");
    }
}

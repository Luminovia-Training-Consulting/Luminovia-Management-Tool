//! Shared read predicates. Keep identity scalar so ambiguous identities fail closed.
use sea_query::{Expr, ExprTrait, Query};

/// A preview must only read its local identity and permission CTEs.
/// Physical application tables stay schema-qualified in either scope.
#[derive(Clone, Copy)]
pub(super) enum Source {
    Private,
    Local,
}
impl Source {
    pub(super) fn table(self, name: &'static str) -> sea_query::TableRef {
        match self {
            Self::Private => ("private", name).into(),
            Self::Local => name.into(),
        }
    }
    pub(super) fn grant(self, permission: &'static str) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(self.table("reader_grants"))
                .and_where(Expr::col("permission").eq(permission))
                .take(),
        )
    }

    /// Check the current reader's roles without exposing another profile.
    pub(super) fn teaching_role(self) -> Expr {
        self.role_matching(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
    }
    fn role_matching(self, predicate: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(self.table("reader_roles"))
                .and_where(predicate)
                .take(),
        )
    }
}
pub(super) fn role(name: &'static str) -> Expr {
    Source::Private.role_matching(Expr::col("role").eq(name))
}
pub(super) fn any_role(names: &[&'static str]) -> Expr {
    Source::Private.role_matching(Expr::col("role").is_in(names.iter().copied()))
}
pub(super) fn grant(permission: &'static str) -> Expr {
    Source::Private.grant(permission)
}
pub(super) fn teaching_role() -> Expr {
    Source::Private.teaching_role()
}

/// Both teaching roles qualify. The caller applies activity and visibility rules.
pub(super) fn lecturer(profile: (&'static str, &'static str)) -> Expr {
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("public", "user_roles"))
            .and_where(Expr::col("user_id").equals(profile))
            .and_where(Expr::col("role").is_in(["lecturer", "senior_lecturer"]))
            .take(),
    )
}

pub(super) fn operational() -> Expr {
    Expr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column("operational")
                .from(("private", "reader_identity"))
                .take()
                .into(),
        ),
    )
}

/// Active profiles eligible to receive assignment management notices.
pub(super) fn job_managers(target: sea_query::SelectStatement) -> sea_query::SelectStatement {
    use sea_query::JoinType;
    let roles = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "user_roles"), "u")
        .join_as(
            JoinType::InnerJoin,
            ("public", "role_permissions"),
            "r",
            Expr::col(("r", "role")).equals(("u", "role")),
        )
        .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
        .and_where(Expr::col(("r", "permission")).eq("jobs.manage"))
        .take();
    Query::select()
        .column(("p", "id"))
        .from_as(("public", "profiles"), "p")
        .and_where(Expr::col(("p", "active")).eq(true))
        .and_where(Expr::exists(target))
        .and_where(Expr::exists(roles))
        .take()
}

// Shared package and document scopes. Both readers bind the course as r
// and its installation as i. External editions also require a live instructor assignment.
pub(super) fn material_teacher() -> Expr {
    use crate::commands::uid;
    use sea_query::JoinType;
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "jobs"), "j")
            .join_as(
                JoinType::InnerJoin,
                ("public", "job_claims"),
                "c",
                Expr::col(("c", "job_id")).equals(("j", "id")),
            )
            .and_where(Expr::col(("j", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("c", "lecturer_id")).eq(uid()))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(teaching_role())
            .and_where(
                Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "reader_company_blocks"), "b")
                        .and_where(
                            Expr::col(("b", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                )
                .not(),
            )
            .and_where(
                Expr::col(("i", "edition")).eq("internal").or(Expr::exists(
                    Query::select()
                        .expr(Expr::val(1))
                        .from_as(("private", "academy_course_instructors"), "t")
                        .and_where(Expr::col(("t", "course_id")).equals(("r", "id")))
                        .and_where(Expr::col(("t", "claim_id")).equals(("c", "id")))
                        .and_where(Expr::col(("t", "instructor_id")).eq(uid()))
                        .and_where(Expr::col(("t", "released_at")).is_null())
                        .take(),
                )),
            )
            .take(),
    )
}
pub(super) fn material_learner() -> Expr {
    use crate::commands::uid;
    use sea_query::JoinType;
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "course_enrolments"), "e")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("u", "role")).eq("participant")),
            )
            .join_as(
                JoinType::InnerJoin,
                ("private", "company_participant_memberships"),
                "m",
                Expr::col(("m", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")))
                    .and(Expr::col(("m", "status")).eq("active")),
            )
            .and_where(Expr::col(("e", "user_id")).eq(uid()))
            .and_where(Expr::col(("e", "course_run_id")).equals(("r", "id")))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .take(),
    )
}

/// Active confirmed email admin holding `courses.manage` permission.
pub(super) fn confirmed_course_admin(actor_col: (&'static str, &'static str)) -> Expr {
    use sea_query::JoinType::InnerJoin;
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("auth", "users"), "u")
            .join_as(
                InnerJoin,
                ("public", "user_roles"),
                "r",
                Expr::col(("r", "user_id")).equals(("u", "id")),
            )
            .join_as(
                InnerJoin,
                ("public", "role_permissions"),
                "p",
                Expr::col(("p", "role"))
                    .equals(("r", "role"))
                    .and(Expr::col(("p", "permission")).eq("courses.manage")),
            )
            .and_where(Expr::col(("u", "id")).equals(actor_col))
            .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
            .and_where(Expr::col(("r", "role")).eq("admin"))
            .take(),
    )
}

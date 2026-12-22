//! Transition predicates scoped to the dedicated writer's exact mutations.
#[path = "learning_remaining_dao.rs"]
mod dao;
use super::{Projection, commands::Commands};
use dao::{HOOKS, Hook, MARK_PREFIX, PREVIOUS, PRIOR, PROBE, original_condition, write_hook_ddl};
use std::io::{self, Write};

mod branding {
    use crate::commands::{path, uid};
    use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
    use sea_query::extension::postgres::PgBinOper;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    pub(super) fn learning_completion_brand_facts() -> SelectStatement {
        let now = || Func::cust("statement_timestamp");
        let commit = Expr::col(("l", "terms")).binary(PgBinOper::CastJsonField, "release_commit");
        Query::select()
            .expr_as(Expr::col(("b", "name")), "override_name")
            .expr_as(Expr::col(("b", "short_name")), "override_short_name")
            .expr_as(Expr::col(("b", "theme_color")), "override_theme_color")
            .expr_as(Expr::col(("r", "name")), "release_name")
            .expr_as(Expr::col(("r", "short_name")), "release_short_name")
            .expr_as(Expr::col(("r", "theme_color")), "release_theme_color")
            .from_as(("private", "ws_writer"), "a")
            .join_as(
                CrossJoin,
                ("private", "installation_identity"),
                "i",
                Expr::val(true),
            )
            .join_as(
                InnerJoin,
                ("private", "installation_verified_licence"),
                "l",
                Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
            )
            .join_as(
                InnerJoin,
                ("private", "academy_course_access"),
                "s",
                Expr::col(("s", "installation_id"))
                    .equals(("i", "installation_id"))
                    .and(Expr::col(("s", "release_commit")).eq(commit)),
            )
            .join_as(
                CrossJoin,
                ("private", "academy_public_branding"),
                "b",
                Expr::val(true),
            )
            .join_as(
                LeftJoin,
                ("private", "academy_pdf_release_brand"),
                "r",
                Expr::col(("r", "installation_id"))
                    .equals(("i", "installation_id"))
                    .and(Expr::col(("r", "release_commit")).equals(("s", "release_commit"))),
            )
            .and_where(path().eq("/rpc/academy_learning_action"))
            .and_where(Expr::col(("a", "operation")).eq("completion_issue"))
            .and_where(Expr::col(("a", "learner")))
            .and_where(Expr::col(("a", "writable")))
            .and_where(Expr::col(("a", "premium")))
            .and_where(Expr::col(("a", "actor")).eq(uid()))
            .and_where(Expr::col(("i", "singleton")))
            .and_where(Expr::col(("i", "edition")).ne("internal"))
            .and_where(Expr::col(("b", "singleton")))
            .and_where(Expr::col(("l", "starts_at")).lte(now()))
            .and_where(Expr::col(("l", "expires_at")).gt(now()))
            .take()
    }
}
#[path = "learning_remaining/readiness.rs"]
mod readiness;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!(
        "learning_completion_brand_facts",
        branding::learning_completion_brand_facts()
    ),
    built_view!(
        "learning_readiness_recipient",
        readiness::learning_readiness_recipient()
    ),
];

pub(super) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    use crate::commands::path;
    use sea_query::{Expr, ExprTrait, Query};
    let recipients = Query::select()
        .columns(["user_id", "id"])
        .from(("private", "learning_readiness_recipient"))
        .take();
    let recipient =
        Expr::tuple([Expr::col("user_id"), Expr::col("resource_id")]).in_subquery(recipients);
    c.install_built(
        "learning_",
        path().eq("/rpc/save_readiness_task"),
        &[(
            "readiness_notice",
            "user_id,kind,resource_id,created_at,read_at",
            "public.notifications",
            Expr::col("kind").eq("readiness_task").and(recipient),
            "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
        )],
    )
}

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for hook in HOOKS {
        let Hook {
            table,
            name,
            routine,
            privilege,
            expected,
            definition,
            guard,
            ..
        } = hook;
        let original = original_condition(login, guard);
        let prior = super::writers::activity_guard(&original);
        let signed = super::participant_hooks::fingerprint(&[
            luminovia_backend::invoice_repository::mark_signature(),
        ]);
        let condition = prior.replace(MARK_PREFIX, &format!("({MARK_PREFIX} or {signed})"));
        let verification = crate::learning_hook::LearningHook {
            table,
            name,
            routine,
            definition,
            privileged: *privilege,
            original: expected,
        }
        .verify(login, [PROBE, PREVIOUS, PRIOR]);
        write_hook_ddl(out, hook, &original, &prior, &condition, &verification)?;
    }
    Ok(())
}

pub(crate) fn trigger_pins() -> impl Iterator<Item = (String, String, String, String)> {
    HOOKS.iter().map(|h| {
        (
            h.table.to_owned(),
            h.name.to_owned(),
            h.routine.to_owned(),
            h.definition.to_owned(),
        )
    })
}

#[test]
fn transition_upgrade_preserves_prior_guards_and_scopes_typed_writers() {
    use luminovia_backend::invoice_repository::{
        attendance_signatures, certificate_activity_hooks,
    };
    use sha2::{Digest, Sha256};
    let mut buffer = Vec::new();
    install(&mut buffer, "learning_writer").unwrap();
    let script = String::from_utf8(buffer).unwrap();
    let (_, verify) = attendance_signatures();
    let certificate = certificate_activity_hooks()[0].3[0];
    for (routine, query) in [
        ("sync_legacy_attendance_register", verify),
        ("snapshot_academy_completion_pdf_brand", certificate),
    ] {
        let hook = HOOKS.iter().find(|h| h.routine == routine).unwrap();
        let upgraded = super::writers::activity_guard(hook.guard);
        let fingerprint = format!(
            "'{}'",
            luminovia_backend::hex::encode_lower(&Sha256::digest(query.as_bytes()))
        );
        assert!(upgraded.contains(&fingerprint));
        assert!(script.contains(hook.guard));
        assert!(script.contains(&upgraded));
        for other in HOOKS.iter().filter(|h| h.routine != routine) {
            assert!(!super::writers::activity_guard(other.guard).contains(&fingerprint));
        }
    }
}

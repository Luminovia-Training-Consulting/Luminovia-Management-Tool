//! Preferences digest checks and native writers share one actor-row lock.
use super::{Projection, commands::Commands};

pub(super) const PROJECTIONS: &[Projection] = &[Projection::new(
    "plan_preferences_actor",
    r#"select a.id from private.reader_identity a cross join private.reader_installation i
 where i.edition='internal' and a.operational
 and current_setting('request.path',true)='/rpc/platform_json_plan'
 and exists(select from private.reader_roles where role in ('owner','admin','management'))"#,
)];

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install(
        "plan_preferences_",
        "exists(select from private.plan_preferences_actor)",
        &[
            (
                "profile",
                "id",
                "public.profiles",
                "id=auth.uid() and active",
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                "user_id=auth.uid()",
                "select,update(role)",
            ),
        ],
    )
}

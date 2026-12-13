//! Notification ownership is independent of permission to open a target.
//! Read-state changes can touch only this actor's rows.
use super::{Projection, commands::Commands};
#[path = "inbox/general.rs"]
mod general;
pub(super) use general::GENERAL;
#[path = "inbox/replacement.rs"]
mod replacement;
pub(super) use replacement::REPLACEMENTS;
#[path = "inbox/assignments.rs"]
mod assignments;
pub(super) use assignments::ASSIGNMENTS;
#[path = "inbox/learning.rs"]
mod learning;
pub(super) use learning::LEARNING;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "notice_actor",
        r#"select a.id,a.participant,i.edition,p.locale
 from private.reader_identity a join public.profiles p on p.id=a.id
 cross join private.reader_installation i where a.operational or a.participant"#,
    ),
    Projection::new(
        "notice_items",
        r#"select id,kind,resource_id,created_at,read_at from public.notifications
 where user_id=(select id from private.notice_actor)"#,
    ),
];
pub(super) fn commands(access: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    access.install(
        "notice_write_",
        "exists(select from private.notice_actor)",
        &[
            (
                "items",
                "id,read_at",
                "public.notifications",
                "user_id=auth.uid()",
                "select,update(read_at)",
            ),
            (
                "identity",
                "singleton",
                "private.installation_identity",
                "singleton",
                "select,update(singleton)",
            ),
        ],
    )
}

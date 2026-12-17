use super::{Projection, permission};

#[path = "general/company.rs"]
mod company;
#[path = "general/content.rs"]
mod content;
#[path = "general/invites.rs"]
mod invites;
#[path = "general/work.rs"]
mod work;

pub(crate) const GENERAL: &[Projection] = &[
    built_view!("notice_invites", invites::notice_invites()),
    built_view!("notice_invoices", company::notice_invoices()),
    built_view!("notice_contacts", company::notice_contacts()),
    built_view!("notice_orders", company::notice_orders()),
    built_view!("notice_contracts", content::notice_contracts()),
    built_view!("notice_announcements", content::notice_announcements()),
    built_view!("notice_topics", content::notice_topics()),
    built_view!("notice_support", content::notice_support()),
    built_view!("notice_forum", content::notice_forum()),
    built_view!("notice_tasks", work::notice_tasks()),
    built_view!("notice_preparation", work::notice_preparation()),
    built_view!("notice_timesheets", work::notice_timesheets()),
    built_view!("notice_delivery", work::notice_delivery()),
];

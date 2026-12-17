//! The native policy may examine only the actual recipient pool of the active
//! command. These views are unavailable to API roles outside the writer session.
#[path = "notice_policy_dao.rs"]
mod dao;
use luminovia_backend::invoice_repository::notice_policy::LearningPreference;
use std::io::{self, Write};

pub(super) fn install(out: &mut impl Write, login: &str) -> io::Result<()> {
    for (name, query) in dao::view_queries() {
        dao::write_view(out, login, &name, query)?;
    }
    hooks(out, login)
}

// A skipped BEFORE trigger must not be able to turn an opted-out insert into
// a conflict update. Only exact prefiltered users and resources opt out here.
fn hooks(out: &mut impl Write, login: &str) -> io::Result<()> {
    let relay = super::notification_create::relay_insert();
    let learning = dao::kind_list(
        LearningPreference::ALL
            .into_iter()
            .flat_map(|p| p.kinds().iter().copied()),
    );
    let optional = dao::optional_when(&learning);
    for (name, func, condition, reminders) in [
        (
            "filter_optional_notification",
            "filter_optional_notification",
            optional.as_str(),
            dao::REMINDERS_WHEN,
        ),
        (
            "notifications_filter_ineligible_job_notice",
            "filter_ineligible_job_notice",
            dao::JOBS_WHEN,
            "",
        ),
    ] {
        dao::write_hook(out, login, name, func, condition, reminders, &relay)?;
    }
    Ok(())
}

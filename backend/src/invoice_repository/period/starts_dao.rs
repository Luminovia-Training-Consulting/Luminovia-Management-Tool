//! Typed source for earliest session dates. Keep old read fingerprints in
//! the installer's allowlist while deployed clients are upgraded.
use crate::invoice_repository::{
    analytics,
    builder::{statement, text, uuid_set},
    control, vacancies,
};
use sea_query::{Query, SelectStatement};
use std::sync::LazyLock;
#[derive(Clone, Copy)]
pub(in crate::invoice_repository) enum Source {
    Archive,
    Target,
    Reveal,
    Release,
    Swap,
    LibraryOffer,
    LibraryLinked,
    Analytics,
    Control,
    Forecast,
}
pub(super) fn starts(source: Source, keys: &[&str]) -> SelectStatement {
    let (table, key) = match source {
        Source::Archive => ("academy_archive_sessions", "id"),
        Source::Target => ("target_course_times", "course_run_id"),
        Source::Reveal => ("reader_release_session_times", "claim_id"),
        Source::Release => ("release_session_times", "claim_id"),
        Source::Swap => ("swap_job_times", "job_id"),
        Source::LibraryOffer => ("library_offer_slots", "job_id"),
        Source::LibraryLinked => ("library_linked_sessions", "course_run_id"),
        Source::Analytics => ("analytics_job_times", "job_id"),
        Source::Control => ("control_job_times", "job_id"),
        Source::Forecast => ("forecast_schedule", "job_id"),
    };
    Query::select()
        .expr_as(text(key), "claim_id")
        .expr_as(text("starts_at"), "starts_at")
        .from(("private", table))
        .and_where(uuid_set(key, keys))
        .take()
}
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 8]> = LazyLock::new(|| {
        [
            Source::Archive,
            Source::Target,
            Source::Reveal,
            Source::Release,
            Source::Swap,
            Source::LibraryOffer,
            Source::Analytics,
            Source::Control,
        ]
        .map(|s| statement(&starts(s, &[])).0.0)
    });
    static LIST: LazyLock<[&str; 20]> = LazyLock::new(|| {
        [
            ARCHIVE_STARTS,
            &SQL[0],
            TARGET_STARTS,
            &SQL[1],
            REVEAL_STARTS,
            &SQL[2],
            RELEASE_STARTS,
            &SQL[3],
            SWAP_STARTS,
            &SQL[4],
            LIBRARY_OFFER_SLOTS,
            &SQL[5],
            analytics::JOBS,
            analytics::signatures("analytics_job_times")[0],
            vacancies::ANALYTICS_TIMES,
            &SQL[6],
            control::JOBS,
            control::job_signature(),
            vacancies::CONTROL_TIMES,
            &SQL[7],
        ]
    });
    match view {
        "academy_archive_sessions" => &LIST[0..2],
        "target_course_times" => &LIST[2..4],
        "reader_release_session_times" => &LIST[4..6],
        "release_session_times" => &LIST[6..8],
        "swap_job_times" => &LIST[8..10],
        "library_offer_slots" => &LIST[10..12],
        "analytics_job_times" => &LIST[12..16],
        "control_job_times" => &LIST[16..20],
        _ => &[],
    }
}

const LIBRARY_OFFER_SLOTS: &str = "select job_id::text as claim_id,starts_at::text from private.library_offer_slots where job_id=any($1::text[]::uuid[])";

const ARCHIVE_STARTS: &str = "select id::text as claim_id,starts_at::text from private.academy_archive_sessions where id=any($1::text[]::uuid[])";

const TARGET_STARTS: &str = "select course_run_id::text as claim_id,starts_at::text from private.target_course_times where course_run_id=any($1::text[]::uuid[])";

const REVEAL_STARTS: &str = "select claim_id::text as claim_id,starts_at::text from private.reader_release_session_times where claim_id=any($1::text[]::uuid[])";

const RELEASE_STARTS: &str = "select claim_id::text,starts_at::text from private.release_session_times where claim_id=any($1::text[]::uuid[])";

const SWAP_STARTS: &str = "select job_id::text as claim_id,starts_at::text from private.swap_job_times where job_id=any($1::text[]::uuid[])";

pub(super) async fn earliest(
    db: &mut sqlx::PgConnection,
    source: Source,
    ids: &[&str],
) -> Result<std::collections::HashMap<String, jiff::Timestamp>, super::ReadError> {
    let (sql, args) = statement(&starts(source, ids));
    super::claim_starts(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn set_validated_zone(
    db: &mut sqlx::PgConnection,
    name: &str,
) -> Result<(), super::ReadError> {
    local_context!(db, "validated_zone" => name).await?;
    Ok(())
}

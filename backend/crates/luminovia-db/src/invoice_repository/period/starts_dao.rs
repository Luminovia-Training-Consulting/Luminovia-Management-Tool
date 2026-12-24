//! Typed source for earliest session dates. Keep old read fingerprints in
//! the installer's allowlist while deployed clients are upgraded.
use crate::invoice_repository::{
    analytics,
    builder::{statement, text, uuid_set},
    control,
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
    static LIST: LazyLock<[&str; 11]> = LazyLock::new(|| {
        let analytics_jobs = analytics::signatures("analytics_job_times");
        [
            &SQL[0],
            &SQL[1],
            &SQL[2],
            &SQL[3],
            &SQL[4],
            &SQL[5],
            analytics_jobs[0],
            analytics_jobs[1],
            &SQL[6],
            control::job_signature(),
            &SQL[7],
        ]
    });
    match view {
        "academy_archive_sessions" => &LIST[..1],
        "target_course_times" => &LIST[1..2],
        "reader_release_session_times" => &LIST[2..3],
        "release_session_times" => &LIST[3..4],
        "swap_job_times" => &LIST[4..5],
        "library_offer_slots" => &LIST[5..6],
        "analytics_job_times" => &LIST[6..9],
        "control_job_times" => &LIST[9..11],
        _ => &[],
    }
}

#[test]
fn current_signatures_remain_bound_to_their_own_reader() {
    for (view, source) in [
        ("academy_archive_sessions", Source::Archive),
        ("target_course_times", Source::Target),
        ("reader_release_session_times", Source::Reveal),
        ("release_session_times", Source::Release),
        ("swap_job_times", Source::Swap),
        ("library_offer_slots", Source::LibraryOffer),
        ("analytics_job_times", Source::Analytics),
        ("control_job_times", Source::Control),
    ] {
        let (sql, args) = statement(&starts(source, &["first", "second"]));
        let allowed = signatures(view);
        assert!(allowed.contains(&sql.0.as_str()), "{view}");
        assert_eq!(args.0.0.len(), 1);
        assert!(allowed.iter().all(|q| q.contains(view)));
    }
    assert!(signatures("unknown").is_empty());
}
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

//! Bounded, resumable per-course xAPI export windows.
use super::*;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const BUDGET: usize = 12;

#[derive(Serialize)]
pub(super) struct Report {
    pub(super) course: String,
    pub(super) through: String,
    pub(super) submitted: u64,
    pub(super) retries: u64,
    pub(super) failure: Value,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) monitor_failed: bool,
}

pub(super) async fn dispatch(
    courses: &[super::state::Course],
    state: &mut super::state::Checkpoint,
    path: &Path,
    portal: &super::portal::Portal,
    lrs: &super::delivery::Lrs,
    now: i64,
) -> Result<Vec<Report>> {
    let latest = now.saturating_sub(5 * 60_000);
    let mut reports = Vec::with_capacity(courses.len());
    for course in courses {
        let configured = millis(&course.from)?;
        let previous = millis(state.courses.get(&course.id).unwrap_or(&course.from))?;
        let mut next = configured.max(previous);
        let mut remaining = BUDGET;
        let mut report = Report {
            course: course.id.clone(),
            through: iso(next)?,
            submitted: 0,
            retries: 0,
            failure: Value::Null,
            monitor_failed: false,
        };
        while next < latest && remaining > 0 {
            let anchor = iso(next)?;
            let configured_start = iso(configured)?;
            let resume = state
                .pending
                .get(&course.id)
                .filter(|p| p.anchor == anchor && p.configured_start == configured_start)
                .map(|p| p.ranges.clone());
            let mut pending = resume
                .unwrap_or_else(|| vec![(configured.max(next - HOUR), (next + DAY).min(latest))]);
            if pending.is_empty() {
                break;
            }
            let until = pending.last().map(|r| r.1).unwrap_or(next);
            if until > latest {
                break;
            }
            let initial_start = pending[0].0;
            while !pending.is_empty() && remaining > 0 {
                remaining -= 1;
                let (lower, upper) = pending[0];
                let later = pending[1..].to_vec();
                match portal.export(&course.id, &iso(lower)?, &iso(upper)?).await {
                    Ok(None) => {
                        let midpoint = lower + (upper - lower) / 2;
                        if midpoint == lower {
                            report.failure = json!("window_too_dense");
                            break;
                        }
                        pending = vec![(lower, midpoint), (midpoint, upper)];
                        pending.extend(later);
                    }
                    Err(_) => {
                        report.failure = json!("export_or_checkpoint");
                        break;
                    }
                    Ok(Some(archive)) => match lrs.send(&archive).await {
                        Err(_) => {
                            report.failure = json!("export_or_checkpoint");
                            break;
                        }
                        Ok(receipt) => {
                            report.submitted += receipt.submitted;
                            report.retries += receipt.retries;
                            if !receipt.failure.is_null() {
                                report.failure = receipt.failure;
                                break;
                            }
                            pending = later;
                        }
                    },
                }
            }
            if !pending.is_empty() {
                if report.failure.is_null() || pending[0].0 > initial_start {
                    let mut next_state = state.clone();
                    next_state.pending.insert(
                        course.id.clone(),
                        super::state::Pending {
                            configured_start,
                            anchor,
                            ranges: pending,
                        },
                    );
                    if super::state::save(path, &next_state).is_err() {
                        report.failure = json!("export_or_checkpoint");
                        break;
                    }
                    *state = next_state;
                }
                if report.failure.is_null() {
                    report.failure = json!("window_budget");
                }
                break;
            }
            let completed = iso(until)?;
            let mut next_state = state.clone();
            next_state
                .courses
                .insert(course.id.clone(), completed.clone());
            next_state.pending.remove(&course.id);
            if super::state::save(path, &next_state).is_err() {
                report.failure = json!("export_or_checkpoint");
                break;
            }
            *state = next_state;
            report.through = completed;
            next = until;
        }
        reports.push(report);
    }
    Ok(reports)
}

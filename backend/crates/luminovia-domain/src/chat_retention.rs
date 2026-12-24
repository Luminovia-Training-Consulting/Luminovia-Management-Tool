//! Common elapsed-time policy for room settings, archived reads and deletion.
//! Retention is not a local-day rule. A DST change never shifts the deadline.
use jiff::{SignedDuration, Timestamp};

pub const PERIODS: [i32; 4] = [0, 8, 168, 336];

#[derive(Clone, Copy)]
pub struct Retention {
    hours: i32,
    since: Option<Timestamp>,
}

impl Retention {
    pub fn at(observed: Timestamp, hours: i32) -> Option<Self> {
        if !PERIODS.contains(&hours) {
            return None;
        }
        let since = if hours == 0 {
            None
        } else {
            Some(
                observed
                    .checked_sub(SignedDuration::from_hours(i64::from(hours)))
                    .ok()?,
            )
        };
        Some(Self { hours, since })
    }
    pub fn expired(self, created: Timestamp) -> bool {
        self.since.is_some_and(|at| created <= at)
    }
    pub fn boundary(self) -> String {
        self.since
            .map(|t| t.to_string())
            .unwrap_or_else(|| "-infinity".into())
    }
    pub fn hours(self) -> i32 {
        self.hours
    }
}

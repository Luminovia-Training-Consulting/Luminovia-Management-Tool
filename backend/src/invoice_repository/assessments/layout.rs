//! The assessment reader only sees redacted one-based ordinals. The same
//! persisted zero-based draw governs display, draft validation and scoring.
use super::{INVALID, Result};

pub(in crate::invoice_repository) const MAX_QUESTIONS: usize = 20;
pub(super) const MAX_OPTIONS: usize = 6;

pub(super) fn counts(shape: impl IntoIterator<Item = (i64, Option<i64>)>) -> Result<Vec<i32>> {
    let mut result = Vec::new();
    for (question, choice) in shape {
        let current = result.len() as i64;
        if question == current + 1 && result.len() < MAX_QUESTIONS {
            result.push(0_i32);
        } else if question != current {
            return Err(INVALID);
        }
        let count = result.last_mut().ok_or(INVALID)?;
        if choice != Some(i64::from(*count) + 1) || *count >= MAX_OPTIONS as i32 {
            return Err(INVALID);
        }
        *count += 1;
    }
    if result.is_empty() || result.iter().any(|n| *n < 2) {
        return Err(INVALID);
    }
    Ok(result)
}

pub(in crate::invoice_repository) fn selection(
    positions: &[i32],
    expected: i32,
    available: usize,
) -> Result<Vec<usize>> {
    if !(1..=MAX_QUESTIONS).contains(&available)
        || positions.is_empty()
        || positions.len() >= available
        || usize::try_from(expected).ok() != Some(positions.len())
    {
        return Err(INVALID);
    }
    let mut seen = [false; MAX_QUESTIONS];
    positions
        .iter()
        .map(|n| {
            let i = usize::try_from(*n).map_err(|_| INVALID)?;
            if i >= available || std::mem::replace(&mut seen[i], true) {
                return Err(INVALID);
            }
            Ok(i)
        })
        .collect()
}

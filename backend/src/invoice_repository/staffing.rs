//! One staffing decision for the training overview, course checklist and alerts.
//! Borrow identifiers from the caller and preserve the original timestamp
//! strings for checklist fingerprints. Match slots by actual instants.
use super::{MAX_PAYMENTS, ReadError};
use crate::hex::encode_lower;
use jiff::Timestamp;
use md5::{Digest, Md5};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

type Window = (Timestamp, Timestamp);
type Position<'a> = (&'a str, Window);
type Session<'a> = (Window, &'a str, &'a str, BTreeSet<&'a str>);

#[derive(Default)]
pub(super) struct Coverage<'a> {
    slots: BTreeMap<&'a str, Session<'a>>,
    by_time: HashMap<Window, Vec<&'a str>>,
    positions: HashMap<Position<'a>, HashSet<Option<&'a str>>>,
    assignments: HashSet<(Position<'a>, &'a str)>,
}
impl<'a> Coverage<'a> {
    pub(super) fn session(
        &mut self,
        id: &'a str,
        time: Window,
        start: &'a str,
        end: &'a str,
    ) -> Result<(), ReadError> {
        let (window, first, last, _) = self.slots.entry(id).or_insert_with(|| {
            self.by_time.entry(time).or_default().push(id);
            (time, start, end, BTreeSet::new())
        });
        if (*window, *first, *last) != (time, start, end) {
            return Err(ReadError::Invalid);
        }
        Ok(())
    }
    pub(super) fn position(&mut self, job: &'a str, time: Window, session: Option<&'a str>) {
        self.positions
            .entry((job, time))
            .or_default()
            .insert(session);
    }
    pub(super) fn assignment(&mut self, job: &'a str, time: Window, teacher: &'a str) {
        self.assignments.insert(((job, time), teacher));
    }
    pub(super) fn receipt(mut self) -> Result<Option<Receipt>, ReadError> {
        // Only legacy positions without a session reference match every
        // simultaneous slot. Cap expanded work even for pathological overlaps.
        let mut remaining = MAX_PAYMENTS;
        for (key @ (_, time), person) in self.assignments {
            let Some(ids) = self.positions.get(&key) else {
                continue;
            };
            let mut assign = |id: &str| -> Result<(), ReadError> {
                remaining = remaining.checked_sub(1).ok_or(ReadError::TooLarge)?;
                if let Some((window, _, _, people)) = self.slots.get_mut(id)
                    && *window == time
                {
                    people.insert(person);
                }
                Ok(())
            };
            if ids.contains(&None) {
                if let Some(simultaneous) = self.by_time.get(&time) {
                    for id in simultaneous {
                        assign(id)?;
                    }
                }
            } else {
                for id in ids.iter().flatten() {
                    assign(id)?;
                }
            }
        }
        if self.slots.is_empty() {
            return Ok(None);
        }
        let mut complete = true;
        // Preserve the stored checklist byte format without allocating the two
        // concatenated lists. These digests detect edits, not authentication.
        let mut times = Md5::new();
        let mut labels = Md5::new();
        for (index, (id, (_, start, end, people))) in self.slots.into_iter().enumerate() {
            if index != 0 {
                times.update(b"|");
                labels.update(b"|");
            }
            for part in [id, ":", start, ":", end] {
                times.update(part.as_bytes());
            }
            labels.update(id.as_bytes());
            labels.update(b":");
            // A confirmed but unstaffed session has an empty suffix, not {}.
            if people.is_empty() {
                complete = false;
                continue;
            }
            labels.update(b"{");
            for (i, person) in people.into_iter().enumerate() {
                if i != 0 {
                    labels.update(b",");
                }
                labels.update(person.as_bytes());
            }
            labels.update(b"}");
        }
        Ok(Some(Receipt {
            complete,
            schedule: encode_lower(&times.finalize()),
            staffing: encode_lower(&labels.finalize()),
        }))
    }
}

pub(super) struct Receipt {
    pub(super) complete: bool,
    pub(super) schedule: String,
    pub(super) staffing: String,
}
impl Receipt {
    pub(super) fn matches(&self, schedule: Option<&str>, staffing: Option<&str>) -> bool {
        self.complete
            && schedule == Some(self.schedule.as_str())
            && staffing == Some(self.staffing.as_str())
    }
}

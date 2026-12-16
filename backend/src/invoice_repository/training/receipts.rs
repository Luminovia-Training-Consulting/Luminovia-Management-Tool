//! Stable identifiers for existing acknowledgements. These are legacy change
//! detectors only. Authentication and task access are independent of the digest.
#[path = "receipts/dao.rs"]
mod dao;

use super::{
    HashMap, HashSet, PgConnection, ReadError, Timestamp, Value, json, operations::Course, stamp,
    utc,
};

pub(in crate::invoice_repository) fn fingerprint(source: &str) -> String {
    super::super::request_keys::fingerprint(source.as_bytes())
}
pub(in crate::invoice_repository) fn epoch(at: Timestamp) -> String {
    let n = at.as_microsecond();
    let sign = if n < 0 { "-" } else { "" };
    format!(
        "{sign}{}.{:06}",
        n.unsigned_abs() / 1000000,
        n.unsigned_abs() % 1000000
    )
}

// Match the historical decimal representation of extract(epoch)/60.
// Fractional minutes are rounded once per slot, before applying capacity.
// Only receipt keys require this precision. Display totals use elapsed time.
#[derive(Default)]
pub(super) struct Minutes {
    scale: u32,
    required: i128,
    missing: i128,
}
impl Minutes {
    pub(super) fn add(&mut self, us: i64, required: i64, assigned: i64) -> Result<(), ReadError> {
        let scale = match us {
            600_000_000_000.. => 12,
            60_000_000.. => 16,
            6_000.. => 20,
            _ => 24,
        };
        let new_scale = self.scale.max(scale);
        let rescale = 10i128.pow(new_scale - self.scale);
        let duration = (i128::from(us) * 10i128.pow(scale - 6) + 30) / 60;
        let units = duration * 10i128.pow(new_scale - scale);
        let add = |total: i128, count: i64| {
            total
                .checked_mul(rescale)?
                .checked_add(units.checked_mul(i128::from(count))?)
        };
        self.required = add(self.required, required).ok_or(ReadError::Invalid)?;
        self.missing = add(self.missing, required - assigned).ok_or(ReadError::Invalid)?;
        self.scale = new_scale;
        Ok(())
    }
    pub(super) fn revision(&self) -> String {
        let divisor = 10i128.pow(self.scale);
        let display = |n: i128| {
            format!(
                "{}.{:0width$}",
                n / divisor,
                n % divisor,
                width = self.scale as usize
            )
        };
        format!("{}/{}", display(self.required), display(self.missing))
    }
}
type Key = (String, String);
struct Task {
    active: bool,
    receipt: String,
    detail: Value,
}
#[derive(Default)]
pub(super) struct History {
    acks: HashSet<(String, String, String)>,
    tasks: HashMap<Key, Vec<Task>>,
}
impl History {
    pub(super) async fn load(db: &mut PgConnection, ids: &[String]) -> Result<Self, ReadError> {
        let mut history = Self::default();
        history.acks.extend(dao::receipts(db, ids).await?);
        for r in dao::escalations(db, ids).await? {
            let due = r.due_at.as_deref().map(stamp).transpose()?.map(utc);
            let task = Task {
                active: matches!(r.state.as_str(), "open" | "doing"),
                receipt: r.fingerprint,
                detail: json!({"id":r.id,"state":r.state,"due_at":due,"assignee":r.assignee}),
            };
            history
                .tasks
                .entry((r.run, r.issue))
                .or_default()
                .push(task);
        }
        Ok(history)
    }
    pub(super) fn issue(&self, c: &Course, code: &str, revision: &str) -> Value {
        let key = fingerprint(&format!("{}/{}/{code}/{revision}", c.id, epoch(c.start)));
        let acknowledged = self
            .acks
            .contains(&(c.id.clone(), code.into(), key.clone()));
        let escalation = self
            .tasks
            .get(&(c.id.clone(), code.into()))
            .and_then(|tasks| {
                tasks
                    .iter()
                    .find(|t| t.active)
                    .or_else(|| tasks.iter().find(|t| t.receipt == key))
            })
            .map(|t| &t.detail);
        json!({"run_id":c.id,"title":c.title,"starts_at":utc(c.start),"code":code,"fingerprint":key,"acknowledged":acknowledged,"escalation":escalation})
    }
}

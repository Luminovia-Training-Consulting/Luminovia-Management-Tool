//! Hold the invoice lock while reconstructing the same signed balance as the
//! read side. Index only the requested movement family. Reversal order does
//! not matter, including events with identical timestamps.
use super::{Balance, Entry, ReadError, cents, dao};
use crate::invoice_repository::period::stamp;
use jiff::Timestamp;
use sqlx::{PgConnection, Row};
use std::collections::{HashMap, HashSet};
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const BAD: ReadError = ReadError::BadRequest;
const STALE: ReadError = ReadError::Conflict;
struct Recorded {
    amount: i128,
    // Credit note UUID for credits, bank reference for cash movements.
    key: String,
    paid_at: Option<Timestamp>,
}
pub(in crate::invoice_repository) struct Position {
    balance: Balance,
    kind: Entry,
    entries: HashMap<String, Recorded>,
    reversed: HashSet<String>,
    ascii: bool,
}
impl Position {
    pub(in crate::invoice_repository) async fn load(
        db: &mut PgConnection,
        invoice: &str,
        kind: Entry,
    ) -> Result<Self> {
        let (total, locale) = dao::lock(db, invoice).await?.ok_or(DENIED)?;
        let mut position = Self {
            balance: Balance {
                original: i128::from(cents(&total)?),
                ..Default::default()
            },
            kind,
            entries: HashMap::new(),
            reversed: HashSet::new(),
            ascii: matches!(locale.as_str(), "C" | "POSIX"),
        };
        for family in [Entry::Credit, Entry::Payment, Entry::Refund] {
            // A writer does not need ordered history, reason text or PDF references.
            let scope = if kind == family {
                dao::Scope::Posting
            } else {
                dao::Scope::Balance
            };
            for row in dao::entries(db, invoice, family, scope).await? {
                let signed = family.apply(&row, &mut position.balance)?;
                if kind != family {
                    continue;
                }
                if let Some(source) = row.try_get::<Option<String>, _>("reverses_id")? {
                    if !position.reversed.insert(source) {
                        return Err(INVALID);
                    }
                    continue;
                }
                let key = match family {
                    Entry::Credit => row.try_get("credit_note_id")?,
                    _ => row.try_get("reference")?,
                };
                let paid_at = match family {
                    Entry::Payment => Some(stamp(row.try_get("paid_at")?)?),
                    _ => None,
                };
                position.entries.insert(
                    row.try_get("id")?,
                    Recorded {
                        amount: signed,
                        key,
                        paid_at,
                    },
                );
            }
        }
        if position
            .reversed
            .iter()
            .any(|id| !position.entries.contains_key(id))
        {
            return Err(INVALID);
        }
        Ok(position)
    }
    fn active(&self) -> impl Iterator<Item = &Recorded> {
        self.entries
            .iter()
            .filter(|(id, _)| !self.reversed.contains(*id))
            .map(|(_, value)| value)
    }
    fn source(&self, id: &str) -> Result<&Recorded> {
        let payment = self.kind == Entry::Payment;
        let row = self
            .entries
            .get(id)
            .ok_or(if payment { BAD } else { DENIED })?;
        if self.reversed.contains(id) {
            return Err(if payment { BAD } else { STALE });
        }
        if self.kind != Entry::Refund
            && self.balance.refunded
                > (self.balance.received - self.balance.net() - row.amount).max(0)
        {
            return Err(STALE);
        }
        Ok(row)
    }
    pub(in crate::invoice_repository) fn reverse_credit(&self, id: &str) -> Result<String> {
        if self.kind != Entry::Credit {
            return Err(INVALID);
        }
        Ok(self.source(id)?.key.clone())
    }
    pub(in crate::invoice_repository) fn reverse_cash(&self, id: &str) -> Result<i128> {
        if self.kind == Entry::Credit {
            return Err(INVALID);
        }
        Ok(self.source(id)?.amount)
    }
    pub(in crate::invoice_repository) fn check_credit(
        &self,
        note: &str,
        amount: i128,
    ) -> Result<()> {
        if self.kind != Entry::Credit {
            return Err(INVALID);
        }
        if self.active().any(|item| item.key == note) {
            return Err(STALE);
        }
        if amount > self.balance.net() {
            return Err(BAD);
        }
        Ok(())
    }
    pub(in crate::invoice_repository) fn check_cash(
        &self,
        memo: &str,
        amount: i128,
        at: &str,
    ) -> Result<()> {
        let payment = self.kind == Entry::Payment;
        if self.kind == Entry::Credit {
            return Err(INVALID);
        }
        let time = at.parse::<Timestamp>().map_err(|_| BAD)?;
        if !payment && amount > self.balance.refund_due() {
            return Err(STALE);
        }
        let folded = (!self.ascii).then(|| memo.to_lowercase());
        if self.active().any(|item| {
            if payment && (item.amount != amount || item.paid_at != Some(time)) {
                return false;
            }
            match &folded {
                None => item.key.eq_ignore_ascii_case(memo),
                Some(key) => item.key.to_lowercase() == *key,
            }
        }) {
            return Err(STALE);
        }
        if payment && self.balance.received + amount > self.balance.original {
            return Err(BAD);
        }
        Ok(())
    }
}

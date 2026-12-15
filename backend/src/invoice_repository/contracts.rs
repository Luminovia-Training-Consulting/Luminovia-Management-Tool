//! Resolve an entire course against one version, never a mixture of contracts.
use super::{ReadError, period::stamp};
use sqlx::{Row, postgres::PgRow};
use std::collections::HashMap;

/// Personal prerequisites for an actionable offer. The job's legacy
/// requires_contract flag describes terms, not permission to accept.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Prerequisites {
    Exempt,
    MissingCv,
    CheckContract,
}

impl Prerequisites {
    pub(super) fn new(exempt: bool, cv: bool) -> Self {
        if exempt {
            Self::Exempt
        } else if cv {
            Self::CheckContract
        } else {
            Self::MissingCv
        }
    }
    pub(super) fn person(person: &PgRow) -> Result<Self, ReadError> {
        Ok(Self::new(person.try_get("exempt")?, person.try_get("cv")?))
    }
    pub(super) fn satisfied(self, covered: bool) -> bool {
        self == Self::Exempt || (self == Self::CheckContract && covered)
    }
    pub(super) async fn current(db: &mut sqlx::PgConnection) -> Result<Self, ReadError> {
        let (exempt, cv) = sqlx::query_as("select exempt,cv from private.notice_teacher")
            .fetch_one(db)
            .await?;
        Ok(Self::new(exempt, cv))
    }
}

pub(super) async fn current_versions(db: &mut sqlx::PgConnection) -> Result<Vec<PgRow>, ReadError> {
    super::period::bounded(
        sqlx::query(
            "select id::text,parent_contract_id::text,version as contract_version,
        effective_from::text,expires_at::text,status,revoked_at is not null as revoked
        from private.notice_agreements limit 50001",
        )
        .fetch_all(db)
        .await?,
    )
}

enum Link<'a> {
    Parent(Option<&'a str>),
    Checked(bool),
}

/// One teacher, newest version first. Materialize date cutoffs lazily so a
/// single allocation never parses superseded versions it cannot use.
pub(super) struct Versions<'a> {
    links: HashMap<&'a str, Link<'a>>,
    remaining: std::vec::IntoIter<(i32, &'a PgRow)>,
    cutoffs: Vec<(i64, &'a PgRow)>,
}

impl<'a> Versions<'a> {
    pub(super) fn new(rows: &'a [PgRow]) -> Result<Self, ReadError> {
        let mut links = HashMap::with_capacity(rows.len());
        let mut ordered = Vec::with_capacity(rows.len());
        for row in rows {
            ordered.push((row.try_get::<i32, _>("contract_version")?, row));
            let link = if row.try_get::<bool, _>("revoked")? {
                Link::Checked(false)
            } else {
                Link::Parent(row.try_get("parent_contract_id")?)
            };
            if links.insert(row.try_get("id")?, link).is_some() {
                return Err(ReadError::Invalid);
            }
        }
        ordered.sort_unstable_by_key(|(version, _)| std::cmp::Reverse(*version));
        if ordered.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return Err(ReadError::Invalid);
        }
        Ok(Self {
            links,
            remaining: ordered.into_iter(),
            cutoffs: Vec::new(),
        })
    }

    fn valid_chain(&mut self, mut id: &'a str) -> bool {
        let mut path = Vec::new();
        let valid = loop {
            let Some(link) = self.links.get_mut(id) else {
                break false;
            };
            // A second visit before resolving the path is a cycle.
            match std::mem::replace(link, Link::Checked(false)) {
                Link::Checked(value) => {
                    *link = Link::Checked(value);
                    break value;
                }
                Link::Parent(parent) => {
                    path.push(id);
                    let Some(next) = parent else { break true };
                    id = next;
                }
            }
        };
        if valid {
            for key in path {
                self.links.insert(key, Link::Checked(true));
            }
        }
        valid
    }

    pub(super) fn covering(&mut self, first: i64, last: i64) -> Result<Option<&'a str>, ReadError> {
        // A lower version can only win if it starts earlier than every
        // higher version. This also handles backdated amendments.
        if self.cutoffs.last().is_none_or(|(at, _)| *at > first) {
            for (_, row) in self.remaining.by_ref() {
                let start = stamp(row.try_get("effective_from")?)?.as_microsecond();
                if self.cutoffs.last().is_none_or(|(at, _)| start < *at) {
                    self.cutoffs.push((start, row));
                }
                if start <= first {
                    break;
                }
            }
        }
        let index = self.cutoffs.partition_point(|(at, _)| *at > first);
        let Some(&(_, row)) = self.cutoffs.get(index) else {
            return Ok(None);
        };
        let end = row
            .try_get::<Option<&str>, _>("expires_at")?
            .map(stamp)
            .transpose()?;
        if row.try_get::<&str, _>("status")? != "active"
            || end.is_some_and(|t| t.as_microsecond() < last)
        {
            return Ok(None);
        }
        let id = row.try_get("id")?;
        Ok(self.valid_chain(id).then_some(id))
    }
}

pub(super) fn coverage(rows: &[PgRow], first: i64, last: i64) -> Result<Option<String>, ReadError> {
    Ok(Versions::new(rows)?
        .covering(first, last)?
        .map(str::to_owned))
}

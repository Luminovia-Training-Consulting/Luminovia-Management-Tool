//! UUID ownership rules have two representations. Scope fingerprints keep
//! the original spelling, order and duplicates. Execution uses only fixed
//! column identifiers and separately bound values from the rebuilt scope.
use super::{LIMIT, ReadError, Result, uuid};
use sea_query::{Expr, ExprTrait, extension::postgres::PgFunc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Key {
    Id,
    Job,
    Claim,
    Withdrawal,
    Invoice,
    Document,
}

// Render a frozen key set once even if multiple projections refer to it.
pub(super) struct Keys(String);

impl Keys {
    pub(super) fn new(ids: &[String]) -> Self {
        Self(super::scope::array(ids))
    }
}

impl std::fmt::Display for Keys {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.0)
    }
}

impl Key {
    fn column(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Job => "job_id",
            Self::Claim => "claim_id",
            Self::Withdrawal => "withdrawal_id",
            Self::Invoice => "invoice_id",
            Self::Document => "document_id",
        }
    }

    pub(super) fn one(self, id: &str) -> String {
        format!("x.{}='{id}'::uuid", self.column())
    }

    pub(super) fn many(self, ids: &Keys) -> String {
        format!("x.{}=any({ids})", self.column())
    }
}

pub(super) fn ledger(job: &str, claims: &Keys) -> String {
    format!("{} and {}", Key::Job.one(job), Key::Claim.many(claims))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Column {
    alias: &'static str,
    key: Key,
}

impl Column {
    fn parse(input: &str) -> Option<(Self, &str)> {
        let (alias, rest) = input.split_once('.')?;
        let alias = match alias {
            "x" => "x",
            "y" => "y",
            _ => return None,
        };
        let (field, rest) = rest.split_once('=')?;
        let key = [
            Key::Id,
            Key::Job,
            Key::Claim,
            Key::Withdrawal,
            Key::Invoice,
            Key::Document,
        ]
        .into_iter()
        .find(|k| k.column() == field)?;
        Some((Self { alias, key }, rest))
    }

    fn expr(self) -> Expr {
        Expr::col((self.alias, self.key.column()))
    }

    fn matches(self, values: Vec<String>) -> Expr {
        self.expr().eq(PgFunc::any(
            Expr::val(values).cast_as("text[]").cast_as("uuid[]"),
        ))
    }
}

pub(super) fn uuid_values(value: &str) -> Result<Vec<String>> {
    if value.is_empty() {
        return Ok(vec![]);
    }
    value.split(',').map(uuid).collect()
}

fn one(input: &str) -> Option<(&str, &str)> {
    input.strip_prefix('\'')?.split_once("'::uuid")
}

fn many(input: &str) -> Option<(&str, &str)> {
    input.strip_prefix("any('{")?.split_once("}'::uuid[])")
}

// Only flatten disjunctions of UUID comparisons on the same column.
// Scope::merge and Scope::selector can each add parentheses. Walk them
// iteratively so large batches do not create a recursive expression tree.
pub(super) fn lower(input: &str) -> Result<Option<Expr>> {
    let mut ids = Vec::new();
    let mut column = None;
    let mut depth = 0usize;
    let mut scalar = false;
    for (index, arm) in input.split(" or ").enumerate() {
        let body = arm.trim_start_matches('(');
        depth += arm.len() - body.len();
        let Some((field, value)) = Column::parse(body) else {
            return Ok(None);
        };
        if column.is_some_and(|existing| existing != field) {
            return Ok(None);
        }
        column = Some(field);
        if index >= LIMIT {
            return Err(ReadError::TooLarge);
        }
        let tail = if let Some((id, tail)) = one(value) {
            // The ledger requires both ownership checks. Never combine
            // claim sets belonging to different jobs.
            if let Some(rhs) = tail.strip_prefix(" and ") {
                if index != 0 || field.key != Key::Job || arm.len() != input.len() {
                    return Ok(None);
                }
                let Some((claim, rhs)) = Column::parse(rhs) else {
                    return Ok(None);
                };
                let Some((values, suffix)) = many(rhs) else {
                    return Ok(None);
                };
                if claim.alias != field.alias
                    || claim.key != Key::Claim
                    || suffix.len() != depth
                    || !suffix.bytes().all(|c| c == b')')
                {
                    return Ok(None);
                }
                let job = crate::invoice_repository::builder::uuid(&uuid(id)?);
                return Ok(Some(
                    field
                        .expr()
                        .eq(job)
                        .and(claim.matches(uuid_values(values)?)),
                ));
            }
            if !tail.bytes().all(|c| c == b')') {
                return Ok(None);
            }
            scalar = index == 0;
            ids.push(uuid(id)?);
            tail
        } else if let Some((values, tail)) = many(value) {
            if !tail.bytes().all(|c| c == b')') {
                return Ok(None);
            }
            scalar = false;
            ids.extend(uuid_values(values)?);
            tail
        } else {
            return Ok(None);
        };
        let Some(next) = depth.checked_sub(tail.len()) else {
            return Ok(None);
        };
        depth = next;
    }
    if depth != 0 {
        return Ok(None);
    }
    Ok(column.map(|field| {
        if scalar {
            field
                .expr()
                .eq(crate::invoice_repository::builder::uuid(&ids[0]))
        } else {
            field.matches(ids)
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invoice_repository::{builder::statement, deletion_review::Scope};
    use sea_query::Query;

    const A: &str = "11111111-0000-4000-8000-000000000001";
    const B: &str = "22222222-0000-4000-8000-000000000002";

    fn compiled(input: &str) -> (String, usize) {
        let condition = lower(input).unwrap().expect("expected typed filter");
        let (sql, args) = statement(Query::select().expr(condition));
        assert!(!sql.0.contains(A) && !sql.0.contains(B));
        (sql.0, args.0.0.len())
    }

    #[test]
    fn fingerprint_preserves_order_and_duplicates_but_binds_once() {
        let mut scope = Scope::default();
        for id in [B, A, B] {
            scope.add("public.jobs", Key::Id.one(id));
        }
        let original = format!("(x.id='{B}'::uuid) or (x.id='{A}'::uuid) or (x.id='{B}'::uuid)");
        assert_eq!(scope.selector("public.jobs").unwrap(), original);
        scope.merge();
        scope.merge();
        let input = scope.selector("public.jobs").unwrap();
        assert_eq!(input, format!("(({original}))"));
        let (sql, args) = compiled(&input);
        assert!(sql.contains(r#""x"."id""#));
        assert_eq!(args, 1);
        assert_eq!(compiled(&Key::Withdrawal.many(&Keys::new(&[]))).1, 1);
        assert_eq!(
            compiled(&Key::Claim.many(&Keys::new(&[A.to_owned(), B.to_owned()]))).1,
            1
        );
    }

    #[test]
    fn parent_ledger_keeps_both_checks_and_the_parent_alias() {
        let input = ledger(A, &Keys::new(&[B.to_owned()]));
        assert_eq!(
            input,
            format!("x.job_id='{A}'::uuid and x.claim_id=any('{{{B}}}'::uuid[])")
        );
        let (sql, n) = compiled(&format!("(({}))", input.replace("x.", "y.")));
        assert_eq!(n, 2);
        assert!(sql.contains(r#""y"."job_id""#) && sql.contains(r#""y"."claim_id""#));
        assert!(sql.contains(" AND "));
    }

    #[test]
    fn mixed_guards_are_never_partially_lowered() {
        for input in [
            format!("x.job_id='{A}'::uuid and x.enabled"),
            format!("x.job_id='{A}'::uuid or x.claim_id='{B}'::uuid"),
            format!("x.id='{A}'::uuid or y.id='{B}'::uuid"),
            format!("x.job_id='{A}'::uuid and y.claim_id=any('{{{B}}}'::uuid[])"),
            format!("(x.id='{A}'::uuid"),
        ] {
            assert!(lower(&input).unwrap().is_none());
        }
        assert!(lower("x.job_id='broken'::uuid").is_err());
        assert!(lower("x.id=any('{broken}'::uuid[])").is_err());
    }
}

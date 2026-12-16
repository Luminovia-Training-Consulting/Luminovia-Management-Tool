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
    CourseRun,
    Room,
    Comment,
    Run,
    Course,
    TargetRun,
    SourceClaim,
    Message,
    Reply,
    ReplyTo,
    Page,
    ReplacementClaim,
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
            Self::CourseRun => "course_run_id",
            Self::Room => "room_id",
            Self::Comment => "comment_id",
            Self::Run => "run_id",
            Self::Course => "course_id",
            Self::TargetRun => "target_run_id",
            Self::SourceClaim => "source_claim_id",
            Self::Message => "message_id",
            Self::Reply => "reply_id",
            Self::ReplyTo => "reply_to_id",
            Self::Page => "page_id",
            Self::ReplacementClaim => "replacement_claim_id",
        }
    }

    pub(super) fn one(self, id: &str) -> String {
        format!("x.{}='{id}'::uuid", self.column())
    }

    pub(super) fn many(self, ids: &Keys) -> String {
        format!("x.{}=any({ids})", self.column())
    }
}

pub(super) fn course_ledger(claims: &Keys, jobs: &Keys) -> String {
    format!("{} and {}", Key::Claim.many(claims), Key::Job.many(jobs))
}

pub(super) fn replacements(claims: &Keys) -> String {
    format!(
        "{} and {}",
        Key::SourceClaim.many(claims),
        Key::ReplacementClaim.many(claims)
    )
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
        // Course policy fingerprints historically include spaces around '='.
        let (field, rest) = match (field, rest.strip_prefix(' ')) {
            ("run_id ", Some(rhs)) => ("run_id", rhs),
            _ => (field, rest),
        };
        let key = [
            Key::Id,
            Key::Job,
            Key::Claim,
            Key::Withdrawal,
            Key::Invoice,
            Key::Document,
            Key::CourseRun,
            Key::Room,
            Key::Comment,
            Key::Run,
            Key::Course,
            Key::TargetRun,
            Key::SourceClaim,
            Key::Message,
            Key::Reply,
            Key::ReplyTo,
            Key::Page,
            Key::ReplacementClaim,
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
    if input.contains(" and ") {
        return paired(input);
    }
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

// Course deletion can merge a course-wide ledger scope with several
// job-specific ones. Preserve each conjunction as a unit. Combining their
// key lists across OR branches could admit an unrelated job/claim pair.
fn paired(input: &str) -> Result<Option<Expr>> {
    let mut arms = Vec::new();
    let mut depth = 0usize;
    let mut source = None;
    for arm in input.split(" or ") {
        let body = arm.trim_start_matches('(');
        depth += arm.len() - body.len();
        let Some((lhs, rhs)) = body.split_once(" and ") else {
            return Ok(None);
        };
        let (Some((left, first)), Some((right, second))) = (Column::parse(lhs), Column::parse(rhs))
        else {
            return Ok(None);
        };
        if left.alias != right.alias || source.is_some_and(|alias| alias != left.alias) {
            return Ok(None);
        }
        source = Some(left.alias);
        let Some((values, suffix)) = many(second) else {
            return Ok(None);
        };
        if !suffix.bytes().all(|c| c == b')') || suffix.len() > depth {
            return Ok(None);
        }
        depth -= suffix.len();
        if arms.len() >= LIMIT / 2 {
            return Err(ReadError::TooLarge);
        }
        let condition = match (left.key, right.key) {
            (Key::Job, Key::Claim) => {
                let Some((id, "")) = one(first) else {
                    return Ok(None);
                };
                left.expr()
                    .eq(crate::invoice_repository::builder::uuid(&uuid(id)?))
            }
            (Key::Claim, Key::Job) | (Key::SourceClaim, Key::ReplacementClaim) => {
                let Some((ids, "")) = many(first) else {
                    return Ok(None);
                };
                left.matches(uuid_values(ids)?)
            }
            _ => return Ok(None),
        };
        arms.push(condition.and(right.matches(uuid_values(values)?)));
    }
    if depth != 0 {
        return Ok(None);
    }
    Ok(disjunction(arms))
}

pub(super) fn disjunction(arms: Vec<Expr>) -> Option<Expr> {
    // A flat left fold would recurse once per job during rendering and drop.
    let mut level = arms;
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let mut it = level.into_iter();
        while let Some(left) = it.next() {
            next.push(match it.next() {
                Some(right) => left.or(right),
                None => left,
            });
        }
        level = next;
    }
    level.pop()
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

    #[test]
    fn course_scope_keeps_exact_keys_and_pair_order() {
        let claims = Keys::new(&[B.into(), A.into(), B.into()]);
        let jobs = Keys::new(&[A.into()]);
        assert_eq!(
            Key::CourseRun.one(A),
            format!("x.course_run_id='{A}'::uuid")
        );
        for filter in [Key::Run.one(A), format!("x.run_id = '{A}'::uuid")] {
            assert_eq!(compiled(&filter).1, 1);
        }
        let course = course_ledger(&claims, &jobs);
        let pair = replacements(&claims);
        assert_eq!(
            course,
            format!(
                "x.claim_id=any('{{{B},{A},{B}}}'::uuid[]) and x.job_id=any('{{{A}}}'::uuid[])"
            )
        );
        assert_eq!(
            pair,
            format!("x.source_claim_id=any({claims}) and x.replacement_claim_id=any({claims})")
        );
        assert_eq!(compiled(&pair).1, 2);
        let job = ledger(B, &claims);
        let combined = format!("(({course})) or (({job}))");
        assert_eq!(compiled(&combined.replace("x.", "y.")).1, 4);
        assert!(
            lower(&format!("{combined} and x.enabled"))
                .unwrap()
                .is_none()
        );
        assert!(
            lower(&format!("{course} or {}", job.replace("x.", "y.")))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn large_job_scopes_keep_one_pair_per_branch() {
        let branch = format!("({})", ledger(A, &Keys::new(&[B.into()])));
        let input = vec![branch; 2048].join(" or ");
        assert_eq!(compiled(&input).1, 4096);
    }
}

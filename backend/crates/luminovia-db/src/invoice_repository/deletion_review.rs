//! Scoped deletion review plans. The accounts worker owns physical removal.
//! Never execute predicates read back from plans. Reconstruct them from the
//! authenticated actor, validated UUIDs, fixed selectors and catalogue keys.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
};
use luminovia_domain::identifiers::uuid_lower;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
mod authority;
mod receipt_dao;
pub use receipt_dao::deletion_audit_statements;
mod catalog;
mod catalog_dao;
mod confirm;
mod confirm_dao;
mod connection;
mod entities;
pub(super) mod handoff;
mod key_filter {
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
            let (Some((left, first)), Some((right, second))) =
                (Column::parse(lhs), Column::parse(rhs))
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
            let original =
                format!("(x.id='{B}'::uuid) or (x.id='{A}'::uuid) or (x.id='{B}'::uuid)");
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
}
mod other;
pub(super) mod platform;
mod remaining;
pub mod removal;
mod scope;
mod selection_dao;
mod selector_dao;
mod snapshot;
use catalog::Catalog;
use scope::Scope;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const INVALID: ReadError = ReadError::Invalid;
const CHANGED: ReadError = ReadError::Conflict;
const LIMIT: usize = 50000;
const BYTES: usize = 8 * 1024 * 1024;
pub const DELETION_REVIEW_ROUTES: &[&str] = &[
    "/rest/v1/rpc/company_jobs_for_deletion",
    "/rest/v1/rpc/preview_course_deletions",
];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PreviewCourseDeletionsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Selection {
    p_ids: Vec<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeletionPreviewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    p_kind: String,
    p_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeletionConfirmInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirmation {
    p_plan_id: String,
    p_request_id: String,
    p_confirmation: String,
}
enum Action {
    Jobs,
    Batch(Selection),
    Preview(Target),
    Confirm(Confirmation),
}
pub struct DeletionReviewRequest(Action, Option<String>);
impl DeletionReviewRequest {
    pub(super) fn requires_write(path: &str) -> bool {
        path == "/rest/v1/rpc/preview_course_deletions"
    }
    pub fn parse(path: &str, body: &[u8]) -> Option<Self> {
        Some(Self(
            match path.strip_prefix("/rest/v1/rpc/")? {
                "company_jobs_for_deletion" => {
                    if !body.is_empty() {
                        arguments::<Empty>(body)?;
                    }
                    Action::Jobs
                }
                "preview_course_deletions" => Action::Batch(arguments(body)?),
                "deletion_preview" => Action::Preview(arguments(body)?),
                "deletion_confirm" => Action::Confirm(arguments(body)?),
                _ => return None,
            },
            None,
        ))
    }

    /// The private worker can only confirm kinds its executor supports.
    pub fn for_removal(mut self, installation: &str) -> Result<Self> {
        match &self.0 {
            Action::Preview(target) if removal::supports(&target.p_kind) => {}
            Action::Confirm(_) => {}
            _ => return Err(DENIED),
        }
        self.1 = Some(uuid(installation)?);
        Ok(self)
    }
}

fn uuid(s: &str) -> Result<String> {
    uuid_lower(s).map_err(|_| BAD)
}
fn checked<T>(v: Vec<T>) -> Result<Vec<T>> {
    if v.len() > LIMIT {
        Err(ReadError::TooLarge)
    } else {
        Ok(v)
    }
}

impl InvoiceRepository {
    pub async fn deletion_review(
        &self,
        session: InvoiceSession,
        request: DeletionReviewRequest,
    ) -> Result<Vec<u8>> {
        let path = match &request.0 {
            Action::Jobs => "/rpc/company_jobs_for_deletion",
            Action::Batch(_) => "/rpc/preview_course_deletions",
            Action::Preview(_) => "/rpc/deletion_preview",
            Action::Confirm(_) => "/rpc/deletion_confirm",
        };
        // Probe the separate identity service without holding SQL locks.
        // Never consult it for another actor's plan or an unrelated operation.
        if matches!(&request.0, Action::Preview(t) if t.p_kind == "account")
            && (request.1.is_none() || !removal::supports("account"))
        {
            return Err(DENIED);
        }
        if request.1.is_some() && removal::supports("account") {
            let account = match &request.0 {
                Action::Preview(target) => target.p_kind == "account",
                Action::Confirm(input) => {
                    let mut lookup = self.deletion_transaction(&session, path).await?;
                    let found =
                        confirm_dao::pending_account(&mut lookup, &uuid(&input.p_plan_id)?).await?;
                    lookup.commit().await?;
                    found
                }
                _ => false,
            };
            if account {
                removal::account::precheck().await?;
            }
        }
        let mut db = if matches!(&request.0, Action::Jobs) {
            self.transaction(&session, false, path, false).await?
        } else {
            self.deletion_transaction(&session, path).await?
        };
        if let Some(installation) = &request.1 {
            let pinned = confirm_dao::installed(&mut db, installation).await?;
            if !pinned {
                return Err(DENIED);
            }
        }
        let data = match request.0 {
            Action::Jobs => {
                let rows = crate::invoice_repository::projection_dao::deletion_company_jobs()
                    .record_all::<(String, String, String, String)>(&mut db)
                    .await?;
                Value::Array(rows.into_iter().map(|(id,title,org,name)|json!({"id":id,"title":title,"organisation_id":org,"organisation_name":name,"can_delete":true})).collect())
            }
            Action::Confirm(input) => confirm::scoped(&mut db, input, request.1.is_some()).await?,
            Action::Preview(input) => {
                let cat = Catalog::load(&mut db).await?;
                preview(&mut db, &cat, &input.p_kind, &uuid(&input.p_id)?)
                    .await?
                    .ok_or(DENIED)?
            }
            Action::Batch(input) => {
                if !(1..=10).contains(&input.p_ids.len()) {
                    return Err(BAD);
                }
                let mut seen = BTreeSet::new();
                let cat = Catalog::load(&mut db).await?;
                let mut plans = Vec::new();
                for target in input.p_ids {
                    let id = uuid(&target)?;
                    if !seen.insert(id.clone()) {
                        return Err(BAD);
                    }
                    plans.push(
                        preview(&mut db, &cat, "course_run", &id)
                            .await?
                            .unwrap_or(Value::Null),
                    );
                }
                Value::Array(plans)
            }
        };
        let out = serde_json::to_vec(&data).map_err(|_| INVALID)?;
        if out.len() > BYTES {
            return Err(ReadError::TooLarge);
        }
        db.commit().await?;
        Ok(out)
    }
}

async fn preview(
    db: &mut PgConnection,
    cat: &Catalog,
    kind: &str,
    id: &str,
) -> Result<Option<Value>> {
    let Some(actor) = authority::authorize(db, kind, id).await? else {
        return Ok(None);
    };
    let scope = Scope::build(db, cat, &actor, kind, id).await?;
    let snapshot = review(db, cat, &scope, kind, id, &actor).await?;
    let blockers = snapshot["blockers"].as_array().ok_or(INVALID)?;
    let (plan, expires) = confirm_dao::create(db, kind, id, snapshot.to_string()).await?;
    let label = actor
        .label
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("{kind} {id}"));
    let mut result = json!({"plan_id":plan,"kind":kind,"id":id,"label":label,"counts":snapshot["counts"],"blockers":blockers,"can_confirm":blockers.is_empty(),"expires_at":instant(&expires)?});
    if kind == "organisation_contact" {
        let extra = entities::preview(db, id, &snapshot).await?;
        if let Some(value) = extra.get("contact_reassignment") {
            result["contact_reassignment"] = value.clone();
        }
    }
    if kind == "course_run" && !blockers.is_empty() {
        let tickets = if actor.has("support.manage") {
            crate::invoice_repository::projection_dao::support_tickets_for_course_run_id(id)
                .scalar_all::<String>(&mut *db)
                .await?
        } else {
            vec![]
        };
        let enquiry = if actor.has("organisations.manage") {
            crate::invoice_repository::projection_dao::website_enquiries_for_course_run_id(id)
                .scalar_optional::<String>(db)
                .await?
        } else {
            None
        };
        if !tickets.is_empty() || enquiry.is_some() {
            result["course_reference_links"] =
                json!({"support_ticket_ids":tickets,"enquiry_id":enquiry});
        }
    }
    Ok(Some(result))
}

mod connection_dao;
mod graph_dao;
mod operation_dao;
mod plan_dao;
mod roots_dao;
mod snapshot_dao;
use roots_dao::{standard as root, table as review_root};
async fn review(
    db: &mut PgConnection,
    cat: &Catalog,
    scope: &Scope,
    kind: &str,
    id: &str,
    actor: &authority::Actor,
) -> Result<Value> {
    if scope.selector("public.invoices").is_some() && !actor.has("finance.manage") {
        return Err(DENIED);
    }
    if kind != "payment" {
        scope.preserve_payments(cat)?;
    }
    let mut snapshot = if matches!(kind, "account" | "document") {
        snapshot::review_other(db, cat, scope).await?
    } else if remaining::root(kind).is_some() {
        snapshot::review_remaining(db, cat, scope).await?
    } else {
        snapshot::review(db, cat, scope).await?
    };
    if kind == "payment" {
        snapshot["blockers"]
            .as_array_mut()
            .ok_or(INVALID)?
            .push(json!({"code":"referenced","kind":"protected_payment_history","count":1}));
    }
    if kind == "account" {
        other::extend(db, id, &mut snapshot).await?;
        removal::account::extend(db, id, cat, scope, &mut snapshot).await?;
    }
    if snapshot["counts"][review_root(kind)?]
        .as_u64()
        .unwrap_or_default()
        == 0
    {
        return Err(CHANGED);
    }
    if kind == "organisation_contact" {
        entities::extend(db, id, &mut snapshot).await?;
    }
    Ok(snapshot)
}

//! The native reader signs the same statements executed by these commands.
//! A mutation and its activity insert share a statement and transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    CommonTableExpression, Expr, ExprTrait, Func, JoinType, Query, SelectStatement,
    UpdateStatement, WithQuery,
};
use std::sync::LazyLock;

#[derive(Clone, Copy)]
enum Target {
    Lines,
    Labels,
    Invoice,
    Delivery,
}
impl Target {
    fn update(self, mut write: UpdateStatement) -> WithQuery {
        // Compare the business columns of the restricted view against its
        // pre-write snapshot. Ignore the delivery update clock. Null and an
        // empty string must remain distinct. Return every matched row, even
        // for an idempotent write that emits no new activity.
        let (table, view, pk, fields): (_, _, _, &[&str]) = match self {
            Self::Lines => ("invoice_items", "billing_lines", "invoice_id", &["active"]),
            Self::Labels => ("invoices", "billing_labels", "id", &["labels"]),
            Self::Invoice => (
                "invoices",
                "billing_invoices",
                "id",
                &[
                    "status",
                    "note",
                    "reviewed_by",
                    "reviewed_at",
                    "user_id",
                    "currency",
                    "total_amount",
                    "series_approval_id",
                ],
            ),
            Self::Delivery => (
                "delivery_records",
                "evidence_write_record",
                "session_id",
                &["status", "version", "draft", "latest_submission_id"],
            ),
        };
        write.table(("private", view)).returning_all();
        let mut changed = CommonTableExpression::new();
        changed.table_name("changed").query(write);
        let mut join = Expr::col(("c", pk)).equals(("p", pk));
        if matches!(self, Self::Lines) {
            join = join.and(Expr::col(("c", "claim_id")).equals(("p", "claim_id")));
        }
        let mut difference = Expr::col(("p", pk)).is_null();
        for &field in fields {
            let a = Expr::col(("c", field));
            let b = Expr::col(("p", field));
            difference = difference
                .or(a.clone().ne(b.clone()))
                .or(a.clone().is_null().and(b.clone().is_not_null()))
                .or(a.is_not_null().and(b.is_null()));
        }
        let mut events = event(table, "updated", Expr::col(("c", pk)));
        events
            .join_as(JoinType::LeftJoin, ("private", view), "p", join)
            .and_where(difference);
        let mut result = Query::select();
        match self {
            Self::Delivery => {
                result.column("version");
            }
            _ => {
                result.expr(Expr::val(1_i32));
            }
        }
        journal(changed, events, result)
    }
}
fn event(table: &'static str, op: &'static str, key: Expr) -> SelectStatement {
    Query::select()
        .expr(Func::cust("auth.uid"))
        .expr(Expr::Constant(format!("activity.{table}.{op}").into()))
        .expr(key)
        .expr(Expr::Constant(table.into()))
        .from_as("changed", "c")
        .take()
}
fn journal(
    changed: CommonTableExpression,
    events: SelectStatement,
    mut result: SelectStatement,
) -> WithQuery {
    let mut record = Query::insert();
    record
        .into_table(("private", "command_business_activity"))
        .columns(["actor_id", "action", "resource_id", "resource_kind"])
        .select_from(events)
        .expect("fixed activity fields");
    let mut recorded = CommonTableExpression::new();
    recorded.table_name("recorded").query(record);
    let mut command = WithQuery::new();
    command
        .cte(changed)
        .cte(recorded)
        .query(result.from("changed").take());
    command
}
fn timestamp(value: Option<String>) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}

pub(super) fn lines(key: &str, approved: bool) -> WithQuery {
    Target::Lines.update(
        Query::update()
            .value("active", approved)
            .and_where(Expr::col("invoice_id").eq(uuid(key)))
            .take(),
    )
}
pub(super) fn labels(key: &str, values: Vec<&str>) -> WithQuery {
    let values: Vec<String> = values.into_iter().map(str::to_owned).collect();
    Target::Labels.update(
        Query::update()
            .value("labels", Expr::val(values).cast_as("text[]"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .take(),
    )
}
pub(super) fn status(
    key: &str,
    current: &str,
    next: &str,
    review: Option<(&str, String)>,
) -> WithQuery {
    let mut q = Query::update();
    q.value("status", next.to_owned())
        .and_where(Expr::col("id").eq(uuid(key)))
        .and_where(Expr::col("status").eq(current.to_owned()));
    if let Some((note, at)) = review {
        q.value("note", note.to_owned())
            .value("reviewed_by", Func::cust("auth.uid"))
            .value("reviewed_at", timestamp(Some(at)));
    }
    Target::Invoice.update(q)
}
pub(super) enum Change<'a> {
    Draft(String),
    Transition {
        status: &'a str,
        submission: &'a str,
    },
}
pub(super) fn delivery(key: &str, version: i32, at: String, change: Change<'_>) -> WithQuery {
    let mut q = Query::update();
    q.value("version", version)
        .value("updated_at", timestamp(Some(at)))
        .and_where(Expr::col("session_id").eq(uuid(key)));
    match change {
        Change::Draft(draft) => {
            q.value("draft", Expr::val(draft).cast_as("text").cast_as("jsonb"))
                .value("status", "draft");
        }
        Change::Transition { status, submission } => {
            q.value("status", status.to_owned())
                .value("latest_submission_id", uuid(submission));
        }
    }
    Target::Delivery.update(q)
}
#[derive(Default)]
pub(super) struct Submission<'a> {
    pub revision: i32,
    pub outcome: &'a str,
    pub start: Option<String>,
    pub end: Option<String>,
    pub zone: &'a str,
    pub notes: &'a str,
    pub reason: &'a str,
    pub scheduled_start: &'a str,
    pub scheduled_end: &'a str,
}
pub(super) fn submission(key: &str, s: Submission<'_>) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "evidence_write_sub"))
        .columns([
            "session_id",
            "revision",
            "lecturer_id",
            "outcome",
            "actual_start",
            "actual_end",
            "time_zone",
            "notes",
            "correction_reason",
            "scheduled_start",
            "scheduled_end",
        ])
        .values_panic([
            uuid(key),
            Expr::val(s.revision),
            Func::cust("auth.uid").into(),
            Expr::val(s.outcome.to_owned()),
            timestamp(s.start),
            timestamp(s.end),
            Expr::val(s.zone.to_owned()),
            Expr::val(s.notes.to_owned()),
            Expr::val(s.reason.to_owned()),
            timestamp(Some(s.scheduled_start.to_owned())),
            timestamp(Some(s.scheduled_end.to_owned())),
        ])
        .returning(Query::returning().column("id"));
    let mut changed = CommonTableExpression::new();
    changed.table_name("changed").query(write);
    journal(
        changed,
        event("delivery_submissions", "created", Expr::col(("c", "id"))),
        Query::select().expr(text("id")).take(),
    )
}
type Hook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
static SQL: LazyLock<[String; 7]> = LazyLock::new(|| {
    [
        lines("", false),
        labels("", vec![]),
        status("", "", "", None),
        status("", "", "", Some(("", String::new()))),
        delivery("", 0, String::new(), Change::Draft(String::new())),
        delivery(
            "",
            0,
            String::new(),
            Change::Transition {
                status: "",
                submission: "",
            },
        ),
        submission("", Submission::default()),
    ]
    .map(|q| statement(&q).0.0)
});
pub fn invoice_review_statement() -> &'static str {
    &SQL[0]
}
pub fn accounting_hooks() -> &'static [Hook] {
    static QUERIES: LazyLock<[&str; 7]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    static HOOKS: LazyLock<[Hook; 4]> = LazyLock::new(|| {
        [
            ("public.invoice_items", "invoice_id", "all", &QUERIES[..1]),
            ("public.invoices", "id", "all", &QUERIES[1..4]),
            (
                "private.delivery_records",
                "session_id",
                "all",
                &QUERIES[4..6],
            ),
            ("private.delivery_submissions", "id", "all", &QUERIES[6..]),
        ]
    });
    &HOOKS[..]
}

#[cfg(test)]
#[test]
fn signatures_are_distinct_and_exclude_input_data() {
    let queries = accounting_hooks()
        .iter()
        .flat_map(|hook| hook.3.iter().copied())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(queries.len(), 7);
    assert_eq!(
        invoice_review_statement(),
        statement(&lines("secret", true)).0.0
    );
    for sql in queries {
        assert!(sql.contains("activity.") && !sql.contains("secret"));
    }
}

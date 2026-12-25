//! One command determines the scoped view, event, and subscription delivery.
//! The offline installer fingerprints these same builders, including reversals.
use super::{INVALID, PgConnection, Result, dao, source};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, InsertStatement, Query};
use std::sync::LazyLock;
#[derive(Default)]
pub(in crate::invoice_repository::claims) struct Invoice<'a> {
    pub org: &'a str,
    pub number: &'a str,
    pub issued: &'a str,
    pub due: &'a str,
    pub currency: &'a str,
    pub total: String,
    pub accepted: String,
    pub reason: &'a str,
    pub refs: String,
    pub document: &'a str,
    pub version: &'a str,
    pub hash: &'a str,
}
pub(in crate::invoice_repository::claims) enum Command<'a> {
    Register(Invoice<'a>),
    Credit {
        invoice: &'a str,
        note: &'a str,
        prior: Option<&'a str>,
        reason: &'a str,
    },
    Cash {
        invoice: &'a str,
        amount: String,
        at: Option<String>,
        memo: &'a str,
        prior: Option<&'a str>,
        refund: bool,
    },
}
fn optional(value: Option<&str>) -> Expr {
    Expr::val(value.map(str::to_owned))
        .cast_as("text")
        .cast_as("uuid")
}
impl Command<'_> {
    fn build(self) -> (&'static source::Source, bool, InsertStatement) {
        let mut q = Query::insert();
        let actor = crate::invoice_repository::builder::auth_uid();
        let (source, reverse) = match self {
            Self::Register(v) => {
                q.into_table(("private", "receivable_new"))
                    .columns([
                        "organisation_id",
                        "registered_by",
                        "number",
                        "issued_on",
                        "due_on",
                        "currency",
                        "total_amount",
                        "accepted_charge_total",
                        "difference_reason",
                        "claim_references",
                        "document_id",
                        "document_version_id",
                        "document_sha256",
                    ])
                    .values_panic([
                        uuid(v.org),
                        actor,
                        Expr::val(v.number),
                        Expr::val(v.issued).cast_as("text").cast_as("date"),
                        Expr::val(v.due).cast_as("text").cast_as("date"),
                        Expr::val(v.currency),
                        Expr::val(v.total).cast_as("text").cast_as("numeric"),
                        Expr::val(v.accepted).cast_as("text").cast_as("numeric"),
                        Expr::val(v.reason),
                        Expr::val(v.refs).cast_as("text").cast_as("jsonb"),
                        uuid(v.document),
                        uuid(v.version),
                        Expr::val(v.hash),
                    ]);
                (&source::INVOICE, false)
            }
            Self::Credit {
                invoice,
                note,
                prior,
                reason,
            } => {
                q.into_table(("private", "receivable_applications"))
                    .columns([
                        "invoice_id",
                        "credit_note_id",
                        "reverses_id",
                        "reason",
                        "recorded_by",
                    ])
                    .values_panic([
                        uuid(invoice),
                        uuid(note),
                        optional(prior),
                        Expr::val(reason),
                        actor,
                    ]);
                (&source::CREDIT, prior.is_some())
            }
            Self::Cash {
                invoice,
                amount,
                at,
                memo,
                prior,
                refund,
            } => {
                let (view, date, kind) = if refund {
                    ("receivable_refunds", "refunded_at", &source::REFUND)
                } else {
                    ("receivable_payments", "paid_at", &source::PAYMENT)
                };
                q.into_table(("private", view))
                    .columns([
                        "invoice_id",
                        "amount",
                        date,
                        "reference",
                        "reverses_id",
                        "recorded_by",
                    ])
                    .values_panic([
                        uuid(invoice),
                        Expr::val(amount).cast_as("text").cast_as("numeric"),
                        Expr::val(at).cast_as("text").cast_as("timestamptz"),
                        Expr::val(memo),
                        optional(prior),
                        actor,
                    ]);
                (kind, prior.is_some())
            }
        };
        q.returning(Query::returning().expr(text("id")));
        (source, reverse, q)
    }
    pub(in crate::invoice_repository::claims) async fn record(
        self,
        db: &mut PgConnection,
    ) -> Result<String> {
        let (source, reverse, query) = self.build();
        let kind = if reverse {
            source.reverse.ok_or(INVALID)?
        } else {
            source.record
        };
        let batch = dao::begin(
            db,
            source,
            crate::invoice_repository::request_keys::fresh()?,
        )
        .await?;
        let (sql, args) = statement(&query);
        local_context!(&mut *db,"commerce_event"=>kind,"commerce_query"=>sql.0.as_str()).await?;
        let entry: String = sqlx::query_scalar_with(sql, args)
            .fetch_one(&mut *db)
            .await?;
        local_context!(&mut *db,"commerce_entry"=>entry.as_str()).await?;
        dao::enqueue(db, kind, &batch).await?;
        local_context!(db,"commerce_event"=>"","commerce_entry"=>"","commerce_batch"=>"","commerce_query"=>"").await?;
        Ok(entry)
    }
}
pub fn commerce_signature(name: &str) -> Option<&'static str> {
    static SQL: LazyLock<[(&str, String); 4]> = LazyLock::new(|| {
        let cash = |refund| Command::Cash {
            invoice: "",
            amount: String::new(),
            at: None,
            memo: "",
            prior: None,
            refund,
        };
        [
            Command::Register(Invoice::default()),
            Command::Credit {
                invoice: "",
                note: "",
                prior: None,
                reason: "",
            },
            cash(false),
            cash(true),
        ]
        .map(|command| {
            let (source, _, q) = command.build();
            (source.name, statement(&q).0.0)
        })
    });
    SQL.iter()
        .find(|(kind, _)| *kind == name)
        .map(|(_, q)| q.as_str())
}
#[test]
fn signatures_keep_payments_refunds_and_reversals_scoped() {
    for refund in [false, true] {
        let (source, reverse, q) = Command::Cash {
            invoice: "invoice-key",
            amount: "45.00".into(),
            at: Some("timestamp-argument".into()),
            memo: "private memo",
            prior: Some("reversed-id"),
            refund,
        }
        .build();
        assert!(reverse);
        let sql = statement(&q).0.0;
        assert_eq!(Some(sql.as_str()), commerce_signature(source.name));
        assert_eq!(sql.contains("refunded_at"), refund);
        assert!(!sql.contains("private memo") && !sql.contains("reversed-id"));
    }
    assert_ne!(commerce_signature("invoice"), commerce_signature("credit"));
    assert!(commerce_signature("unknown").is_none());
}

//! Only request evidence for the keys on the current page. Customer
//! snapshots and live links have different visibility rules.
use super::{PgConnection, Result, Row, bounded};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};

pub(super) struct Invoice {
    pub id: String,
    pub number: String,
    pub issued: String,
    pub due: String,
    pub currency: String,
    pub amount: String,
    pub document: String,
    pub version: String,
    pub hash: String,
    pub created: String,
    pub status: Option<String>,
    pub organisation: Option<String>,
    pub name: Option<String>,
    pub charge: Option<String>,
    pub reason: Option<String>,
    pub snapshot: Option<String>,
}
pub(super) async fn invoices(
    db: &mut PgConnection,
    customer: bool,
    keys: &[String],
) -> Result<Vec<Invoice>> {
    let mut q = Query::select();
    for name in [
        "id",
        "number",
        "issued_on",
        "due_on",
        "currency",
        "total_amount",
        "document_id",
        "document_version_id",
        "document_sha256",
        "created_at",
    ] {
        q.expr_as(text(name), name);
    }
    if customer {
        for name in [
            "organisation_id",
            "organisation_name",
            "accepted_charge_total",
            "difference_reason",
            "claim_references",
        ] {
            q.expr_as(text(name), name);
        }
        q.from(("private", "register_customer"));
    } else {
        q.expr_as(text("status"), "status")
            .from(("private", "register_lecturer"));
    }
    let (sql, args) = statement(q.and_where(uuid_set("id", keys)));
    sqlx::query_with(sql, args)
        .fetch_all(db)
        .await?
        .into_iter()
        .map(|r| {
            let extra = |name: &str| {
                if customer {
                    r.try_get::<Option<String>, _>(name)
                } else {
                    Ok(None)
                }
            };
            Ok(Invoice {
                id: r.try_get("id")?,
                number: r.try_get("number")?,
                issued: r.try_get("issued_on")?,
                due: r.try_get("due_on")?,
                currency: r.try_get("currency")?,
                amount: r.try_get("total_amount")?,
                document: r.try_get("document_id")?,
                version: r.try_get("document_version_id")?,
                hash: r.try_get("document_sha256")?,
                created: r.try_get("created_at")?,
                status: if customer {
                    None
                } else {
                    Some(r.try_get("status")?)
                },
                organisation: extra("organisation_id")?,
                name: extra("organisation_name")?,
                charge: extra("accepted_charge_total")?,
                reason: extra("difference_reason")?,
                snapshot: extra("claim_references")?,
            })
        })
        .collect()
}

fn evidence(table: &'static str, keys: &[String], limit: u64) -> SelectStatement {
    let mut q = Query::select();
    q.expr(text("invoice_id"))
        .from(("private", table))
        .and_where(uuid_set("invoice_id", keys))
        .order_by((table, "invoice_id"), Order::Asc)
        .limit(limit);
    q
}

pub(super) struct Link {
    pub invoice: String,
    pub claim: Option<String>,
    pub job: String,
    pub title: String,
    pub name: Option<String>,
    pub active: bool,
}
pub(super) async fn links(
    db: &mut PgConnection,
    customer: bool,
    keys: &[String],
    limit: u64,
) -> Result<Vec<Link>> {
    if keys.is_empty() {
        return Ok(vec![]);
    }
    let table = if customer {
        "register_customer_links"
    } else {
        "register_lecturer_links"
    };
    let mut q = evidence(table, keys, limit);
    q.expr(text("claim_id"))
        .expr(text("job_id"))
        .column("title");
    if customer {
        q.expr(Expr::val(None::<String>).cast_as("text"))
            .expr(Expr::val(true))
            .order_by((table, "pos"), Order::Asc);
    } else {
        q.columns(["customer_name", "active"])
            .order_by((table, "claim_id"), Order::Asc);
    }
    let (sql, args) = statement(&q);
    let rows =
        bounded(
            sqlx::query_as_with::<
                _,
                (String, Option<String>, String, String, Option<String>, bool),
                _,
            >(sql, args)
            .fetch_all(db)
            .await?,
        )?;
    Ok(rows
        .into_iter()
        .map(|(invoice, claim, job, title, name, active)| Link {
            invoice,
            claim,
            job,
            title,
            name,
            active,
        })
        .collect())
}

pub(super) struct Payment {
    pub invoice: String,
    pub id: String,
    pub amount: String,
    pub currency: String,
    pub paid: String,
    pub reference: String,
    pub voided: Option<String>,
    pub reason: Option<String>,
    pub reversal: Option<String>,
}
type Record = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);
pub(super) async fn payments(
    db: &mut PgConnection,
    customer: bool,
    keys: &[String],
    limit: u64,
) -> Result<Vec<Payment>> {
    let table = if customer {
        "register_customer_paid"
    } else {
        "register_lecturer_paid"
    };
    let mut q = evidence(table, keys, limit);
    q.expr(text("id"))
        .expr(text("amount"))
        .column("currency")
        .expr(text("paid_at"))
        .column("reference");
    let empty = || Expr::val(None::<String>).cast_as("text");
    if customer {
        q.expr(empty()).expr(empty()).expr(text("reverses_id"));
    } else {
        q.expr(text("voided_at"))
            .column("void_reason")
            .expr(empty());
    }
    let (sql, args) = statement(
        q.order_by((table, "created_at"), Order::Asc)
            .order_by((table, "id"), Order::Asc),
    );
    let rows = bounded(
        sqlx::query_as_with::<_, Record, _>(sql, args)
            .fetch_all(db)
            .await?,
    )?;
    Ok(rows
        .into_iter()
        .map(
            |(invoice, id, amount, currency, paid, reference, voided, reason, reversal)| Payment {
                invoice,
                id,
                amount,
                currency,
                paid,
                reference,
                voided,
                reason,
                reversal,
            },
        )
        .collect())
}

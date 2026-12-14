//! Complete, bounded inputs for local invoice reports. Larger selections
//! use the paginated Rust report. Never send partial sums or document IDs.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_actor: String,
    p_all: bool,
    p_export: bool,
    p_include_note: bool,
    p_status: Option<String>,
    p_currency: Option<String>,
}

pub(super) async fn snapshot(db: &mut PgConnection, p: Request) -> Result<Value> {
    if (!p.p_export && (p.p_include_note || p.p_currency.is_some() || p.p_status.is_some()))
        || p.p_currency
            .as_ref()
            .is_some_and(|s| s.len() != 3 || !s.bytes().all(|b| b.is_ascii_uppercase()))
        || p.p_status
            .as_ref()
            .is_some_and(|s| s.len() > 40 || s.contains('\0'))
    {
        return Err(BAD);
    }
    let actor = id(&p.p_actor)?;
    sqlx::query("select id from private.reader_identity where operational and id=$1::text::uuid
        and (not $2 or exists(select from private.reader_grants where permission='finance.manage'))")
        .bind(&actor).bind(p.p_all).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let rows=sqlx::query("select i.id::text,i.user_id::text,i.issued_on::text,i.currency,i.status::text,i.labels,
        i.total_amount::text,i.number,i.due_on::text,i.display_name,i.note from private.book_invoices i
        where ($1 or i.user_id=$2::text::uuid) and ($3::text is null or i.status::text=$3)
        and ($4::text is null or i.currency=$4) order by i.created_at desc,i.id limit 1001")
        .bind(p.p_all).bind(actor).bind(p.p_status).bind(p.p_currency).fetch_all(&mut *db).await?;
    if rows.len() > 1000 {
        return Ok(Value::Null);
    }
    let ids = rows
        .iter()
        .map(|r| r.try_get::<String, _>("id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let receipts=sqlx::query_as::<_,(String,String,String)>("select invoice_id::text,id::text,amount::text
        from private.book_receipts p where p.invoice_id=any($1::text[]::uuid[]) and p.voided_at is null
        order by p.invoice_id,p.id limit 8193")
        .bind(ids).fetch_all(db).await?;
    if receipts.len() > 8192 {
        return Ok(Value::Null);
    }
    let mut groups = BTreeMap::<String, Vec<Value>>::new();
    for (invoice, id, amount) in receipts {
        let group = groups.entry(invoice).or_default();
        if group.len() >= 32 {
            return Ok(Value::Null);
        }
        group.push(json!({"id":id,"amount":amount}));
    }
    let mut items = Vec::with_capacity(rows.len());
    let mut budget = 2_000_000usize;
    for r in rows {
        let id = r.try_get::<&str, _>("id")?;
        let entries = groups.remove(id).unwrap_or_default();
        let mut item = json!({"id":id,"user_id":r.try_get::<&str,_>("user_id")?,
            "issued_on":r.try_get::<&str,_>("issued_on")?,"currency":r.try_get::<&str,_>("currency")?,
            "status":r.try_get::<&str,_>("status")?,"labels":r.try_get::<Vec<String>,_>("labels")?,
            "total_amount":r.try_get::<&str,_>("total_amount")?});
        item["entries"] = Value::Array(entries);
        if p.p_export {
            item["number"] = json!(r.try_get::<&str, _>("number")?);
            item["due_on"] = json!(r.try_get::<&str, _>("due_on")?);
            item["profile"] = json!({"display_name":r.try_get::<&str,_>("display_name")?});
            if p.p_include_note {
                item["note"] = json!(r.try_get::<&str, _>("note")?);
            }
        }
        let Some(left) = budget.checked_sub(item.to_string().len() + 1) else {
            return Ok(Value::Null);
        };
        budget = left;
        items.push(item);
    }
    Ok(Value::Array(items))
}

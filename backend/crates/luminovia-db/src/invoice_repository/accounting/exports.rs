//! Immutable export receipts. Re-authorise every source row on replay and
//! keep the original snapshot when a payment has changed since export.
use super::*;
mod dao;
use crate::invoice_repository::canonical::canonical;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AccountingExportInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Read {
    p_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateAccountingExportInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    p_source: Source,
    p_invoice_ids: Vec<String>,
    p_request_id: String,
}
const STALE: ReadError = ReadError::Conflict;
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn digest(data: &Value) -> String {
    luminovia_domain::hex::encode_lower(&Sha256::digest(canonical(data).as_bytes()))
}
fn verified(keys: &[String], records: &Value) -> Result<()> {
    let rows = records.as_array().ok_or(INVALID)?;
    if !(1..=100).contains(&keys.len())
        || keys.len() != rows.len()
        || keys.iter().zip(rows).any(|(id, r)| r["id"] != *id)
    {
        return Err(INVALID);
    }
    Ok(())
}
pub(super) async fn read(db: &mut PgConnection, p: Read) -> Result<Value> {
    let key = id(&p.p_id)?;
    let row = dao::snapshot(db, &key).await?.ok_or(DENIED)?;
    let source: Source =
        serde_json::from_value(json!(row.try_get::<&str, _>(0)?)).map_err(|_| INVALID)?;
    if !source.bind(db).await? && row.try_get::<bool, _>(5)? {
        return Err(DENIED);
    }
    let keys: Vec<String> = row.try_get(1)?;
    let records = decode(row.try_get(2)?)?;
    verified(&keys, &records)?;
    let checksum: &str = row.try_get(4)?;
    if digest(&records) != checksum {
        return Err(INVALID);
    }
    let current = register::load(db, source, &keys, false).await?;
    // A revoked customer name must not be re-disclosed by a historic export.
    if !source.customer() {
        for (index, invoice) in current.iter().enumerate() {
            let now = invoice["assignments"].as_array().ok_or(INVALID)?;
            let currently_named: HashSet<&Value> = now
                .iter()
                .filter(|other| {
                    other["customer_name"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty())
                })
                .map(|other| &other["claim_id"])
                .collect();
            for line in records[index]["assignments"].as_array().ok_or(INVALID)? {
                if line["customer_name"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                    && !currently_named.contains(&line["claim_id"])
                {
                    return Err(DENIED);
                }
            }
        }
    }
    Ok(
        json!({"schema_version":"luminovia.accounting/1","id":key,"source":if source.customer(){"customer"}else{source.name()},
 "created_at":instant(row.try_get(3)?)?,"sha256":checksum,"invoices":records}),
    )
}
pub(super) async fn create(db: &mut PgConnection, p: Create) -> Result<Value> {
    let token = id(&p.p_request_id)?;
    if !(1..=100).contains(&p.p_invoice_ids.len()) {
        return Err(BAD);
    }
    let mut keys = p
        .p_invoice_ids
        .iter()
        .map(|k| id(k))
        .collect::<Result<Vec<_>>>()?;
    keys.sort_unstable();
    if keys.windows(2).any(|p| p[0] == p[1]) {
        return Err(BAD);
    }
    let source = p.p_source;
    let gross = source.bind(db).await?;
    dao::lock_writer(db).await?;
    let operation = json!({"action":"export","source":source.name(),"invoice_ids":keys});
    if let Some((payload, result)) = dao::prior(db, &token).await? {
        if decode(&payload)? != operation {
            return Err(STALE);
        }
        return read(
            db,
            Read {
                p_id: decode(&result)?["id"].as_str().ok_or(INVALID)?.to_string(),
            },
        )
        .await;
    }
    if !dao::lock_invoices(db, source, &keys).await? {
        return Err(DENIED);
    }
    let records = Value::Array(register::load(db, source, &keys, false).await?);
    verified(&keys, &records)?;
    let checksum = digest(&records);
    let key = match dao::existing(db, source, &checksum).await? {
        Some(key) => key,
        None => dao::insert(db, source, gross, &keys, &records, &checksum).await?,
    };
    dao::record_operation(db, &token, &operation, &json!({"id":key})).await?;
    dao::audit(
        db,
        &key,
        &json!({"count":keys.len(),"source":source.name()}),
    )
    .await?;
    let created = dao::created(db, &key).await?;
    Ok(
        json!({"schema_version":"luminovia.accounting/1","id":key,"source":if source.customer(){"customer"}else{source.name()},"created_at":instant(&created)?,"sha256":checksum,"invoices":records}),
    )
}

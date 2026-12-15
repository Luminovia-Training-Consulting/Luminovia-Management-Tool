//! Immutable export receipts. Re-authorise every source row on replay and
//! keep the original snapshot when a payment has changed since export.
use super::*;
use crate::invoice_repository::canonical::canonical;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Create {
    p_source: Source,
    p_invoice_ids: Vec<String>,
    p_request_id: String,
}
const STALE: ReadError = ReadError::Conflict;
fn decode(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn digest(data: &Value) -> String {
    format!("{:x}", Sha256::digest(canonical(data).as_bytes()))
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
    let row=sqlx::query("select source,invoice_ids::text[],records::text,created_at::text,sha256,requires_gross from private.register_snapshots where id=$1::text::uuid")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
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
    sqlx::query("select id from private.register_write_account for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('accounting-actor:'||auth.uid()::text,0))",
    )
    .execute(&mut *db)
    .await?;
    let operation = json!({"action":"export","source":source.name(),"invoice_ids":keys});
    if let Some((payload,result))=sqlx::query_as::<_,(String,String)>("select payload::text,result::text from private.register_write_operations where request_id=$1::text::uuid").bind(&token).fetch_optional(&mut *db).await?{
  if decode(&payload)?!=operation{return Err(STALE);}
  return read(db,Read{p_id:decode(&result)?["id"].as_str().ok_or(INVALID)?.to_string()}).await;
 }
    let lock = if source.customer() {
        "select id from private.register_write_customer where id=any($1::text[]::uuid[]) order by id for update"
    } else {
        "select id from private.register_write_lecturer where id=any($1::text[]::uuid[]) order by id for update"
    };
    if sqlx::query(lock)
        .bind(&keys)
        .fetch_all(&mut *db)
        .await?
        .len()
        != keys.len()
    {
        return Err(DENIED);
    }
    let records = Value::Array(register::load(db, source, &keys, false).await?);
    verified(&keys, &records)?;
    let checksum = digest(&records);
    let existing: Option<String> = sqlx::query_scalar(
        "select id::text from private.register_snapshots where source=$1 and sha256=$2",
    )
    .bind(source.name())
    .bind(&checksum)
    .fetch_optional(&mut *db)
    .await?;
    let key:String=match existing{
  Some(k)=>k,
  None=>sqlx::query_scalar("insert into private.register_write_snapshots(actor_id,source,requires_gross,invoice_ids,records,sha256)
   values(auth.uid(),$1,$2,$3::text[]::uuid[],$4::text::jsonb,$5) returning id::text")
    .bind(source.name()).bind(gross).bind(&keys).bind(records.to_string()).bind(&checksum).fetch_one(&mut *db).await?
 };
    sqlx::query("insert into private.register_write_operations(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::jsonb)")
 .bind(token).bind(operation.to_string()).bind(json!({"id":key}).to_string()).execute(&mut *db).await?;
    sqlx::query(crate::admin_activity::REGISTER_WRITE_AUDIT)
        .bind(&key)
        .bind(json!({"count":keys.len(),"source":source.name()}).to_string())
        .execute(&mut *db)
        .await?;
    let created: String = sqlx::query_scalar(
        "select created_at::text from private.register_snapshots where id=$1::text::uuid",
    )
    .bind(&key)
    .fetch_one(db)
    .await?;
    Ok(
        json!({"schema_version":"luminovia.accounting/1","id":key,"source":if source.customer(){"customer"}else{source.name()},"created_at":instant(&created)?,"sha256":checksum,"invoices":records}),
    )
}

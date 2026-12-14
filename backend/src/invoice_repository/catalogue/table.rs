//! Single-row spreadsheet import. The receipt and the selected command
//! commit together. The original actor must pass the target command gate.
use super::super::{access, canonical::canonical, editor, enrolments};
use super::*;
use sha2::{Digest, Sha256};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RowInput {
    p_row_key: String,
    p_kind: String,
    p_scope: Option<String>,
    p_payload: Value,
}
pub(super) fn needs_fresh_snapshot(input: &RowInput) -> bool {
    matches!(input.p_kind.as_str(), "enrolment" | "taxonomy")
}

pub(super) async fn import(db: &mut PgConnection, p: RowInput) -> Result<Value> {
    let key = id(&p.p_row_key)?;
    let scope = p.p_scope.as_deref().map(id).transpose()?;
    if !p.p_payload.is_object() || canonical(&p.p_payload).len() > 65536 {
        return Err(BAD);
    }
    let (actor,edition):(String,String)=sqlx::query_as("select a.id::text,i.edition from private.reader_identity a cross join private.reader_installation i").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if edition != "internal" && p.p_kind != "enrolment" {
        return Err(DENIED);
    }
    let hash = Sha256::digest(canonical(&json!([p.p_kind, scope, p.p_payload]))).to_vec();
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("table-import:{actor}:{key}"))
        .execute(&mut *db)
        .await?;
    if let Some(recorded) = sqlx::query_scalar::<_, Vec<u8>>(
        "select fingerprint from private.table_input_receipts where row_key=$1::text::uuid",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    {
        return if recorded == hash {
            Ok(json!(true))
        } else {
            Err(STALE)
        };
    }
    let path = match p.p_kind.as_str() {
        "company" => "/rpc/save_organisation",
        "contact" => "/rpc/save_organisation_contact",
        "taxonomy" => "/rpc/save_taxonomy_topic",
        "course-template" => "/rpc/save_course_template",
        "course-draft" => "/rpc/save_course_run",
        "enrolment" => "/rpc/manage_course_enrolment",
        _ => return Err(BAD),
    };
    sqlx::query("select set_config('request.path',$1,true)")
        .bind(path)
        .execute(&mut *db)
        .await?;
    access::authorize(db, &actor, path, false).await?;
    let input = json!({"p_payload":p.p_payload,"p_id":null});
    match p.p_kind.as_str() {
        "company" => {
            company::save(db, serde_json::from_value(input).map_err(|_| BAD)?).await?;
        }
        "contact" => {
            company::contact(
                db,
                serde_json::from_value(json!({"p_organisation_id":scope,"p_payload":p.p_payload}))
                    .map_err(|_| BAD)?,
            )
            .await?;
        }
        "taxonomy" => {
            knowledge::edit(db, serde_json::from_value(input).map_err(|_| BAD)?).await?;
        }
        "course-template" | "course-draft" => {
            editor::create_record(db, p.p_kind == "course-template", p.p_payload).await?;
        }
        "enrolment" => {
            enrolments::import_learner(
                db,
                scope.as_deref().ok_or(BAD)?,
                p.p_payload["id"].as_str().ok_or(BAD)?,
            )
            .await?
        }
        _ => return Err(BAD),
    }
    sqlx::query("select set_config('request.path','/rpc/import_table_row',true)")
        .execute(&mut *db)
        .await?;
    sqlx::query(crate::activity_facts_sql::IMPORT)
        .bind(key)
        .bind(hash)
        .execute(db)
        .await?;
    Ok(json!(true))
}

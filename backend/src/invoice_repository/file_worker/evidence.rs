//! Private byte delivery for resources whose caller grants are verified by
//! separate authenticated routes. Never accept table, bucket or action names.
use super::*;
mod grant;

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Avatar,
    Certificate,
    Contract,
    OrganisationContract,
    Expense,
    Course,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Avatar => "avatar",
            Self::Certificate => "certificate",
            Self::Contract => "contract",
            Self::OrganisationContract => "organisation_contract",
            Self::Expense => "expense",
            Self::Course => "course",
        }
    }
    fn audit(self) -> Result<&'static str> {
        match self {
            Self::Certificate => Ok("qualification.evidence_downloaded"),
            Self::Contract => Ok("contract.review_downloaded"),
            Self::OrganisationContract => Ok("organisation.contract_downloaded"),
            Self::Expense => Ok("expense.receipt_downloaded"),
            _ => Err(BAD),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_kind: Kind,
    p_version_id: String,
    p_target_id: Option<String>,
    p_sha256: Option<String>,
    p_actor_id: Option<String>,
    p_grant: Option<Value>,
}

pub(super) async fn execute(
    db: &mut PgConnection,
    p: Request,
    record: bool,
    readable: bool,
) -> Result<Value> {
    let version = id(&p.p_version_id)?;
    let target = p.p_target_id.as_deref().map(id).transpose()?;
    let actor = p.p_actor_id.as_deref().map(id).transpose()?;
    if !readable {
        return Err(DENIED);
    }
    if (p.p_grant.is_some()
        && (record
            || !matches!(
                p.p_kind,
                Kind::Certificate | Kind::Contract | Kind::OrganisationContract
            )))
        || record != actor.is_some()
        || matches!(p.p_kind, Kind::Course) != target.is_none()
        || matches!(p.p_kind, Kind::Expense | Kind::Course) != p.p_sha256.is_some()
        || p.p_sha256.as_deref().is_some_and(|sha| !digest(sha))
        || (matches!(p.p_kind, Kind::Contract) && target.as_ref() != Some(&version))
    {
        return Err(BAD);
    }
    sqlx::query(
        "select set_config('luminovia.file_worker_version',$1,true),
        set_config('luminovia.file_worker_attachment',$2,true),
        set_config('luminovia.file_worker_kind',$3,true),
        set_config('luminovia.file_worker_hash',$4,true),
        set_config('luminovia.file_worker_actor',$5,true)",
    )
    .bind(&version)
    .bind(target.as_deref().unwrap_or_default())
    .bind(p.p_kind.key())
    .bind(p.p_sha256.as_deref().unwrap_or_default())
    .bind(actor.as_deref().unwrap_or_default())
    .execute(&mut *db)
    .await?;
    if let Some(actor) = actor {
        let details = if matches!(p.p_kind, Kind::Expense) {
            json!({"version_id":version})
        } else {
            json!({})
        };
        let receipt = sqlx::query(
            "insert into private.file_worker_evidence_audit(actor_id,action,resource_id,details)
            values($1::text::uuid,$2,$3::text::uuid,$4::text::jsonb)",
        )
        .bind(actor)
        .bind(p.p_kind.audit()?)
        .bind(target.ok_or(BAD)?)
        .bind(details.to_string())
        .execute(db)
        .await?;
        if receipt.rows_affected() != 1 {
            return Err(STATE);
        }
        return Ok(Value::Bool(true));
    }
    let Some(row) = sqlx::query(
        "select document_id::text,owner_id::text,scope,document_kind,object_path,
                original_name,mime_type,size_bytes,sha256 from private.file_worker_evidence",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(Value::Null);
    };
    let path = row.try_get::<&str, _>("object_path")?;
    if matches!(p.p_kind, Kind::Course | Kind::Expense) {
        return Ok(json!({"object_path":path}));
    }
    let mut metadata = json!({
          "id":version,"document_id":row.try_get::<&str,_>("document_id")?,
          "status":"clean","object_path":path,"original_name":row.try_get::<&str,_>("original_name")?,
          "mime_type":row.try_get::<&str,_>("mime_type")?,"size_bytes":row.try_get::<i64,_>("size_bytes")?,
          "sha256":row.try_get::<Option<&str>,_>("sha256")?,
          "document":{"owner_id":row.try_get::<&str,_>("owner_id")?,"kind":row.try_get::<&str,_>("document_kind")?,
              "scope":row.try_get::<&str,_>("scope")?,"deleted_at":null}
    });
    if let Some(grant) = p.p_grant.as_ref() {
        if !grant::validate(
            p.p_kind,
            target.as_deref().ok_or(BAD)?,
            &version,
            grant,
            &metadata,
        ) {
            return Err(DENIED);
        }
        metadata["grant_verified"] = Value::Bool(true);
    }
    Ok(metadata)
}

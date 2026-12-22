//! Private byte delivery for resources whose caller grants are verified by
//! separate authenticated routes. Never accept table, bucket or action names.
use super::*;
mod grant {
    //! Only accept a grant for this exact clean object from the caller-scoped projection.
    use super::Kind;
    use serde_json::Value;

    pub(super) fn validate(
        kind: Kind,
        target: &str,
        version: &str,
        grant: &Value,
        metadata: &Value,
    ) -> bool {
        let document = &metadata["document"];
        if !metadata["size_bytes"]
            .as_u64()
            .is_some_and(|size| size > 0 && size <= crate::upload_policy::MAX_FILE_SIZE as u64)
            || !metadata["sha256"].as_str().is_some_and(super::digest)
            || grant["sha256"] != metadata["sha256"]
            || grant["version_id"] != version
            || grant["document_id"] != metadata["document_id"]
            || metadata["status"] != "clean"
            || !document["deleted_at"].is_null()
        {
            return false;
        }
        match kind {
            Kind::Certificate => {
                grant["id"] == target
                    && grant["name"] == metadata["original_name"]
                    && grant["user_id"] == document["owner_id"]
                    && document["scope"] == "personal"
                    && document["kind"] == "certificate"
            }
            Kind::Contract => {
                version == target
                    && grant["user_id"] == document["owner_id"]
                    && grant["file_name"] == metadata["original_name"]
                    && metadata["mime_type"] == "application/pdf"
                    && document["scope"] == "personal"
                    && document["kind"] == "contract"
            }
            Kind::OrganisationContract => {
                grant["document_id"] == target
                    && grant["file_name"] == metadata["original_name"]
                    && metadata["mime_type"] == "application/pdf"
                    && document["kind"] == "organisation_contract"
            }
            _ => false,
        }
    }
}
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
    local_context!(&mut *db,
        "file_worker_version" => &version,
        "file_worker_attachment" => target.as_deref().unwrap_or_default(),
        "file_worker_kind" => p.p_kind.key(),
        "file_worker_hash" => p.p_sha256.as_deref().unwrap_or_default(),
        "file_worker_actor" => actor.as_deref().unwrap_or_default(),
    )
    .await?;
    if let Some(actor) = actor {
        let details = if matches!(p.p_kind, Kind::Expense) {
            json!({"version_id":version})
        } else {
            json!({})
        };
        let receipt = crate::invoice_repository::insert_dao::file_worker_evidence_audit(
            db,
            actor,
            p.p_kind.audit()?,
            target.ok_or(BAD)?,
            details.to_string(),
        )
        .await?;
        if receipt.rows_affected() != 1 {
            return Err(STATE);
        }
        return Ok(Value::Bool(true));
    }
    let Some(row) = crate::invoice_repository::projection_dao::file_worker_evidence()
        .row_optional(db)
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

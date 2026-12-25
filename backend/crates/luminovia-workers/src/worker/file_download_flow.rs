//! Download commands share the same verified caller and private files worker.
//! The client can select a grant but never a bucket, object path or RPC.
use super::{file_download_http::Service, uuid};
use serde_json::{Value, json};

pub(super) enum DownloadBody {
    Empty,
    Bytes(Vec<u8>),
    Stream(Box<super::document_store::CleanStream>),
}

pub(super) struct DownloadReply {
    pub(super) body: DownloadBody,
    pub(super) mime: String,
    pub(super) meta: String,
    pub(super) content_length: Option<u64>,
    pub(super) etag: Option<String>,
}

pub(super) type Failure = (u16, &'static str);
pub(super) type Download = Result<DownloadReply, Failure>;
const DENIED: Failure = (403, "access_denied");
const FAILED: Failure = (503, "download_unavailable");

impl Service {
    pub(super) async fn evidence(
        &self,
        token: &str,
        name: &str,
        args: &Value,
    ) -> Result<Value, u16> {
        if token.is_empty()
            || !args.is_object()
            || !matches!(
                name,
                "learning_file_storage_path"
                    | "file_evidence_metadata"
                    | "record_evidence_download"
                    | "record_document_download"
                    | "record_admin_file_download"
                    | "record_job_source_download"
            )
        {
            return Err(403);
        }
        self.worker
            .file_command(name, args)
            .await
            .map_err(|code| match code {
                "42501" => 403,
                "22023" => 400,
                _ => 503,
            })
    }
}
pub(super) async fn handle(service: &Service, token: &str, actor: &str, input: &Value) -> Download {
    match input["action"].as_str().unwrap_or_default() {
        "download" => super::file_download_standard::handle(service, token, actor, input).await,
        "avatar" => super::file_download_avatar::handle(service, token, actor, input).await,
        "job_source_available" | "job_source_download" => {
            super::file_download_job::handle(service, token, actor, input).await
        }
        "course_peer_feedback_download"
        | "expense_receipt_download"
        | "course_scorm_download"
        | "course_h5p_download" => {
            super::file_download_access::handle(service, token, actor, input).await
        }
        "qualification_evidence_download"
        | "contract_review_download"
        | "organisation_contract_download" => evidence_download(service, token, actor, input).await,
        _ => Err((400, "invalid_request")),
    }
}
struct Grant<'a> {
    kind: &'static str,
    target: String,
    rpc: &'static str,
    args: Value,
    owner: Option<&'a str>,
}
impl Grant<'_> {
    async fn select(&self, service: &Service, token: &str) -> Result<Value, Failure> {
        let mut grant = service
            .rpc(token, self.rpc, &self.args)
            .await
            .map_err(|_| DENIED)?;
        if let Some(owner) = self.owner {
            if grant.as_array().map(Vec::len) != Some(1)
                || grant[0]["user_id"] != owner.to_ascii_lowercase()
                || grant[0]["version_id"] != self.target
            {
                return Err(DENIED);
            }
            grant = grant[0].take();
        }
        if !grant["version_id"].as_str().is_some_and(uuid) {
            return Err(DENIED);
        }
        Ok(grant)
    }
}
async fn evidence_download(service: &Service, token: &str, actor: &str, input: &Value) -> Download {
    let id = |name: &str| input[name].as_str().filter(|s| uuid(s)).ok_or(DENIED);
    let grant = match input["action"].as_str() {
        Some("qualification_evidence_download") => Grant {
            kind: "certificate",
            target: id("evidence_id")?.into(),
            rpc: "qualification_evidence_access",
            args: json!({"p_evidence_id":input["evidence_id"]}),
            owner: None,
        },
        Some("organisation_contract_download") => Grant {
            kind: "organisation_contract",
            target: id("id")?.into(),
            rpc: "organisation_contract_download",
            args: json!({"p_organisation_id":id("organisation_id")?,"p_document_id":id("id")?.to_ascii_lowercase()}),
            owner: None,
        },
        Some("contract_review_download") => Grant {
            kind: "contract",
            target: id("version_id")?.to_ascii_lowercase(),
            rpc: "contract_registration_candidates",
            args: json!({"p_user_id":id("user_id")?,"p_version_id":id("version_id")?.to_ascii_lowercase()}),
            owner: Some(id("user_id")?),
        },
        _ => return Err(DENIED),
    };
    let selection = grant.select(service, token).await?;
    let mut args = json!({"p_kind":grant.kind,"p_target_id":grant.target,"p_version_id":selection["version_id"],"p_grant":selection});
    let row = service
        .evidence(token, "file_evidence_metadata", &args)
        .await
        .map_err(|_| DENIED)?;
    if row["grant_verified"] != true
        || row["status"] != "clean"
        || row["id"] != selection["version_id"]
    {
        return Err(DENIED);
    }
    let size = row["size_bytes"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(DENIED)?;
    let mime = row["mime_type"].as_str().ok_or(DENIED)?;
    if grant.kind != "certificate" && mime != "application/pdf" {
        return Err(DENIED);
    }
    let disposition = super::file_download_standard::download_disposition(
        row["original_name"].as_str().ok_or(DENIED)?,
    );
    let stream = service
        .open_clean_stream(
            row["object_path"].as_str().ok_or(DENIED)?,
            size,
            true,
            false,
            Some(row["sha256"].as_str().ok_or(DENIED)?),
        )
        .await
        .map_err(|_| FAILED)?;
    if grant.select(service, token).await? != selection {
        return Err(DENIED);
    }
    args.as_object_mut().ok_or(FAILED)?.remove("p_grant");
    args["p_actor_id"] = json!(actor);
    if service
        .evidence(token, "record_evidence_download", &args)
        .await
        .map_err(|_| FAILED)?
        != true
    {
        return Err(FAILED);
    }
    if grant.select(service, token).await? != selection {
        return Err(DENIED);
    }
    let content_length = stream.content_length();
    let etag = stream.etag();
    Ok(DownloadReply {
        body: DownloadBody::Stream(Box::new(stream)),
        mime: mime.into(),
        meta: disposition,
        content_length,
        etag,
    })
}

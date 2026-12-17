//! Single-operation platform deletions run on the isolated review connection.
//! The plan, fences, audit event, pending operation and structural receipt
//! commit together. Storage and identity removal belong to the accounts worker.
use super::*;
use sha2::{Digest, Sha256};

pub(in crate::invoice_repository) struct Command<'a> {
    pub request: &'a str,
    pub key: &'a str,
    pub kind: &'a str,
    pub target: &'a str,
    pub revision: Option<&'a str>,
    pub values: &'a Value,
    pub apply: bool,
    pub digest: Vec<u8>,
}
fn native(kind: &str) -> Result<&'static str> {
    Ok(match kind {
        "company" => "organisation",
        "company_contact" => "organisation_contact",
        "course_template" => "course_template",
        "course_run" => "course_run",
        "job" => "job",
        "calendar_personal" => "personal_event",
        "calendar_availability" => "availability",
        "calendar_global" => "global_event",
        "taxonomy_topic" => "topic",
        "announcement_draft" => "announcement",
        _ => return Err(BAD),
    })
}
fn request_id(actor: &str, request: &str, key: &str) -> String {
    let digest = format!(
        "{:x}",
        Sha256::digest(format!(
            "platform-json-plan-operation:{actor}:{request}:{key}"
        ))
    );
    format!(
        "{}-{}-{}-{}-{}",
        &digest[..8],
        &digest[8..12],
        &digest[12..16],
        &digest[16..20],
        &digest[20..32]
    )
}

pub(in crate::invoice_repository) async fn execute(
    repo: &InvoiceRepository,
    session: &InvoiceSession,
    p: Command<'_>,
) -> Result<Vec<u8>> {
    let kind = native(p.kind)?;
    if p.revision.is_some_and(|s| {
        s.len() != 64
            || !s
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
    }) || if p.apply {
        p.revision.is_none() || p.values != &json!({"confirmation":"DELETE"})
    } else {
        p.values != &json!({})
    } {
        return Err(BAD);
    }
    // A rehearsal only creates a transient plan and uses one repeatable snapshot.
    let mut tx = repo
        .deletion_transaction(
            session,
            if p.apply {
                "/rpc/platform_json_plan"
            } else {
                "/rpc/deletion_preview"
            },
        )
        .await?;
    if !p.apply {
        local_context!(&mut *tx,
            "request.path" => @fixed: "/rpc/platform_json_plan",
        )
        .await?;
    }
    let actor = session.actor.to_string();
    let subrequest = request_id(&actor, p.request, p.key);
    if p.apply {
        crate::invoice_repository::context_dao::Lock::key(format!(
            "platform-json-plan:{actor}:{}",
            p.request
        ))
        .acquire(&mut tx)
        .await?;
        confirm::lock_actor(&mut tx).await?;
    }
    confirm_dao::active_manager(&mut tx, &actor).await?;
    let prior = if p.apply {
        local_context!(&mut *tx,
            "delete_plan_request" => p.request,
            "delete_plan_operation" => &subrequest,
        )
        .await?;
        confirm_dao::prior(&mut tx, p.request).await?
    } else {
        None
    };
    let (revision, values) = if let Some((digest, raw)) = prior {
        if p.digest != digest {
            return Err(BAD);
        }
        let saved: Vec<Value> = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        let [receipt] = saved.as_slice() else {
            return Err(INVALID);
        };
        let revision = p.revision.ok_or(BAD)?;
        if receipt["revision"] != revision || receipt["id"] != p.target {
            return Err(DENIED);
        }
        let operation = uuid(receipt["operation_id"].as_str().ok_or(DENIED)?)?;
        let row = confirm_dao::replay(&mut tx, &subrequest, &operation, kind, p.target).await?;
        authority::replay(&mut tx, &row).await?;
        (revision.to_owned(), confirm::operation(&row)?)
    } else {
        let cat = Catalog::load(&mut tx).await?;
        let review = preview(&mut tx, &cat, kind, p.target)
            .await?
            .ok_or(DENIED)?;
        let plan = uuid(review["plan_id"].as_str().ok_or(INVALID)?)?;
        let snapshot = confirm_dao::snapshot(&mut tx, &plan, kind, p.target).await?;
        let revision = format!("{:x}", Sha256::digest(snapshot.as_bytes()));
        if p.revision.is_some_and(|given| given != revision) {
            return Err(CHANGED);
        }
        let values = if p.apply {
            let result = confirm::run(
                &mut tx,
                Confirmation {
                    p_plan_id: plan,
                    p_request_id: subrequest,
                    p_confirmation: "DELETE".into(),
                },
            )
            .await?;
            let operation = uuid(result["operation_id"].as_str().ok_or(INVALID)?)?;
            let saved = json!([{"id":p.target,"revision":revision,"operation_id":operation}]);
            let wrote = crate::invoice_repository::insert_dao::deletion_plan_record(
                &mut tx,
                p.request,
                &p.digest,
                saved.to_string(),
            )
            .await?;
            if wrote.rows_affected() != 1 {
                return Err(INVALID);
            }
            result
        } else {
            json!({"kind":kind,"label":review["label"],"counts":review["counts"],"blockers":review["blockers"],"can_confirm":review["can_confirm"],"requires_confirmation":true})
        };
        (revision, values)
    };
    let output=serde_json::to_vec(&json!({"format":"luminovia.platform.result","version":1,"applied":p.apply,"results":[{"key":p.key,"kind":p.kind,"action":"delete","id":p.target,"revision":revision,"values":values}]})).map_err(|_|INVALID)?;
    if output.len() > BYTES {
        return Err(ReadError::TooLarge);
    }
    if p.apply {
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(output)
}

use super::*;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveQualificationEvidenceInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_topic_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_version_id: Option<String>,
    p_request_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AttestQualificationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Decision {
    p_user_id: String,
    p_topic_id: String,
    p_verified: bool,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_valid_until: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_evidence_id: Option<String>,
    p_request_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::catalogue) struct Verify {
    p_user_id: String,
    p_topic_id: String,
    p_verified: bool,
    p_valid_until: Option<String>,
}
struct Command {
    user: String,
    topic: String,
    request: Option<String>,
    expected: Option<i32>,
    hash: String,
}
struct State {
    version: i32,
    evidence: Option<String>,
    verified: bool,
    expiry: Option<String>,
}
impl Command {
    async fn begin(&self, db: &mut PgConnection) -> Result<Option<State>> {
        if self.expected.is_some_and(|x| x < 0) {
            return Err(BAD);
        }
        context(db, &self.user).await?;
        crate::invoice_repository::row_dao::skill_write_profiles_on_id_by_id_actor_share()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::skill_write_profiles_on_id_by_id_share(&self.user)
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::context_dao::Lock::actor("qualification-request:", "")
            .acquire(&mut *db)
            .await?;
        if let Some(key) = &self.request
            && let Some(prior) =
                crate::invoice_repository::projection_dao::skill_write_requests_for_request_id(key)
                    .scalar_optional::<String>(&mut *db)
                    .await?
        {
            return if prior == self.hash {
                Ok(None)
            } else {
                Err(BAD)
            };
        }
        let cutoff = Timestamp::now()
            .checked_sub(jiff::SignedDuration::from_secs(60))
            .map_err(|_| INVALID)?;
        if super::dao::quota_reached(db, utc(cutoff), 30).await? {
            return Err(ReadError::TooLarge);
        }
        let old = wire_read_dao::topic(&mut *db, &self.user, &self.topic)
            .await?
            .ok_or(BAD)?;
        taxonomy_dao::qualification(db, &self.user, &self.topic, None).await?;
        let (version, evidence) = wire_read_dao::state(db, &self.user, &self.topic)
            .await?
            .ok_or(STALE)?;
        if self.expected.is_some_and(|n| version != n) {
            return Err(STALE);
        }
        Ok(Some(State {
            version: version.checked_add(1).ok_or(INVALID)?,
            evidence,
            verified: flag(&old, "verified")?,
            expiry: optional(&old, "valid_until")?,
        }))
    }
    async fn finish(
        &self,
        db: &mut PgConnection,
        version: i32,
        evidence: Option<&str>,
    ) -> Result<()> {
        if !taxonomy_dao::qualification(db, &self.user, &self.topic, Some((version, evidence)))
            .await?
        {
            return Err(STALE);
        }
        if let Some(token) = &self.request {
            wire_read_dao::request(db, token, &self.hash).await?;
        }
        Ok(())
    }
}
pub(in crate::invoice_repository::catalogue) async fn save(
    db: &mut PgConnection,
    p: Save,
) -> Result<Value> {
    let topic = id(&p.p_topic_id)?;
    let version = p.p_version_id.as_deref().map(id).transpose()?;
    let hash = fingerprint(&canonical(&json!([
        "evidence",
        topic,
        version,
        p.p_expected_version
    ])));
    let c = Command {
        user: teacher(db, None).await?,
        topic,
        hash,
        request: Some(id(&p.p_request_id)?),
        expected: Some(p.p_expected_version),
    };
    if let Some(old) = c.begin(db).await? {
        let checksum = if let Some(key) = &version {
            let digest = wire_read_dao::document_digest(&mut *db, key)
                .await?
                .ok_or(DENIED)?;
            if !hash_valid(&digest) {
                return Err(BAD);
            }
            Some(digest)
        } else {
            None
        };
        if let Some(previous) = &old.evidence {
            let action_at = jiff::Timestamp::now().to_string();
            wire_read_dao::withdraw(&mut *db, previous, &c.topic, &action_at)
                .await?
                .ok_or(STALE)?;
        }
        let proof: Option<String> = if let Some(key) = &version {
            Some(wire_read_dao::proof(&mut *db, &c.topic, key, checksum).await?)
        } else {
            None
        };
        c.finish(db, old.version, proof.as_deref()).await?;
        crate::invoice_repository::insert_dao::skill_write_events(
            &mut *db,
            &c.topic,
            if proof.is_some() { "bind" } else { "withdraw" },
            old.version,
            proof.or(old.evidence),
        )
        .await?;
    }
    record(db, &c.user, &c.topic).await
}
pub(in crate::invoice_repository::catalogue) async fn attest(
    db: &mut PgConnection,
    p: Decision,
) -> Result<Value> {
    let selection = Verify {
        p_user_id: p.p_user_id,
        p_topic_id: p.p_topic_id,
        p_verified: p.p_verified,
        p_valid_until: p.p_valid_until,
    };
    decide(
        db,
        selection,
        p.p_evidence_id.as_deref().map(id).transpose()?,
        Some(p.p_expected_version),
        Some(id(&p.p_request_id)?),
    )
    .await
}
pub(in crate::invoice_repository::catalogue) async fn verify(
    db: &mut PgConnection,
    p: Verify,
) -> Result<Value> {
    decide(db, p, None, None, None).await?;
    Ok(Value::Null)
}
async fn decide(
    db: &mut PgConnection,
    p: Verify,
    proof: Option<String>,
    expected: Option<i32>,
    request: Option<String>,
) -> Result<Value> {
    let user = id(&p.p_user_id)?;
    let topic = id(&p.p_topic_id)?;
    let until = p
        .p_valid_until
        .map(|s| {
            s.parse::<Timestamp>()
                .map_err(|_| BAD)
                .and_then(|t| Timestamp::from_microsecond(t.as_microsecond()).map_err(|_| BAD))
        })
        .transpose()?;
    if !p.p_verified && proof.is_some() {
        return Err(BAD);
    }
    let mut expiry = until.map(utc);
    let hash = fingerprint(&canonical(&json!([
        "attest",
        user,
        topic,
        p.p_verified,
        expiry,
        proof,
        expected
    ])));
    let c = Command {
        user,
        topic,
        hash,
        request,
        expected,
    };
    if let Some(old) = c.begin(db).await? {
        if p.p_verified && until.is_some_and(|t| t <= Timestamp::now()) {
            return Err(BAD);
        }
        if !p.p_verified {
            expiry = None
        }
        if let Some(key) = &proof {
            if old.evidence.as_ref() != Some(key) {
                return Err(DENIED);
            }
            wire_read_dao::lock_evidence(&mut *db, key, &c.user, &c.topic)
                .await?
                .ok_or(DENIED)?;
        }
        let basis = if proof.is_some() {
            "document_evidence"
        } else {
            "management_attestation"
        };
        wire_read_dao::verify(&mut *db, &c.user, &c.topic, p.p_verified, expiry.as_deref())
            .await?
            .ok_or(STALE)?;
        c.finish(db, old.version, old.evidence.as_deref()).await?;
        wire_read_dao::attestation_event(
            &mut *db,
            wire_read_dao::AttestationEventArgs {
                user: &c.user,
                topic: &c.topic,
                version: old.version,
                proof: proof.as_deref(),
                verified: p.p_verified,
                expiry: expiry.as_deref(),
                basis,
            },
        )
        .await?;
        let detail = json!({"topic_id":c.topic,"previous_verified":old.verified,"previous_valid_until":old.expiry,"verified":p.p_verified,"valid_until":expiry,"basis":basis});
        crate::invoice_repository::journal_dao::skill_write_audit(
            &mut *db,
            &c.user,
            &(detail.to_string()),
        )
        .await?;
    }
    record(db, &c.user, &c.topic).await
}

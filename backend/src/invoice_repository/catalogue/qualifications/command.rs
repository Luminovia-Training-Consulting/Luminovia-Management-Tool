use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::catalogue) struct Save {
    p_topic_id: String,
    p_version_id: Option<String>,
    p_request_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::catalogue) struct Decision {
    p_user_id: String,
    p_topic_id: String,
    p_verified: bool,
    p_valid_until: Option<String>,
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
                crate::invoice_repository::projection_dao::skill_write_requests_for_request_id(&key)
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
        if crate::invoice_repository::quota::reached(db, sqlx::query("select 1 from private.skill_write_events where created_at>$1::text::timestamptz limit 1 offset $2").bind(utc(cutoff)), 30).await?{return Err(ReadError::TooLarge)}
        let old=sqlx::query("select verified,valid_until::text from private.skill_write_topics where user_id=$1::text::uuid and topic_id=$2::text::uuid for update")
 .bind(&self.user).bind(&self.topic).fetch_optional(&mut *db).await?.ok_or(BAD)?;
        sqlx::query(crate::invoice_repository::business_activity::CREATED_SKILL_WRITE_STATE)
            .bind(&self.user)
            .bind(&self.topic)
            .execute(&mut *db)
            .await?;
        let (version,evidence):(i32,Option<String>)=sqlx::query_as("select version,evidence_id::text from private.skill_write_state where user_id=$1::text::uuid and topic_id=$2::text::uuid for update")
 .bind(&self.user).bind(&self.topic).fetch_optional(db).await?.ok_or(STALE)?;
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
        sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_SKILL_WRITE_STATE,
        )
        .bind(&self.user)
        .bind(&self.topic)
        .bind(version)
        .bind(evidence)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
        if let Some(token) = &self.request {
            sqlx::query("insert into private.skill_write_requests(actor_id,request_id,request_hash) values(auth.uid(),$1::text::uuid,$2)").bind(token).bind(&self.hash).execute(db).await?;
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
            let digest:String=sqlx::query_scalar("select v.sha256 from private.skill_write_doc d join private.skill_write_clean v on v.document_id=d.id where v.id=$1::text::uuid for share of d,v")
 .bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
            if !hash_valid(&digest) {
                return Err(BAD);
            }
            Some(digest)
        } else {
            None
        };
        if let Some(previous) = &old.evidence {
            let action_at = jiff::Timestamp::now().to_string();
            sqlx::query("update private.skill_write_proof set withdrawn_at=$3::text::timestamptz where id=$1::text::uuid and topic_id=$2::text::uuid returning id").bind(previous).bind(&c.topic).bind(&action_at).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        }
        let proof: Option<String> = if let Some(key) = &version {
            Some(sqlx::query_scalar("insert into private.skill_write_proof(user_id,topic_id,document_version_id,sha256) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3) returning id::text")
 .bind(&c.topic).bind(key).bind(checksum).fetch_one(&mut *db).await?)
        } else {
            None
        };
        c.finish(db, old.version, proof.as_deref()).await?;
        sqlx::query("insert into private.skill_write_events(user_id,topic_id,actor_id,action,version,evidence_id) values(auth.uid(),$1::text::uuid,auth.uid(),$2,$3,$4::text::uuid)")
 .bind(&c.topic).bind(if proof.is_some(){"bind"}else{"withdraw"}).bind(old.version).bind(proof.or(old.evidence)).execute(&mut *db).await?;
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
            sqlx::query("select d.id from private.skill_write_doc d join private.skill_proofs e on e.document_id=d.id where e.id=$1::text::uuid and e.user_id=$2::text::uuid and e.topic_id=$3::text::uuid for share of d")
 .bind(key).bind(&c.user).bind(&c.topic).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        }
        let basis = if proof.is_some() {
            "document_evidence"
        } else {
            "management_attestation"
        };
        sqlx::query("update private.skill_write_topics set verified=$3,valid_until=$4::text::timestamptz where user_id=$1::text::uuid and topic_id=$2::text::uuid returning verified")
 .bind(&c.user).bind(&c.topic).bind(p.p_verified).bind(&expiry).fetch_optional(&mut *db).await?.ok_or(STALE)?;
        c.finish(db, old.version, old.evidence.as_deref()).await?;
        sqlx::query("insert into private.skill_write_events(user_id,topic_id,actor_id,action,version,evidence_id,verified,valid_until,basis)
 values($1::text::uuid,$2::text::uuid,auth.uid(),'attest',$3,$4::text::uuid,$5,$6::text::timestamptz,$7)")
 .bind(&c.user).bind(&c.topic).bind(old.version).bind(&proof).bind(p.p_verified).bind(&expiry).bind(basis).execute(&mut *db).await?;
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

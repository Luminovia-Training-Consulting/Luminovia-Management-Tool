use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::qa;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q};
use crate::qa::util::{QaError, random_uuid};

#[derive(Clone)]
struct HandoverCtx {
    db: Arc<TestDatabase>,
    teacher: String,
    replacement: String,
    peer: String,
    unqualified: String,
    admin: String,
    participant: String,
    topic: String,
    sequence: Arc<AtomicUsize>,
}

struct JobFixture {
    job: String,
    claim: String,
    start: String,
}

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

impl HandoverCtx {
    async fn text_rpc(
        &self,
        who: &str,
        name: &str,
        args: &[&str],
        aal: &str,
    ) -> Result<String, QaError> {
        self.db
            .actor_with_aal(
                who,
                aal,
                &format!("select public.{name}({})", args.join(",")),
            )
            .await
    }

    async fn rpc(&self, who: &str, name: &str, args: &[&str], aal: &str) -> Result<Value, QaError> {
        let raw = self.text_rpc(who, name, args, aal).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    async fn make(&self, commission: bool) -> Result<JobFixture, QaError> {
        let job = random_uuid();
        let seq = self.sequence.fetch_add(1, Ordering::SeqCst) + 1;
        let start = format!(
            "'2044-01-01T08:00:00Z'::timestamptz+interval '{} days'",
            seq * 10
        );
        self.db
            .sql(&format!(
                "insert into public.jobs(id,title,customer_name,delivery_type,location,status,amount,currency,rate_unit,total_amount,terms,requires_contract)
      values({job_q},'Fictional immutable handover','Fictional academy','online','https://example.invalid/teaching','published',125,'EUR','per_day',625,'Accepted fictional whole-block agreement',false);
      insert into public.job_sessions(job_id,starts_at,ends_at) select {job_q},{start}+make_interval(days=>n),{start}+make_interval(days=>n,hours=>6) from generate_series(0,4)n;
      insert into public.job_requirements(job_id,topic_id) values({job_q},{topic_q});",
                job_q = q(&job),
                topic_q = q(&self.topic),
            ))
            .await?;
        if commission {
            let organisation = random_uuid();
            self.db
                .sql(&format!(
                    "insert into public.organisations(id,name) values({org_q},'Fictional handover finance client');
          insert into private.job_commission_offers(job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode)
          select id,{org_q},amount*2.4,total_amount*2.4,round((amount*2.4-amount)/(amount*2.4)*100,2),total_amount*2.4-total_amount,amount,total_amount,currency,'legacy' from public.jobs where id={job_q};",
                    org_q = q(&organisation),
                    job_q = q(&job),
                ))
                .await?;
        }
        let claim = self
            .rpc(
                &self.teacher,
                "claim_job",
                &[&q(&job), &q(&random_uuid()), "1"],
                "aal1",
            )
            .await?;
        assert_eq!(claim["status"], "confirmed");
        let claim_id = claim["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim_id missing from claim_job response"))?
            .to_owned();
        Ok(JobFixture {
            job,
            claim: claim_id,
            start,
        })
    }

    async fn propose(
        &self,
        fixture: &JobFixture,
        target: &str,
        who: &str,
        key: &str,
        aal: &str,
    ) -> Result<String, QaError> {
        self.text_rpc(
            who,
            "propose_job_substitution",
            &[
                &q(&fixture.claim),
                &q(target),
                &q("Fictional replacement requested"),
                &q(key),
            ],
            aal,
        )
        .await
    }

    async fn offers(&self, who: &str, job: Option<&str>, aal: &str) -> Result<Value, QaError> {
        let job_arg = match job {
            Some(j) => q(j),
            None => "null".to_owned(),
        };
        self.rpc(who, "job_substitutions", &[&job_arg], aal).await
    }

    async fn accept(
        &self,
        id: &str,
        who: &str,
        hash: Option<&str>,
        consent: bool,
        key: Option<&str>,
    ) -> Result<Value, QaError> {
        let own_hash = self
            .offers(who, None, "aal1")
            .await?
            .as_array()
            .and_then(|arr| arr.iter().find(|offer| offer["id"].as_str() == Some(id)))
            .and_then(|offer| offer["quote_hash"].as_str())
            .map(str::to_owned);
        let effective_hash = hash
            .map(str::to_owned)
            .or(own_hash)
            .unwrap_or_else(|| "forged".to_owned());
        let effective_key = key.map(str::to_owned).unwrap_or_else(random_uuid);
        let consent_str = if consent { "true" } else { "false" };
        self.rpc(
            who,
            "respond_job_substitution",
            &[
                &q(id),
                &q("accept"),
                &q(&effective_hash),
                &q(&effective_key),
                consent_str,
            ],
            "aal1",
        )
        .await
    }

    async fn summary(&self, fixture: &JobFixture) -> Result<String, QaError> {
        self.db
            .sql(&format!(
                "select jsonb_build_object('claims',(select jsonb_agg(to_jsonb(c) order by c.id) from public.job_claims c where c.job_id={}),'sessions',(select jsonb_agg(to_jsonb(s) order by s.id) from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id={}))",
                q(&fixture.job),
                q(&fixture.job),
            ))
            .await
    }

    async fn prepare_invoice(&self) -> Result<String, QaError> {
        let document = random_uuid();
        let version = random_uuid();
        let key = random_uuid();
        let obj_path = format!("{}/{}/{}", self.teacher, document, version);
        let sha = "1".repeat(64);
        self.db
            .sql(&format!(
                "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values({doc_q},{t_q},{t_q},'personal','invoice','Fictional invoice.pdf','application/pdf',100,'clean',{k_q});
        insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values({ver_q},{doc_q},{t_q},{k_q},1,{obj_q},'Fictional invoice.pdf','application/pdf',100,{sha_q},'clean');
        update public.documents set current_version_id={ver_q} where id={doc_q};",
                doc_q = q(&document),
                t_q = q(&self.teacher),
                k_q = q(&key),
                ver_q = q(&version),
                obj_q = q(&obj_path),
                sha_q = q(&sha),
            ))
            .await?;
        Ok(version)
    }

    async fn submit_invoice(&self, fixture: &JobFixture, version: &str) -> Result<String, QaError> {
        let title = format!("Fictional handover {}", random_uuid());
        self.db
            .actor(
                &self.teacher,
                &format!(
                    "select public.submit_invoice({},array[{}::uuid],{},current_date,current_date+7,{})",
                    q(&title),
                    q(&fixture.claim),
                    q(version),
                    q(&random_uuid()),
                ),
            )
            .await
    }
}

/// Ported from `scripts/assignment-handover-db-tests.mjs`.
/// Verifies isolated PostgreSQL waitlist/substitution races and immutable work.
#[tokio::test]
async fn db_assignment_handover() {
    if !qa::require_portal_test_mode("db_assignment_handover") {
        return;
    }

    let options = TestDatabaseOptions::migrations_through("20261116091012");
    qa::db::with_test_database("assignment_handover", options, |db| async move {
        let teacher = random_uuid();
        let replacement = random_uuid();
        let peer = random_uuid();
        let unqualified = random_uuid();
        let admin = random_uuid();
        let participant = random_uuid();
        let topic = random_uuid();

        let all_users = [
            &teacher,
            &replacement,
            &peer,
            &unqualified,
            &admin,
            &participant,
        ];
        let users_sql = all_users
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");
        let lecturers_sql = [&teacher, &replacement, &peer, &unqualified]
            .iter()
            .map(|id| format!("({},'lecturer')", q(id)))
            .collect::<Vec<_>>()
            .join(",");
        let qualified_sql = [&teacher, &replacement, &peer, &admin]
            .iter()
            .map(|id| format!("({},{},true)", q(id), q(&topic)))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
                   values {users_sql};
    insert into public.user_roles(user_id,role) values{lecturers_sql},({admin_q},'admin'),({part_q},'participant');
    insert into public.topics(id,kind,label_de,label_en) values({topic_q},'topic','Fiktives qualifiziertes Thema','Fictional qualified topic');
    insert into public.lecturer_topics(user_id,topic_id,verified) values{qualified_sql};
    update public.profiles set display_name=case id when {rep_q} then 'Fictional Replacement' when {peer_q} then 'Fictional Peer' else 'Fictional Actor' end;",
            admin_q = q(&admin),
            part_q = q(&participant),
            topic_q = q(&topic),
            rep_q = q(&replacement),
            peer_q = q(&peer),
        ))
        .await?;
        db.apply_password_only_permission_policy().await?;

        let ctx = HandoverCtx {
            db: db.clone(),
            teacher,
            replacement,
            peer,
            unqualified,
            admin,
            participant,
            topic,
            sequence: Arc::new(AtomicUsize::new(0)),
        };

        let mut checks: usize = 0;

        // 1. Waitlist joins/leaves deduplicate without allocating a single session or exposing other waiters
        {
            let f = ctx.make(false).await?;
            let before = ctx.summary(&f).await?;
            let mut set = JoinSet::new();
            for _ in 0..20 {
                let c = ctx.clone();
                let job = f.job.clone();
                set.spawn(async move {
                    c.rpc(&c.replacement, "set_job_waitlist", &[&q(&job), "true"], "aal1")
                        .await
                });
            }
            let mut attempts = Vec::with_capacity(20);
            while let Some(res) = set.join_next().await {
                let val = res.map_err(|e| QaError::new(format!("join error: {e}")))??;
                attempts.push(val);
            }
            assert!(attempts.iter().all(|x| x["joined"] == true));
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from private.job_waitlist where job_id={}",
                        q(&f.job)
                    ))
                    .await?,
                "1"
            );
            assert_eq!(ctx.summary(&f).await?, before);
            assert_eq!(
                ctx.rpc(&ctx.peer, "job_waitlist", &[&q(&f.job)], "aal1")
                    .await?["joined"],
                false
            );
            assert_err_matches(
                ctx.db
                    .actor_with_aal(&ctx.admin, "aal1", "select * from private.job_waitlist")
                    .await,
                "permission denied",
            );
            assert_err_matches(
                ctx.rpc(&ctx.participant, "set_job_waitlist", &[&q(&f.job), "true"], "aal1")
                    .await,
                "42501",
            );
            ctx.rpc(&ctx.replacement, "set_job_waitlist", &[&q(&f.job), "false"], "aal1")
                .await?;
            assert_eq!(
                ctx.rpc(&ctx.replacement, "set_job_waitlist", &[&q(&f.job), "false"], "aal1")
                    .await?["joined"],
                false
            );
            assert_err_matches(
                ctx.rpc(&ctx.teacher, "set_job_waitlist", &[&q(&f.job), "true"], "aal1")
                    .await,
                "22023",
            );
            println!(
                "PASS Waitlist joins/leaves deduplicate without allocating a single session or exposing other waiters"
            );
            checks += 1;
        }

        // 2. Reopening notifies only currently eligible subscribed waiters and never reserves the reopened place
        {
            let f = ctx.make(false).await?;
            for who in [&ctx.replacement, &ctx.unqualified, &ctx.peer] {
                ctx.rpc(who, "set_job_waitlist", &[&q(&f.job), "true"], "aal1")
                    .await?;
            }
            ctx.db
                .sql(&format!(
                    "update private.notification_preferences set job_updates=false where user_id={}",
                    q(&ctx.peer)
                ))
                .await?;
            ctx.text_rpc(
                &ctx.teacher,
                "cancel_job_assignment",
                &[
                    &q(&f.claim),
                    &q("Fictional cancellation for reopened course"),
                    &q(&random_uuid()),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(
                ctx.rpc(&ctx.replacement, "job_waitlist", &[&q(&f.job)], "aal1")
                    .await?["joined"],
                true
            );
            let version = ctx
                .db
                .sql(&format!(
                    "select lifecycle_version from public.jobs where id={}",
                    q(&f.job)
                ))
                .await?;
            ctx.text_rpc(
                &ctx.admin,
                "manage_job_offer",
                &[
                    &q(&f.job),
                    &q("reopen"),
                    &version,
                    &q(&random_uuid()),
                    &q("{\"reason\":\"Fictional reopened whole block\"}"),
                ],
                "aal1",
            )
            .await?;
            let ids = ctx
                .db
                .sql_json(&format!(
                    "select coalesce(jsonb_agg(user_id),'[]') from public.notifications where resource_id={} and kind='job_waitlist_available'",
                    q(&f.job)
                ))
                .await?;
            assert_eq!(ids, json!([ctx.replacement]));
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.job_claims where job_id={} and status='confirmed'",
                        q(&f.job)
                    ))
                    .await?,
                "0"
            );
            let job_q = q(&f.job);
            let k0 = q(&random_uuid());
            let k1 = q(&random_uuid());
            let args0 = [job_q.as_str(), k0.as_str(), "1"];
            let args1 = [job_q.as_str(), k1.as_str(), "1"];
            let (w0, w1) = tokio::join!(
                ctx.rpc(&ctx.replacement, "claim_job", &args0, "aal1"),
                ctx.rpc(&ctx.peer, "claim_job", &args1, "aal1"),
            );
            let winners = [w0?, w1?];
            assert_eq!(
                winners.iter().filter(|x| x["status"] == "confirmed").count(),
                1
            );
            assert_eq!(
                winners.iter().filter(|x| x["status"] == "filled").count(),
                1
            );
            ctx.db
                .sql(&format!(
                    "update private.notification_preferences set job_updates=true where user_id={}",
                    q(&ctx.peer)
                ))
                .await?;
            println!(
                "PASS Reopening notifies only currently eligible subscribed waiters and never reserves the reopened place"
            );
            checks += 1;
        }

        // 3. Only source assignee or current permission management proposes; candidate projection exposes no private calendars
        {
            let f = ctx.make(false).await?;
            let candidates = ctx
                .rpc(&ctx.teacher, "substitution_candidates", &[&q(&f.claim)], "aal1")
                .await?;
            let candidates_arr = candidates
                .as_array()
                .ok_or_else(|| QaError::new("expected candidates array"))?;
            assert!(candidates_arr.iter().any(|x| x["id"] == ctx.replacement));
            assert!(!candidates_arr.iter().any(|x| x["id"] == ctx.unqualified));
            assert!(candidates_arr.iter().all(|x| {
                let Some(obj) = x.as_object() else {
                    return false;
                };
                let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
                keys.sort_unstable();
                keys == ["display_name", "id"]
            }));
            for who in [&ctx.peer, &ctx.participant] {
                assert_err_matches(
                    ctx.propose(&f, &ctx.replacement, who, &random_uuid(), "aal1")
                        .await,
                    "42501",
                );
            }
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.admin, &random_uuid(), "aal1")
                .await?;
            let rep_offers = ctx.offers(&ctx.replacement, None, "aal1").await?;
            let own_offer = rep_offers
                .as_array()
                .and_then(|arr| arr.iter().find(|x| x["id"].as_str() == Some(&id)))
                .ok_or_else(|| QaError::new("expected offer for replacement"))?;
            assert_eq!(own_offer["can_accept"], true);
            assert_eq!(
                ctx.offers(&ctx.peer, None, "aal1")
                    .await?
                    .as_array()
                    .map_or(0, Vec::len),
                0
            );
            assert_err_matches(
                ctx.offers(&ctx.peer, Some(&f.job), "aal1").await,
                "42501",
            );
            assert_err_matches(
                ctx.db
                    .actor(&ctx.replacement, "select * from private.job_substitutions")
                    .await,
                "permission denied",
            );
            assert_err_matches(
                ctx.accept(&id, &ctx.admin, None, true, None).await,
                "42501",
            );
            println!(
                "PASS Only source assignee or current permission management proposes; candidate projection exposes no private calendars"
            );
            checks += 1;
        }

        // 4. Proposal retries are exact, immutable and do not cancel source work or expose other contracts
        {
            let f = ctx.make(false).await?;
            let key = random_uuid();
            let before = ctx.summary(&f).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &key, "aal1")
                .await?;
            assert_eq!(
                ctx.propose(&f, &ctx.replacement, &ctx.teacher, &key, "aal1")
                    .await?,
                id
            );
            assert_err_matches(
                ctx.propose(&f, &ctx.peer, &ctx.teacher, &key, "aal1").await,
                "22023",
            );
            assert_err_matches(
                ctx.propose(&f, &ctx.peer, &ctx.teacher, &random_uuid(), "aal1")
                    .await,
                "23505",
            );
            assert_eq!(ctx.summary(&f).await?, before);
            let rep_offers = ctx.offers(&ctx.replacement, None, "aal1").await?;
            let offer = rep_offers
                .as_array()
                .and_then(|arr| arr.iter().find(|x| x["id"].as_str() == Some(&id)))
                .ok_or_else(|| QaError::new("expected offer"))?;
            assert_eq!(
                offer["quote"]["sessions"].as_array().map(Vec::len),
                Some(5)
            );
            assert_eq!(offer["quote"]["total_amount"].as_f64(), Some(625.0));
            let quote_json = serde_json::to_string(&offer["quote"])?;
            assert!(!quote_json.contains("contract_id"));
            assert!(!quote_json.contains("platform_percent"));
            assert_err_matches(
                ctx.db
                    .sql(&format!(
                        "update private.job_substitutions set quote='{{}}' where id={}",
                        q(&id)
                    ))
                    .await,
                "23514",
            );
            assert_err_matches(
                ctx.accept(&id, &ctx.replacement, None, false, None).await,
                "22023",
            );
            assert_err_matches(
                ctx.accept(&id, &ctx.replacement, Some("forged"), true, None)
                    .await,
                "22023",
            );
            println!(
                "PASS Proposal retries are exact, immutable and do not cancel source work or expose other contracts"
            );
            checks += 1;
        }

        // 5. Acceptance transfers every session atomically, preserves the old accepted deal and revokes old chat/files
        {
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            let original = ctx
                .db
                .sql_json(&format!(
                    "select to_jsonb(c)-'status' from public.job_claims c where id={}",
                    q(&f.claim)
                ))
                .await?;
            let doc = random_uuid();
            ctx.db
                .sql(&format!(
                    "insert into public.documents(id,owner_id,uploaded_by,scope,kind,job_id,original_name,mime_type,size_bytes,status,client_id) values({},{},{},'job_after','material',{},'Fictional protected handout.pdf','application/pdf',1,'clean',{})",
                    q(&doc),
                    q(&ctx.admin),
                    q(&ctx.admin),
                    q(&f.job),
                    q(&random_uuid()),
                ))
                .await?;
            assert_eq!(
                ctx.db
                    .actor(
                        &ctx.teacher,
                        &format!("select private.can_access_document({})", q(&doc))
                    )
                    .await?,
                "t"
            );
            let key = random_uuid();
            let result = ctx
                .accept(&id, &ctx.replacement, None, true, Some(&key))
                .await?;
            assert_eq!(result["status"], "confirmed");
            assert_eq!(
                ctx.accept(&id, &ctx.replacement, None, true, Some(&key))
                    .await?["claim_id"],
                result["claim_id"]
            );
            let new_claim_id = result["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("claim_id missing"))?;
            let copied = ctx
                .db
                .sql_json(&format!(
                    "select to_jsonb(c) from public.job_claims c where id={}",
                    q(new_claim_id)
                ))
                .await?;
            for field in [
                "amount",
                "currency",
                "rate_unit",
                "total_amount",
                "terms",
                "terms_version",
            ] {
                assert_eq!(copied[field], original[field]);
            }
            assert_eq!(
                ctx.db
                    .sql_json(&format!(
                        "select to_jsonb(c)-'status' from public.job_claims c where id={}",
                        q(&f.claim)
                    ))
                    .await?,
                original
            );
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select status from public.job_claims where id={}",
                        q(&f.claim)
                    ))
                    .await?,
                "cancelled"
            );
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                        q(new_claim_id)
                    ))
                    .await?,
                "5"
            );
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.assignment_sessions where claim_id={} and released_at is not null",
                        q(&f.claim)
                    ))
                    .await?,
                "5"
            );
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.job_claims where job_id={} and status='confirmed'",
                        q(&f.job)
                    ))
                    .await?,
                "1"
            );
            assert_eq!(
                ctx.db
                    .actor(
                        &ctx.teacher,
                        &format!("select private.can_access_document({})", q(&doc))
                    )
                    .await?,
                "f"
            );
            assert_eq!(
                ctx.db
                    .actor(
                        &ctx.replacement,
                        &format!("select private.can_access_document({})", q(&doc))
                    )
                    .await?,
                "t"
            );
            let room = ctx
                .db
                .sql(&format!(
                    "select id from public.chat_rooms where job_id={}",
                    q(&f.job)
                ))
                .await?;
            assert_eq!(
                ctx.db
                    .actor(
                        &ctx.teacher,
                        &format!("select private.can_access_chat_room({})", q(&room))
                    )
                    .await?,
                "f"
            );
            assert_eq!(
                ctx.db
                    .actor(
                        &ctx.replacement,
                        &format!("select private.can_access_chat_room({})", q(&room))
                    )
                    .await?,
                "t"
            );
            let rep_offers = ctx.offers(&ctx.replacement, None, "aal1").await?;
            let final_offer = rep_offers
                .as_array()
                .and_then(|arr| arr.iter().find(|x| x["id"].as_str() == Some(&id)))
                .ok_or_else(|| QaError::new("expected offer"))?;
            assert_eq!(final_offer["status"], "accepted");
            println!(
                "PASS Acceptance transfers every session atomically, preserves the old accepted deal and revokes old chat/files"
            );
            checks += 1;
        }

        // 6. Fifty simultaneous acceptance retries have one replacement claim and one complete calendar block
        {
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            let key = random_uuid();
            let mut set = JoinSet::new();
            for _ in 0..50 {
                let c = ctx.clone();
                let offer_id = id.clone();
                let k = key.clone();
                set.spawn(async move {
                    c.accept(&offer_id, &c.replacement, None, true, Some(&k))
                        .await
                });
            }
            let mut replies = Vec::with_capacity(50);
            while let Some(res) = set.join_next().await {
                let val = res.map_err(|e| QaError::new(format!("join error: {e}")))??;
                replies.push(val);
            }
            assert!(replies.iter().all(|r| r["status"] == "confirmed"));
            let claim_ids: BTreeSet<&str> = replies
                .iter()
                .filter_map(|r| r["claim_id"].as_str())
                .collect();
            assert_eq!(claim_ids.len(), 1);
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.job_claims where job_id={}",
                        q(&f.job)
                    ))
                    .await?,
                "2"
            );
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.assignment_sessions a join public.job_claims c on c.id=a.claim_id where c.job_id={} and a.released_at is null",
                        q(&f.job)
                    ))
                    .await?,
                "5"
            );
            println!(
                "PASS Fifty simultaneous acceptance retries have one replacement claim and one complete calendar block"
            );
            checks += 1;
        }

        // 7. New conflicts, revoked qualifications, missing contracts and changed quotes revalidate without partial releases
        {
            for condition in [
                "calendar",
                "availability",
                "qualification",
                "contract",
                "quote",
            ] {
                let f = ctx.make(false).await?;
                let id = ctx
                    .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                    .await?;
                let before = ctx.summary(&f).await?;
                let mut event: Option<String> = None;
                match condition {
                    "calendar" => {
                        let ev = ctx
                            .db
                            .actor(
                                &ctx.replacement,
                                &format!(
                                    "insert into public.personal_events(user_id,title,starts_at,ends_at) values({},'PRIVATE changed event',{},{}+interval '1 hour') returning id",
                                    q(&ctx.replacement),
                                    f.start,
                                    f.start
                                ),
                            )
                            .await?;
                        event = Some(ev);
                    }
                    "availability" => {
                        let ev = random_uuid();
                        ctx.db
                            .sql(&format!(
                                "insert into public.lecturer_availability(id,user_id,kind,starts_at,ends_at) values({},{},'unavailable',{},{}+interval '1 hour')",
                                q(&ev),
                                q(&ctx.replacement),
                                f.start,
                                f.start
                            ))
                            .await?;
                        event = Some(ev);
                    }
                    "qualification" => {
                        ctx.db
                            .sql(&format!(
                                "update public.lecturer_topics set verified=false where user_id={} and topic_id={}",
                                q(&ctx.replacement),
                                q(&ctx.topic)
                            ))
                            .await?;
                    }
                    "contract" => {
                        ctx.db
                            .sql(&format!(
                                "update public.jobs set requires_contract=true where id={};",
                                q(&f.job)
                            ))
                            .await?;
                    }
                    "quote" => {
                        ctx.db
                            .sql(&format!(
                                "update public.jobs set location='https://example.invalid/changed' where id={}",
                                q(&f.job)
                            ))
                            .await?;
                    }
                    _ => unreachable!(),
                }
                let response = ctx.accept(&id, &ctx.replacement, None, true, None).await?;
                let expected = match condition {
                    "calendar" | "availability" => "conflict",
                    "qualification" => "not_eligible",
                    _ => "terms_changed",
                };
                assert_eq!(response["status"], expected);
                assert_eq!(ctx.summary(&f).await?, before);
                match condition {
                    "qualification" => {
                        ctx.db
                            .sql(&format!(
                                "update public.lecturer_topics set verified=true where user_id={} and topic_id={}",
                                q(&ctx.replacement),
                                q(&ctx.topic)
                            ))
                            .await?;
                    }
                    "calendar" => {
                        if let Some(ev) = event {
                            ctx.db
                                .sql(&format!(
                                    "delete from public.personal_events where id={}",
                                    q(&ev)
                                ))
                                .await?;
                        }
                    }
                    "availability" => {
                        if let Some(ev) = event {
                            ctx.db
                                .sql(&format!(
                                    "delete from public.lecturer_availability where id={}",
                                    q(&ev)
                                ))
                                .await?;
                        }
                    }
                    _ => {}
                }
            }
            println!(
                "PASS New conflicts, revoked qualifications, missing contracts and changed quotes revalidate without partial releases"
            );
            checks += 1;
        }

        // 8. Decline/withdraw are explicit and idempotent; source cancellation supersedes a pending request
        {
            for action in ["decline", "withdraw"] {
                let f = ctx.make(false).await?;
                let id = ctx
                    .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                    .await?;
                let who = if action == "decline" {
                    &ctx.replacement
                } else {
                    &ctx.teacher
                };
                let key = random_uuid();
                let expected_status = if action == "decline" {
                    "declined"
                } else {
                    "withdrawn"
                };
                let id_q = q(&id);
                let action_q = q(action);
                let key_q = q(&key);
                let args = [id_q.as_str(), action_q.as_str(), "null", key_q.as_str(), "false"];
                assert_eq!(
                    ctx.rpc(who, "respond_job_substitution", &args, "aal1")
                        .await?["status"],
                    expected_status
                );
                assert_eq!(
                    ctx.rpc(who, "respond_job_substitution", &args, "aal1")
                        .await?["status"],
                    expected_status
                );
                assert_eq!(
                    ctx.accept(&id, &ctx.replacement, None, true, None).await?["status"],
                    "unavailable"
                );
                assert_eq!(
                    ctx.db
                        .sql(&format!(
                            "select status from public.job_claims where id={}",
                            q(&f.claim)
                        ))
                        .await?,
                    "confirmed"
                );
            }
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            ctx.text_rpc(
                &ctx.teacher,
                "cancel_job_assignment",
                &[
                    &q(&f.claim),
                    &q("Fictional cancellation while offer pending"),
                    &q(&random_uuid()),
                ],
                "aal1",
            )
            .await?;
            let rep_offers = ctx.offers(&ctx.replacement, None, "aal1").await?;
            let superseded_offer = rep_offers
                .as_array()
                .and_then(|arr| arr.iter().find(|x| x["id"].as_str() == Some(&id)))
                .ok_or_else(|| QaError::new("expected offer"))?;
            assert_eq!(superseded_offer["status"], "superseded");
            assert_eq!(
                ctx.accept(&id, &ctx.replacement, None, true, None).await?["status"],
                "unavailable"
            );
            ctx.rpc(
                &ctx.replacement,
                "set_job_waitlist",
                &[&q(&f.job), "false"],
                "aal1",
            )
            .await?;
            println!(
                "PASS Decline/withdraw are explicit and idempotent; source cancellation supersedes a pending request"
            );
            checks += 1;
        }

        // 9. Replacement calendar edit versus acceptance serializes to one winner and never loses the original allocation on rejection
        {
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            let event_sql = format!(
                "insert into public.personal_events(user_id,title,starts_at,ends_at) values({},'PRIVATE concurrent event',{},{}+interval '1 hour')",
                q(&ctx.replacement),
                f.start,
                f.start
            );
            let (r0, r1) = tokio::join!(
                ctx.accept(&id, &ctx.replacement, None, true, None),
                ctx.db.actor(&ctx.replacement, &event_sql),
            );
            let accepted = r0.as_ref().is_ok_and(|v| v["status"] == "confirmed");
            if accepted {
                assert_err_matches(r1, "23P01");
            } else {
                let val = r0?;
                assert_eq!(val["status"], "conflict");
                r1?;
                assert_eq!(
                    ctx.db
                        .sql(&format!(
                            "select status from public.job_claims where id={}",
                            q(&f.claim)
                        ))
                        .await?,
                    "confirmed"
                );
            }
            println!(
                "PASS Replacement calendar edit versus acceptance serializes to one winner and never loses the original allocation on rejection"
            );
            checks += 1;
        }

        // 10. Original cancellation versus acceptance has one coherent terminal result
        {
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            let claim_q = q(&f.claim);
            let reason_q = q("Fictional concurrent source cancellation");
            let key_q = q(&random_uuid());
            let cancel_args = [claim_q.as_str(), reason_q.as_str(), key_q.as_str()];
            let (r0, r1) = tokio::join!(
                ctx.accept(&id, &ctx.replacement, None, true, None),
                ctx.text_rpc(&ctx.teacher, "cancel_job_assignment", &cancel_args, "aal1"),
            );
            let accepted = r0.as_ref().is_ok_and(|v| v["status"] == "confirmed");
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.job_claims where job_id={} and status='confirmed'",
                        q(&f.job)
                    ))
                    .await?,
                if accepted { "1" } else { "0" }
            );
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.assignment_sessions a join public.job_claims c on c.id=a.claim_id where c.job_id={} and a.released_at is null",
                        q(&f.job)
                    ))
                    .await?,
                if accepted { "5" } else { "0" }
            );
            if !accepted {
                r1?;
            }
            println!(
                "PASS Original cancellation versus acceptance has one coherent terminal result"
            );
            checks += 1;
        }

        // 11. Accepted revenue snapshots are retained and copied unchanged; a changed private pricing ledger blocks transfer
        {
            let f = ctx.make(true).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            let before = ctx
                .db
                .sql(&format!(
                    "select (to_jsonb(l)-array['claim_id','lecturer_id','accepted_at'])::text from private.claim_revenue_ledger l where claim_id={}",
                    q(&f.claim)
                ))
                .await?;
            let result = ctx.accept(&id, &ctx.replacement, None, true, None).await?;
            assert_eq!(result["status"], "confirmed");
            let new_claim_id = result["claim_id"]
                .as_str()
                .ok_or_else(|| QaError::new("claim_id missing"))?;
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select (to_jsonb(l)-array['claim_id','lecturer_id','accepted_at'])::text from private.claim_revenue_ledger l where claim_id={}",
                        q(new_claim_id)
                    ))
                    .await?,
                before
            );
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select (to_jsonb(l)-array['claim_id','lecturer_id','accepted_at'])::text from private.claim_revenue_ledger l where claim_id={}",
                        q(&f.claim)
                    ))
                    .await?,
                before
            );
            let changed = ctx.make(true).await?;
            let changed_id = ctx
                .propose(
                    &changed,
                    &ctx.replacement,
                    &ctx.teacher,
                    &random_uuid(),
                    "aal1",
                )
                .await?;
            let unchanged = ctx.summary(&changed).await?;
            ctx.db
                .sql(&format!(
                    "update private.job_commission_offers set gross_amount=gross_amount+1,gross_total_amount=gross_total_amount+1,platform_total_amount=platform_total_amount+1 where job_id={}",
                    q(&changed.job)
                ))
                .await?;
            assert_eq!(
                ctx.accept(&changed_id, &ctx.replacement, None, true, None)
                    .await?["status"],
                "financial_review"
            );
            assert_eq!(ctx.summary(&changed).await?, unchanged);
            println!(
                "PASS Accepted revenue snapshots are retained and copied unchanged; a changed private pricing ledger blocks transfer"
            );
            checks += 1;
        }

        // 12. Started work, existing invoices and even cancelled invoice history block handover
        {
            let started = ctx.make(false).await?;
            ctx.db
                .sql(&format!(
                    "update public.assignment_sessions set starts_at=starts_at-interval '30 years',ends_at=ends_at-interval '30 years' where claim_id={}",
                    q(&started.claim)
                ))
                .await?;
            assert_err_matches(
                ctx.propose(
                    &started,
                    &ctx.replacement,
                    &ctx.teacher,
                    &random_uuid(),
                    "aal1",
                )
                .await,
                "22023",
            );
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            let inv_version = ctx.prepare_invoice().await?;
            let invoice = ctx.submit_invoice(&f, &inv_version).await?;
            let before = ctx.summary(&f).await?;
            assert_eq!(
                ctx.accept(&id, &ctx.replacement, None, true, None).await?["status"],
                "unavailable"
            );
            ctx.db
                .sql(&format!(
                    "update public.invoice_items set active=false where invoice_id={};update public.invoices set status='cancelled' where id={}",
                    q(&invoice),
                    q(&invoice)
                ))
                .await?;
            assert_eq!(
                ctx.accept(&id, &ctx.replacement, None, true, None).await?["status"],
                "unavailable"
            );
            assert_eq!(ctx.summary(&f).await?, before);
            assert_err_matches(
                ctx.propose(&f, &ctx.peer, &ctx.teacher, &random_uuid(), "aal1")
                    .await,
                "22023",
            );
            println!(
                "PASS Started work, existing invoices and even cancelled invoice history block handover"
            );
            checks += 1;
        }

        // 13. Invoice creation versus handover shares the source lecturer lock and has one coherent winner
        {
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            let inv_version = ctx.prepare_invoice().await?;
            let (r0, r1) = tokio::join!(
                ctx.accept(&id, &ctx.replacement, None, true, None),
                ctx.submit_invoice(&f, &inv_version),
            );
            if r0.as_ref().is_ok_and(|v| v["status"] == "confirmed") {
                assert_err_matches(r1, "42501");
                assert_eq!(
                    ctx.db
                        .sql(&format!(
                            "select count(*) from public.invoice_items where claim_id={}",
                            q(&f.claim)
                        ))
                        .await?,
                    "0"
                );
            } else {
                r1?;
                let val = r0?;
                assert_eq!(val["status"], "unavailable");
                assert_eq!(
                    ctx.db
                        .sql(&format!(
                            "select status from public.job_claims where id={}",
                            q(&f.claim)
                        ))
                        .await?,
                    "confirmed"
                );
            }
            println!(
                "PASS Invoice creation versus handover shares the source lecturer lock and has one coherent winner"
            );
            checks += 1;
        }

        // 14. Recipient decline versus acceptance creates either the complete replacement or no replacement
        {
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            let id_q = q(&id);
            let decline_q = q("decline");
            let key_q = q(&random_uuid());
            let decline_args = [
                id_q.as_str(),
                decline_q.as_str(),
                "null",
                key_q.as_str(),
                "false",
            ];
            let (r0, r1) = tokio::join!(
                ctx.accept(&id, &ctx.replacement, None, true, None),
                ctx.rpc(
                    &ctx.replacement,
                    "respond_job_substitution",
                    &decline_args,
                    "aal1",
                ),
            );
            let v0 = r0?;
            let v1 = r1?;
            let accepted = v0["status"] == "confirmed";
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.job_claims where job_id={} and lecturer_id={} and status='confirmed'",
                        q(&f.job),
                        q(&ctx.replacement)
                    ))
                    .await?,
                if accepted { "1" } else { "0" }
            );
            assert_eq!(
                ctx.db
                    .sql(&format!(
                        "select count(*) from public.assignment_sessions where claim_id={} and released_at is null",
                        q(&f.claim)
                    ))
                    .await?,
                if accepted { "0" } else { "5" }
            );
            if !accepted {
                assert_eq!(v1["status"], "declined");
            }
            println!(
                "PASS Recipient decline versus acceptance creates either the complete replacement or no replacement"
            );
            checks += 1;
        }

        // 15. Anonymous, inactive and forged recipient access cannot read or accept substitution quotes
        {
            let f = ctx.make(false).await?;
            let id = ctx
                .propose(&f, &ctx.replacement, &ctx.teacher, &random_uuid(), "aal1")
                .await?;
            assert_err_matches(
                ctx.rpc(
                    &ctx.peer,
                    "respond_job_substitution",
                    &[
                        &q(&id),
                        &q("accept"),
                        &q("forged"),
                        &q(&random_uuid()),
                        "true",
                    ],
                    "aal1",
                )
                .await,
                "42501",
            );
            ctx.db
                .sql(&format!(
                    "update public.profiles set active=false where id={}",
                    q(&ctx.replacement)
                ))
                .await?;
            assert_err_matches(ctx.offers(&ctx.replacement, None, "aal1").await, "42501");
            assert_err_matches(
                ctx.accept(&id, &ctx.replacement, None, true, None).await,
                "42501",
            );
            assert_eq!(
                ctx.db
                    .sql("select has_function_privilege('anon','public.job_substitutions(uuid)','execute')")
                    .await?,
                "f"
            );
            println!(
                "PASS Anonymous, inactive and forged recipient access cannot read or accept substitution quotes"
            );
            checks += 1;
        }

        println!("{checks} assignment waitlist/substitution PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_assignment_handover failed");
}

//! Ported from `scripts/self-declared-expertise-db-tests.mjs`.
//! Real atomic allocations and handovers keep profile evidence advisory and agreements mandatory.

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::random_uuid;

async fn create_job(
    db: &TestDatabase,
    topic: &str,
    day: &mut i64,
    contract: bool,
    overlap: bool,
) -> Result<String, QaError> {
    let job = random_uuid();
    if !overlap {
        *day += 4;
    }
    let offset = if overlap { 4 } else { *day };
    db.sql(&format!(
        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract) values('{job}','Fictional declared expertise','Fictional company','online','published',100,100,'EUR','fixed_total','Original accepted terms',{contract});insert into public.job_sessions(job_id,starts_at,ends_at) values('{job}',timestamptz '2040-01-01 09:00Z'+interval '{offset} day',timestamptz '2040-01-01 10:00Z'+interval '{offset} day'),('{job}',timestamptz '2040-01-02 09:00Z'+interval '{offset} day',timestamptz '2040-01-02 10:00Z'+interval '{offset} day');insert into public.job_requirements(job_id,topic_id) values('{job}','{topic}')",
    ))
    .await?;
    Ok(job)
}

async fn claim_job(db: &TestDatabase, user: &str, job: &str) -> Result<Value, QaError> {
    db.actor_json(
        user,
        &format!("select public.claim_job('{job}','{}',1)", random_uuid()),
    )
    .await
}

#[tokio::test]
async fn db_self_declared_expertise() {
    if !qa::require_portal_test_mode("db_self_declared_expertise") {
        return;
    }

    with_default_test_database("declared_expertise", |db| async move {
        let teacher = random_uuid();
        let candidate = random_uuid();
        let unmatched = random_uuid();
        let expired = random_uuid();
        let topic = random_uuid();

        db.sql(&format!(
            "insert into auth.users(id) values('{teacher}'),('{candidate}'),('{unmatched}'),('{expired}');insert into public.user_roles(user_id,role) values('{teacher}','lecturer'),('{candidate}','lecturer'),('{unmatched}','lecturer'),('{expired}','lecturer');insert into public.topics(id,label_de,label_en,kind) values('{topic}','Fiktive Expertise','Fictional expertise','topic');",
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[teacher.as_str(), expired.as_str()], true).await?;
        takeover_lecturer_fixtures(&db, &[candidate.as_str()], false).await?;

        for user in [&teacher, &candidate] {
            db.actor(
                user,
                &format!(
                    "insert into public.lecturer_topics(user_id,topic_id) values('{user}','{topic}')"
                ),
            )
            .await?;
        }
        db.sql(&format!(
            "insert into public.lecturer_topics(user_id,topic_id,verified,valid_until) values('{expired}','{topic}',true,now()-interval '1 day')",
        ))
        .await?;

        let mut day = 0_i64;
        let job = create_job(&db, &topic, &mut day, false, false).await?;
        assert_eq!(
            claim_job(&db, &unmatched, &job).await?["status"],
            "prerequisite_missing"
        );

        let accepted = claim_job(&db, &teacher, &job).await?;
        assert_eq!(accepted["status"], "confirmed");
        let accepted_claim_id = accepted["claim_id"].as_str().expect("accepted claim_id");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id='{accepted_claim_id}' and released_at is null",
            ))
            .await?,
            "2"
        );
        assert_eq!(
            db.sql(&format!(
                "select verified from public.lecturer_topics where user_id='{teacher}'",
            ))
            .await?,
            "f"
        );
        assert_eq!(claim_job(&db, &candidate, &job).await?["status"], "filled");

        db.sql(&format!(
            "insert into public.contracts(user_id,status,effective_from,version) values('{unmatched}','active','2000-01-01Z',1)",
        ))
        .await?;
        let unmatched_job = create_job(&db, &topic, &mut day, false, false).await?;
        assert_eq!(
            claim_job(&db, &unmatched, &unmatched_job).await?["status"],
            "prerequisite_missing"
        );
        takeover_lecturer_fixtures(&db, &[unmatched.as_str()], false).await?;
        let unmatched_claim = claim_job(&db, &unmatched, &unmatched_job).await?;
        assert_eq!(unmatched_claim["status"], "confirmed");
        let unmatched_claim_id = unmatched_claim["claim_id"]
            .as_str()
            .expect("unmatched claim_id");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id='{unmatched_claim_id}' and released_at is null",
            ))
            .await?,
            "2"
        );

        let contract = create_job(&db, &topic, &mut day, true, false).await?;
        assert_eq!(
            claim_job(&db, &candidate, &contract).await?["status"],
            "prerequisite_missing"
        );
        db.sql(&format!(
            "insert into public.contracts(user_id,status,effective_from,version) values('{candidate}','active','2000-01-01Z',1)",
        ))
        .await?;

        let offer = db
            .actor(
                &teacher,
                &format!(
                    "select public.request_replacement('{accepted_claim_id}','Fictional handover','open','{{}}'::uuid[],false,'{}')",
                    random_uuid()
                ),
            )
            .await?;
        let taken = db
            .actor_json(
                &candidate,
                &format!(
                    "select public.claim_replacement('{offer}',1,1,'{}')",
                    random_uuid()
                ),
            )
            .await?;
        assert_eq!(taken["status"], "confirmed");
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where lecturer_id='{candidate}' and released_at is null",
            ))
            .await?,
            "2"
        );
        println!(
            "PASS self-declared expertise allocates every session and permits atomic marketplace handover without management verification"
        );

        let conflict = create_job(&db, &topic, &mut day, false, true).await?;
        assert_eq!(
            claim_job(&db, &candidate, &conflict).await?["status"],
            "conflict"
        );
        let legacy = create_job(&db, &topic, &mut day, false, false).await?;
        assert_eq!(
            claim_job(&db, &expired, &legacy).await?["status"],
            "confirmed"
        );

        let transfer_job = create_job(&db, &topic, &mut day, false, false).await?;
        let transfer_source = claim_job(&db, &teacher, &transfer_job).await?;
        assert_eq!(transfer_source["status"], "confirmed");
        let transfer_source_claim_id = transfer_source["claim_id"]
            .as_str()
            .expect("transfer source claim_id");

        db.sql(&format!(
            "delete from public.lecturer_topics where user_id='{candidate}' and topic_id='{topic}'",
        ))
        .await?;
        let proposal = db
            .actor(
                &teacher,
                &format!(
                    "select public.propose_job_substitution('{transfer_source_claim_id}','{candidate}','Fictional substitution','{}')",
                    random_uuid()
                ),
            )
            .await?;
        let proposals = db
            .actor_json(&candidate, "select public.job_substitutions()")
            .await?;
        let receipt = proposals
            .as_array()
            .expect("proposals array")
            .iter()
            .find(|x| x["id"].as_str() == Some(proposal.as_str()))
            .expect("matching substitution proposal");
        let quote_hash = receipt["quote_hash"]
            .as_str()
            .filter(|s| !s.is_empty())
            .expect("receipt.quote_hash");
        let transferred = db
            .actor_json(
                &candidate,
                &format!(
                    "select public.respond_job_substitution('{proposal}','accept','{quote_hash}','{}',true)",
                    random_uuid()
                ),
            )
            .await?;
        assert_eq!(transferred["status"], "confirmed");
        let transferred_claim_id = transferred["claim_id"]
            .as_str()
            .expect("transferred claim_id");
        assert_eq!(
            db.sql(&format!(
                "select count(*)\n             from public.assignment_sessions\n             where claim_id = '{transferred_claim_id}'\n               and released_at is null",
            ))
            .await?,
            "2"
        );
        println!(
            "PASS direct substitution proposal and atomic full-block acceptance work without a matching topic"
        );

        db.sql(&format!(
            "delete\n               from public.user_roles\n               where user_id = '{unmatched}'",
        ))
        .await?;
        let dead_job = create_job(&db, &topic, &mut day, false, false).await?;
        let err = claim_job(&db, &unmatched, &dead_job)
            .await
            .expect_err("expected active lecturer error");
        let lower = err.to_string().to_ascii_lowercase();
        assert!(
            lower.contains("active lecturer")
                || lower.contains("required")
                || lower.contains("inactive"),
            "expected /Active lecturer|required|inactive/i, got: {err}"
        );

        assert_eq!(
            db.sql(&format!(
                "select terms\n             from public.job_claims\n             where id = '{accepted_claim_id}'",
            ))
            .await?,
            "Original accepted terms"
        );
        println!(
            "PASS agreements, clean CVs, capacity, overlap, active role and immutable snapshots are enforced; topics and attestations remain advisory"
        );

        Ok(())
    })
    .await
    .expect("db_self_declared_expertise failed");
}

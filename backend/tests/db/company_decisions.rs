//! Ported from `scripts/company-decisions-db-tests.mjs`.
//! Verify company lecturer decisions and invoicing with scoped actor requests.

use std::time::Duration;

use serde_json::Value;

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, with_default_test_database, with_test_database,
};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{random_uuid, read_migration_text};

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

fn is_positive_int_str(value: &str) -> bool {
    !value.is_empty()
        && matches!(value.as_bytes()[0], b'1'..=b'9')
        && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_lower_uuid_36(value: &str) -> bool {
    value.len() == 36
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
}

async fn read_decisions(db: &TestDatabase, who: &str, job: &str) -> Result<Vec<Value>, QaError> {
    let raw = db
        .actor(
            who,
            &format!("select public.company_lecturer_decisions('{job}')"),
        )
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("company_lecturer_decisions", 200, &val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("company_lecturer_decisions: expected array"))
}

async fn read_invoice_reviews(db: &TestDatabase, manager: &str) -> Result<Vec<Value>, QaError> {
    let raw = db
        .actor_with_aal(manager, "aal1", "select public.company_invoice_reviews()")
        .await?;
    let val: Value = serde_json::from_str(&raw)?;
    rpc_response("company_invoice_reviews", 200, &val)?;
    val.as_array()
        .cloned()
        .ok_or_else(|| QaError::new("company_invoice_reviews: expected array"))
}

#[tokio::test]
async fn db_company_decision() {
    if !qa::require_portal_test_mode("db_company_decision") {
        return;
    }

    with_default_test_database("company_decision", |db| async move {
        let manager = random_uuid();
        let company = random_uuid();
        let other = random_uuid();
        let teacher = random_uuid();
        let teacher2 = random_uuid();
        let teacher3 = random_uuid();
        let teacher4 = random_uuid();
        let org = random_uuid();
        let foreign = random_uuid();
        let run = random_uuid();
        let template = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();
        let claim2 = random_uuid();

        // Seed a grandfathered two-lecturer assignment to test isolated rejection.
        // The test transaction restores both booking guards before any actor call.
        db.sql(&format!(
            "begin;
 set constraints all immediate;
 insert into auth.users(id, email)
               values ('{manager}', 'manager@example.invalid'),
                      ('{company}', 'company@example.invalid'),
                      ('{other}', 'other@example.invalid'),
                      ('{teacher}', 'teacher@example.invalid'),
                      ('{teacher2}', 'teacher2@example.invalid'),
                      ('{teacher3}', 'teacher3@example.invalid'),
                      ('{teacher4}', 'teacher4@example.invalid');
 insert into public.user_roles(user_id,role) values ('{manager}','admin'),('{company}','client'),('{other}','client'),('{teacher}','lecturer'),('{teacher2}','lecturer'),('{teacher3}','lecturer'),('{teacher4}','lecturer');
 insert into public.organisations(id,name) values ('{org}','Fictional firm'),('{foreign}','Other firm');
 insert into public.client_organisation_memberships(user_id,organisation_id) values ('{company}','{org}'),('{other}','{foreign}');
 insert into public.course_templates(id,title) values ('{template}','Fictional');
 insert into public.course_runs(id,template_id,organisation_id) values ('{run}','{template}','{org}');
 alter table public.jobs disable trigger keep_single_lecturer_capacity;
 insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,capacity,capacity_basis,amount,currency,rate_unit,total_amount,terms,claim_deadline) values ('{job}','{run}','Course','Fictional firm','online','filled',2,'per_position',100,'EUR','fixed_total',100,'Example terms',now()-interval '1 day');
 alter table public.jobs enable trigger keep_single_lecturer_capacity;
 insert into public.job_sessions(job_id,starts_at,ends_at) values ('{job}',now()+interval '10 days',now()+interval '10 days 1 hour');
 alter table public.job_claims disable trigger claim_capacity_guard;
 insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version,created_at) values ('{claim}','{job}','{teacher}',gen_random_uuid(),100,'EUR','fixed_total',100,'Example terms',1,now()-interval '73 hours'),('{claim2}','{job}','{teacher2}',gen_random_uuid(),100,'EUR','fixed_total',100,'Example terms',1,now());
 alter table public.job_claims enable trigger claim_capacity_guard;
 insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at) values ('{claim}','{teacher}',now()+interval '10 days',now()+interval '10 days 1 hour'),('{claim2}','{teacher2}',now()+interval '10 days',now()+interval '10 days 1 hour');
 commit;"
        ))
        .await?;

        assert_rejects(
            read_decisions(&db, &other, &job).await,
            "Organisation access required",
        );
        assert_rejects(
            read_decisions(&db, &manager, &job).await,
            "Organisation access required",
        );
        let initial = read_decisions(&db, &company, &job).await?;
        assert_eq!(initial.len(), 2);
        assert_eq!(
            initial
                .iter()
                .find(|x| x["claim_id"].as_str() == Some(claim2.as_str()))
                .map(|x| &x["status"]),
            Some(&Value::String("pending".to_owned()))
        );
        assert_eq!(
            initial
                .iter()
                .find(|x| x["claim_id"].as_str() == Some(claim.as_str()))
                .map(|x| &x["status"]),
            Some(&Value::String("auto_accepted".to_owned()))
        );

        db.sql(&format!(
            "update public.assignment_sessions set released_at=now() where claim_id='{claim}'"
        ))
        .await?;
        assert_eq!(
            read_decisions(&db, &company, &job)
                .await?
                .iter()
                .find(|x| x["claim_id"].as_str() == Some(claim.as_str()))
                .map(|x| &x["can_reject"]),
            Some(&Value::Null)
        );
        db.sql(&format!(
            "update public.assignment_sessions set released_at=null where claim_id='{claim}'"
        ))
        .await?;

        assert_rejects(
            db.actor(
                &other,
                &format!("select public.decide_company_lecturer('{claim}','rejected')"),
            )
            .await,
            "Organisation access required",
        );
        assert_rejects(
            db.actor(
                &company,
                &format!(
                    "select public.cancel_job_assignment('{claim}','Unauthorised direct cancellation','{}')",
                    random_uuid()
                ),
            )
            .await,
            "Assignment access denied",
        );
        db.actor(
            &company,
            &format!("select public.decide_company_lecturer('{claim}','accepted')"),
        )
        .await?;
        assert_eq!(
            read_decisions(&db, &company, &job)
                .await?
                .iter()
                .find(|x| x["claim_id"].as_str() == Some(claim.as_str()))
                .map(|x| &x["status"]),
            Some(&Value::String("accepted".to_owned()))
        );

        db.sql(
            "create function private.test_fail_cancel() returns trigger language plpgsql as $$begin raise exception 'forced transactional failure';end;$$; create trigger test_fail_cancel before update of status on public.job_claims for each row when (new.status='cancelled') execute function private.test_fail_cancel();",
        )
        .await?;
        assert_rejects(
            db.actor(
                &company,
                &format!("select public.decide_company_lecturer('{claim}','rejected')"),
            )
            .await,
            "forced transactional failure",
        );
        assert_eq!(
            db.sql(&format!(
                "select decision from private.company_lecturer_decisions where claim_id='{claim}'"
            ))
            .await?,
            "accepted"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id='{claim}'"
            ))
            .await?,
            "confirmed"
        );
        db.sql(
            "drop trigger test_fail_cancel on public.job_claims;drop function private.test_fail_cancel()",
        )
        .await?;

        db.actor(
            &company,
            &format!("select public.decide_company_lecturer('{claim}','rejected')"),
        )
        .await?;
        db.actor(
            &company,
            &format!("select public.decide_company_lecturer('{claim}','rejected')"),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id='{claim}'"
            ))
            .await?,
            "cancelled"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id='{claim}' and released_at is null"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!("select capacity from public.jobs where id='{job}'"))
                .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id='{claim2}'"
            ))
            .await?,
            "confirmed"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id='{claim2}' and released_at is null"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select total_amount from public.job_claims where id='{claim}'"
            ))
            .await?,
            "100.00"
        );

        db.sql(&format!(
            "update public.assignment_sessions set starts_at=now()-interval '1 hour',ends_at=now()+interval '1 hour' where claim_id='{claim2}'"
        ))
        .await?;
        assert_rejects(
            db.actor(
                &company,
                &format!("select public.decide_company_lecturer('{claim2}','rejected')"),
            )
            .await,
            "Started work",
        );
        db.sql(&format!(
            "update public.assignment_sessions set starts_at=now()+interval '10 days',ends_at=now()+interval '10 days 1 hour' where claim_id='{claim2}'"
        ))
        .await?;

        let accept_sql = format!("select public.decide_company_lecturer('{claim2}','accepted')");
        let reject_sql = format!("select public.decide_company_lecturer('{claim2}','rejected')");
        let (_accept_res, reject_res) = tokio::join!(
            db.actor(&company, &accept_sql),
            db.actor(&company, &reject_sql),
        );
        assert!(reject_res.is_ok(), "raced reject failed: {reject_res:?}");
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id='{claim2}'"
            ))
            .await?,
            "cancelled"
        );
        assert_eq!(
            db.sql(&format!(
                "select decision from private.company_lecturer_decisions where claim_id='{claim2}'"
            ))
            .await?,
            "rejected"
        );
        assert_eq!(
            db.sql(&format!(
                "select claim_deadline is null from public.jobs where id='{job}'"
            ))
            .await?,
            "t"
        );

        let version = db
            .actor(
                &teacher3,
                &format!(
                    "select item->>'terms_version' from jsonb_array_elements(public.job_offers()) item where item->>'id'='{job}'"
                ),
            )
            .await?;
        assert!(
            is_positive_int_str(&version),
            "expected positive int version, got {version}"
        );
        takeover_lecturer_fixtures(&db, &[&teacher3, &teacher4], true).await?;
        let replacement = db
            .actor_json(
                &teacher3,
                &format!(
                    "select public.claim_job('{job}','{}',{version})",
                    random_uuid()
                ),
            )
            .await?;
        assert_eq!(replacement["status"], "confirmed");
        let replacement_claim_id = replacement["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("replacement.claim_id missing"))?
            .to_owned();

        let document = random_uuid();
        let version_id = random_uuid();
        let invoice = random_uuid();
        let file_key = random_uuid();
        let hash1 = "1".repeat(64);
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{document}','{teacher3}','{teacher3}','personal','invoice','Fictional.pdf','application/pdf',100,'clean','{file_key}');
   insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('{version_id}','{document}','{teacher3}','{file_key}',1,'{teacher3}/{document}/{version_id}','Fictional.pdf','application/pdf',100,'{hash1}','clean');
   update public.documents set current_version_id='{version_id}' where id='{document}';
   insert into public.invoices(id,user_id,number,issued_on,due_on,currency,total_amount,document_version_id,client_id) values('{invoice}','{teacher3}','FICT-1',current_date,current_date,'EUR',100,'{version_id}',gen_random_uuid());
   insert into public.invoice_items(invoice_id,claim_id) values('{invoice}','{replacement_claim_id}');"
        ))
        .await?;
        let before_invoice = db
            .sql(&format!(
                "select to_jsonb(i)::text from public.invoices i where id='{invoice}'"
            ))
            .await?;
        db.actor(
            &company,
            &format!("select public.decide_company_lecturer('{replacement_claim_id}','rejected')"),
        )
        .await?;
        db.actor(
            &company,
            &format!("select public.decide_company_lecturer('{replacement_claim_id}','rejected')"),
        )
        .await?;
        assert_eq!(
            read_decisions(&db, &company, &job)
                .await?
                .iter()
                .find(|x| x["claim_id"].as_str() == Some(replacement_claim_id.as_str()))
                .map(|x| &x["status"]),
            Some(&Value::String("review_required".to_owned()))
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id='{replacement_claim_id}'"
            ))
            .await?,
            "confirmed"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id='{replacement_claim_id}' and released_at is null"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select to_jsonb(i)::text from public.invoices i where id='{invoice}'"
            ))
            .await?,
            before_invoice
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where resource_id='{replacement_claim_id}' and action='company.lecturer_rejection_finance_review'"
            ))
            .await?,
            "1"
        );
        assert_rejects(
            db.actor(
                &company,
                &format!(
                    "select public.decide_company_lecturer('{replacement_claim_id}','accepted')"
                ),
            )
            .await,
            "Finance review is pending",
        );
        assert_rejects(
            db.actor(&company, "select public.company_invoice_reviews()")
                .await,
            "Finance management",
        );

        let account_snapshot = db
            .sql_json(&format!(
                "select private.deletion_snapshot('account','{company}')"
            ))
            .await?;
        let assignment_snapshot = db
            .sql_json(&format!(
                "select private.deletion_snapshot('assignment','{replacement_claim_id}')"
            ))
            .await?;
        assert!(
            account_snapshot["blockers"]
                .as_array()
                .is_some_and(|b| b.iter().any(|x| x["kind"] == "private.company_lecturer_decisions"))
        );
        assert!(
            assignment_snapshot["blockers"]
                .as_array()
                .is_some_and(|b| b.iter().any(|x| x["kind"] == "private.company_lecturer_decisions"))
        );

        let queue = read_invoice_reviews(&db, &manager).await?;
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0]["claim_id"], replacement_claim_id);
        assert_eq!(queue[0]["invoices"][0]["number"], "FICT-1");
        println!(
            "Invoiced rejection remains pending in the password-only finance list; invoice, allocation and claim preserved, audit is idempotent."
        );

        // The pending financial review keeps the original position occupied.
        // The invoice/refusal race needs its own future single-lecturer assignment.
        let race_run = random_uuid();
        let race_job = random_uuid();
        db.sql(&format!(
            "
      insert into public.course_runs(id,template_id,organisation_id)
      values ('{race_run}','{template}','{org}');
      insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values ('{race_job}','{race_run}','Concurrent invoice course','Fictional firm','online','published',100,'EUR','fixed_total',100,'Example terms');
      insert into public.job_sessions(job_id,starts_at,ends_at)
      values ('{race_job}',now()+interval '30 days',now()+interval '30 days 1 hour');
    "
        ))
        .await?;
        let token4 = db
            .actor(
                &teacher4,
                &format!(
                    "select item->>'terms_version' from jsonb_array_elements(public.job_offers()) item where item->>'id'='{race_job}'"
                ),
            )
            .await?;
        assert!(
            is_positive_int_str(&token4),
            "expected positive int token4, got {token4}"
        );
        let race_claim = db
            .actor_json(
                &teacher4,
                &format!(
                    "select public.claim_job('{race_job}','{}',{token4})",
                    random_uuid()
                ),
            )
            .await?;
        assert_eq!(race_claim["status"], "confirmed");
        let race_claim_id = race_claim["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("race_claim.claim_id missing"))?
            .to_owned();

        let race_document = random_uuid();
        let race_version = random_uuid();
        let race_key = random_uuid();
        let hash2 = "2".repeat(64);
        db.sql(&format!(
            "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values('{race_document}','{teacher4}','{teacher4}','personal','invoice','Fictional.pdf','application/pdf',100,'clean','{race_key}');
   insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values('{race_version}','{race_document}','{teacher4}','{race_key}',1,'{teacher4}/{race_document}/{race_version}','Fictional.pdf','application/pdf',100,'{hash2}','clean');
   update public.documents set current_version_id='{race_version}' where id='{race_document}';
   update public.job_sessions set starts_at=now()-interval '2 hours',ends_at=now()-interval '1 hour'
     where job_id='{race_job}';
   update public.assignment_sessions set starts_at=now()-interval '2 hours',ends_at=now()-interval '1 hour'
     where claim_id='{race_claim_id}';"
        ))
        .await?;

        // Hold the same actor lock the company decision uses before its claim row lock.
        // The invoice must wait there and cannot hold that row first.
        let deciding_db = db.clone();
        let deciding_company = company.clone();
        let deciding_claim = race_claim_id.clone();
        let deciding_teacher4 = teacher4.clone();
        let deciding = tokio::spawn(async move {
            deciding_db
                .actor(
                    &deciding_company,
                    &format!(
                        "
        select pg_advisory_xact_lock(hashtextextended('{deciding_teacher4}',0));
        select pg_sleep(0.7);
        select public.decide_company_lecturer('{deciding_claim}','rejected');
    "
                    ),
                )
                .await
        });
        let mut paused = false;
        for _n in 0..30 {
            paused = db
                .sql(
                    "select exists(select 1 from pg_stat_activity where datname=current_database()
                and pid<>pg_backend_pid() and wait_event='PgSleep')",
                )
                .await?
                == "t";
            if paused {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(paused);
        let submit_sql = format!(
            "select public.submit_invoice('FICT-RACE',array['{race_claim_id}'::uuid],
          '{race_version}',current_date,current_date+7,'{}')",
            random_uuid()
        );
        let submitted = db.actor(&teacher4, &submit_sql);
        let (deciding_res, submitted_res) = tokio::join!(deciding, submitted);
        let deciding_outcome = deciding_res
            .map_err(|e| QaError::new(format!("deciding task panicked: {e}")))?;
        assert_rejects(deciding_outcome, "Started work cannot be released");
        let race_invoice = submitted_res?;
        assert!(
            is_lower_uuid_36(&race_invoice),
            "expected UUID race_invoice, got {race_invoice}"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id='{race_claim_id}'"
            ))
            .await?,
            "confirmed"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from private.company_lecturer_decisions where claim_id='{race_claim_id}'"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.invoice_items where claim_id='{race_claim_id}' and invoice_id='{race_invoice}'"
            ))
            .await?,
            "1"
        );
        println!(
            "Concurrent company refusal cannot release an ended block while its eligible invoice commits."
        );

        // The company request can only be completed after explicit invoice review.
        assert_rejects(
            db.actor(
                &company,
                &format!(
                    "select public.resolve_company_invoice_rejection('{replacement_claim_id}','Review documented')"
                ),
            )
            .await,
            "Finance management",
        );
        assert_rejects(
            db.actor_with_aal(
                &manager,
                "aal1",
                &format!(
                    "select public.resolve_company_invoice_rejection('{replacement_claim_id}','Review documented')"
                ),
            )
            .await,
            "Reject or cancel every invoice",
        );
        db.actor_with_aal(
            &manager,
            "aal1",
            &format!(
                "select public.review_invoice('{invoice}','rejected','Fictional correction reviewed')"
            ),
        )
        .await?;

        let historical_payment = random_uuid();
        db.sql(&format!(
            "insert into public.payment_records(id,invoice_id,amount,currency,paid_at,recorded_by,client_id) values('{historical_payment}','{invoice}',10,'EUR',now(),'{manager}',gen_random_uuid())"
        ))
        .await?;
        assert_rejects(
            db.actor_with_aal(
                &manager,
                "aal1",
                &format!(
                    "select public.resolve_company_invoice_rejection('{replacement_claim_id}','Review documented')"
                ),
            )
            .await,
            "resolve active payments first",
        );
        db.sql(&format!(
            "update public.payment_records set voided_at=now(),voided_by='{manager}',void_reason='Fictional correction' where id='{historical_payment}'"
        ))
        .await?;
        let rejected_invoice = db
            .sql(&format!(
                "select to_jsonb(i)::text from public.invoices i where id='{invoice}'"
            ))
            .await?;
        assert_rejects(
            db.actor_with_aal(
                &manager,
                "aal1",
                &format!(
                    "select public.resolve_company_invoice_rejection('{replacement_claim_id}','short')"
                ),
            )
            .await,
            "Review note required",
        );
        db.sql(&format!(
            "update public.jobs set status='archived' where id='{job}'"
        ))
        .await?;
        db.actor_with_aal(
            &manager,
            "aal1",
            &format!(
                "select public.resolve_company_invoice_rejection('{replacement_claim_id}','Correction verified with lecturer')"
            ),
        )
        .await?;
        db.actor_with_aal(
            &manager,
            "aal1",
            &format!(
                "select public.resolve_company_invoice_rejection('{replacement_claim_id}','Correction verified with lecturer')"
            ),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id='{replacement_claim_id}'"
            ))
            .await?,
            "cancelled"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.assignment_sessions where claim_id='{replacement_claim_id}' and released_at is null"
            ))
            .await?,
            "0"
        );
        assert_eq!(
            db.sql(&format!(
                "select to_jsonb(i)::text from public.invoices i where id='{invoice}'"
            ))
            .await?,
            rejected_invoice
        );
        assert_rejects(
            db.actor_with_aal(
                &manager,
                "aal1",
                &format!(
                    "select public.review_invoice('{invoice}','approved','must not reactivate')"
                ),
            )
            .await,
            "Only confirmed assignments",
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.audit_events where resource_id='{replacement_claim_id}' and action='company.rejection_finance_resolved'"
            ))
            .await?,
            "1"
        );
        let reviews_after = db
            .actor_json(&manager, "select public.company_invoice_reviews()")
            .await?;
        assert!(
            !reviews_after
                .as_array()
                .is_some_and(|arr| arr.iter().any(|x| x["claim_id"] == replacement_claim_id))
        );
        println!(
            "Financial review resolves only after explicit invoice correction; history retained, retries idempotent and reactivation denied."
        );

        assert_eq!(
            db.sql(&format!("select status from public.jobs where id='{job}'"))
                .await?,
            "archived"
        );
        for status in ["draft", "archived"] {
            let inactive_job = random_uuid();
            let inactive_claim = random_uuid();
            db.sql(&format!(
                "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,capacity,capacity_basis,amount,currency,rate_unit,total_amount,terms) values('{inactive_job}','{run}','Inactive fictional offer','Fictional firm','online','{status}',1,'per_position',100,'EUR','fixed_total',100,'Example terms');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version) values('{inactive_claim}','{inactive_job}','{teacher}',gen_random_uuid(),100,'EUR','fixed_total',100,'Example terms',1);
      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at) values('{inactive_claim}','{teacher}',now()+interval '20 days',now()+interval '20 days 1 hour');"
            ))
            .await?;
            db.actor(
                &company,
                &format!("select public.decide_company_lecturer('{inactive_claim}','rejected')"),
            )
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select status from public.job_claims where id='{inactive_claim}'"
                ))
                .await?,
                "cancelled"
            );
            assert_eq!(
                db.sql(&format!(
                    "select status from public.jobs where id='{inactive_job}'"
                ))
                .await?,
                status
            );
        }

        let live_sibling = random_uuid();
        let live_claim = random_uuid();
        db.sql(&format!(
            "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)
      values ('{live_sibling}','{run}','Assigned sibling','Fictional firm','online','filled',100,'EUR','fixed_total',100,'Example terms');
      insert into public.job_sessions(job_id,starts_at,ends_at)
      values ('{live_sibling}',now()+interval '45 days',now()+interval '45 days 1 hour');
      insert into public.job_claims(id,job_id,lecturer_id,idempotency_key,amount,currency,rate_unit,total_amount,terms,terms_version)
      values ('{live_claim}','{live_sibling}','{teacher}',gen_random_uuid(),100,'EUR','fixed_total',100,'Example terms',1);
      insert into public.assignment_sessions(claim_id,lecturer_id,starts_at,ends_at)
      select '{live_claim}','{teacher}',starts_at,ends_at from public.job_sessions where job_id='{live_sibling}';"
        ))
        .await?;
        db.actor(
            &manager,
            &format!(
                "select public.cancel_job_assignment('{live_claim}','Fictional future cancellation','{}')",
                random_uuid()
            ),
        )
        .await?;
        assert_eq!(
            db.sql(&format!(
                "select status from public.job_claims where id='{live_claim}'"
            ))
            .await?,
            "cancelled"
        );
        assert_eq!(
            db.sql(&format!(
                "select status from public.jobs where id='{live_sibling}'"
            ))
            .await?,
            "published"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) from public.jobs where course_run_id='{run}' and status='draft'"
            ))
            .await?,
            "1"
        );
        assert_eq!(
            db.sql(&format!(
                "select count(*) > 0 from public.notifications where resource_id='{live_sibling}' and kind='job_reopened'"
            ))
            .await?,
            "t"
        );

        println!("Assignment release reopens an eligible offer without replacing its sibling draft.");
        println!("Company releases future draft and archived assignments without publishing the offer.");
        println!(
            "Company decision: organisation isolation, effective timeout, explicit acceptance/rejection, idempotency, retained colleague, immutable amount start boundary and concurrent accept/reject pass."
        );
        Ok(())
    })
    .await
    .expect("db_company_decision failed");
}

#[tokio::test]
async fn db_company_fingerprint() {
    if !qa::require_portal_test_mode("db_company_fingerprint") {
        return;
    }

    with_test_database(
        "company_fingerprint",
        TestDatabaseOptions::migrations_through("20261117120000"),
        |db| async move {
            db.sql(
                "do $do$ declare f text; begin select pg_get_functiondef('private.cancel_job_assignment_before_chat_origins(uuid,text,uuid)'::regprocedure) into f; execute replace(f, 'Assignment access denied', 'changed cancellation implementation'); end; $do$;",
            )
            .await?;
            let migration =
                read_migration_text("20261117130000_company_lecturer_decisions.sql")?;
            assert_rejects(
                db.sql(migration).await,
                "Unexpected assignment cancellation implementation",
            );
            assert_eq!(
                db.sql("select to_regclass('private.company_lecturer_decisions') is null")
                    .await?,
                "t"
            );
            println!(
                "Cancellation helper fingerprint fails closed on unexpected implementation; migration rolled back."
            );
            Ok(())
        },
    )
    .await
    .expect("db_company_fingerprint failed");
}

use std::sync::Arc;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::db::{TestDatabase, q};
use crate::qa::util::{QaError, random_uuid};

const DENIED: &str = "42501";
const SCANNER: &str = "Luminovia file format validation v1";

fn assert_err_matches<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str) {
    let err = res.expect_err(&format!("expected error matching {pattern}"));
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

fn sql_arg(item: &Value) -> String {
    match item {
        Value::Null => "null".to_owned(),
        Value::String(s) => q(s),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => q(&other.to_string()),
    }
}

fn call_sql(name: &str, args: &[Value]) -> String {
    let rendered = args.iter().map(sql_arg).collect::<Vec<_>>().join(",");
    format!("select to_jsonb(public.{name}({rendered}))")
}

fn navigation_flags(detail: &Value) -> Value {
    if detail.is_null() {
        return Value::Null;
    }
    json!({
        "required": detail["required"],
        "published": detail["published"],
        "open": detail["open"],
        "can_grade": detail["can_grade"],
        "has_rows": detail["rows"].as_array().is_some_and(|r| !r.is_empty()),
    })
}

fn reviewed_grade(participant_id: &str, expected_score: Option<i64>, score: Value) -> Value {
    json!({
        "participant_id": participant_id,
        "expected_score": expected_score,
        "score": score,
    })
}

fn find_row<'a>(exam: &'a Value, participant_id: &str) -> Option<&'a Value> {
    exam["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["participant_id"] == participant_id))
}

#[derive(Clone)]
struct SubmissionsCtx {
    db: Arc<TestDatabase>,
    run: String,
    digest: String,
}

impl SubmissionsCtx {
    async fn rpc(&self, who: &str, name: &str, args: &[Value]) -> Result<Value, QaError> {
        let raw = self.db.actor(who, &call_sql(name, args)).await?;
        Ok(serde_json::from_str(&raw)?)
    }

    async fn list(&self, who: &str, run_id: &str, after: Value) -> Result<Value, QaError> {
        self.rpc(who, "course_submissions", &[json!(run_id), after])
            .await
    }

    async fn access(
        &self,
        who: &str,
        version: &Value,
        run_id: &str,
        audit: bool,
    ) -> Result<Value, QaError> {
        self.rpc(
            who,
            "course_submission_access",
            &[json!(run_id), version.clone(), json!(audit)],
        )
        .await
    }

    async fn reserve(
        &self,
        who: &str,
        key: &str,
        sha: &str,
        run_id: &str,
    ) -> Result<Value, QaError> {
        self.rpc(
            who,
            "reserve_course_submission",
            &[
                json!(run_id),
                json!("lab.txt"),
                json!("text/plain"),
                json!(12),
                json!(key),
                json!(sha),
            ],
        )
        .await
    }

    async fn enable(&self, who: &str, enabled: bool) -> Result<Value, QaError> {
        self.rpc(
            who,
            "set_course_submissions",
            &[json!(self.run), json!(enabled)],
        )
        .await
    }

    fn scan_query(
        &self,
        draft: &Value,
        action: &str,
        lease: Value,
        sha: Value,
        scanner: Value,
    ) -> String {
        call_sql(
            "course_submission_scan",
            &[
                draft["document_id"].clone(),
                draft["version_id"].clone(),
                json!(action),
                lease,
                sha,
                scanner,
            ],
        )
    }

    async fn scan(
        &self,
        draft: &Value,
        action: &str,
        lease: Value,
        sha: Value,
        scanner: Value,
    ) -> Result<Value, QaError> {
        let query = self.scan_query(draft, action, lease, sha, scanner);
        let raw = self
            .db
            .sql(&format!(
                "begin;set local role service_role;{query};commit;"
            ))
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    async fn withdraw(&self, who: &str, draft: &Value) -> Result<Value, QaError> {
        self.rpc(
            who,
            "withdraw_course_submission",
            &[json!(self.run), draft["version_id"].clone()],
        )
        .await
    }

    async fn schedule(
        &self,
        who: &str,
        visible: &str,
        start: &str,
        end: &str,
        version: i64,
    ) -> Result<Value, QaError> {
        let raw = self
            .db
            .actor(
                who,
                &format!(
                    "\n        select to_jsonb(public.save_course_exam_schedule({},'Timed exam',\n          now()+interval {},now()+interval {},now()+interval {},60,{version}))\n    ",
                    q(&self.run),
                    q(visible),
                    q(start),
                    q(end),
                ),
            )
            .await?;
        Ok(serde_json::from_str(&raw)?)
    }

    async fn state(&self, who: &str, run_id: &str) -> Result<Value, QaError> {
        let raw = self
            .db
            .actor(who, &call_sql("course_exam_state", &[json!(run_id)]))
            .await?;
        if raw.is_empty() {
            Ok(Value::Null)
        } else {
            Ok(serde_json::from_str(&raw)?)
        }
    }

    async fn navigation(
        &self,
        who: &str,
        run_id: &str,
        projection: &str,
    ) -> Result<Value, QaError> {
        let raw = self
            .db
            .actor(
                who,
                &format!(
                    "\n      set local request.method='GET';set local request.path='/rpc/course_exam_state';\n      select public.require_portal_access();\n      select public.course_exam_state({},{});\n    ",
                    q(run_id),
                    q(projection),
                ),
            )
            .await?;
        if raw.is_empty() {
            Ok(Value::Null)
        } else {
            Ok(serde_json::from_str(&raw)?)
        }
    }

    async fn exam_reserve(&self, who: &str) -> Result<Value, QaError> {
        self.rpc(
            who,
            "reserve_course_exam_submission",
            &[
                json!(self.run),
                json!("filled.txt"),
                json!("text/plain"),
                json!(12),
                json!(random_uuid()),
                json!(self.digest),
            ],
        )
        .await
    }

    async fn paper_access(&self, who: &str, paper_share: &Value) -> Result<Value, QaError> {
        self.rpc(
            who,
            "course_document_access",
            &[json!("exam"), paper_share.clone()],
        )
        .await
    }

    async fn submit(&self, who: &str, exam: &Value) -> Result<Value, QaError> {
        self.rpc(
            who,
            "submit_course_exam",
            &[json!(self.run), exam["version_id"].clone()],
        )
        .await
    }

    async fn grades(
        &self,
        who: &str,
        scores: Value,
        version: i64,
        publish: bool,
    ) -> Result<Value, QaError> {
        let scores_json = serde_json::to_string(&scores)?;
        self.rpc(
            who,
            "save_course_exam_grades",
            &[
                json!(self.run),
                json!(scores_json),
                json!(version),
                json!(publish),
            ],
        )
        .await
    }

    async fn import_grades(
        &self,
        who: &str,
        rows: Value,
        version: i64,
        course: &str,
    ) -> Result<Value, QaError> {
        let rows_json = serde_json::to_string(&rows)?;
        self.rpc(
            who,
            "import_course_exam_grades",
            &[json!(course), json!(version), json!(rows_json)],
        )
        .await
    }

    async fn set_time(
        &self,
        who: &str,
        user: &str,
        minutes: i64,
        revision: i64,
    ) -> Result<Value, QaError> {
        self.rpc(
            who,
            "set_course_exam_extra_time",
            &[
                json!(self.run),
                json!(user),
                json!(minutes),
                json!(revision),
            ],
        )
        .await
    }

    async fn results(
        &self,
        who: &str,
        participant: Option<&str>,
        organisation: Option<&str>,
        course: Option<Option<&str>>,
    ) -> Result<Value, QaError> {
        let mut args = vec![
            participant.map_or(Value::Null, |p| json!(p)),
            organisation.map_or(Value::Null, |o| json!(o)),
        ];
        if let Some(c) = course {
            args.push(c.map_or(Value::Null, |id| json!(id)));
        }
        self.rpc(who, "published_course_exam_results", &args).await
    }
}

/// Ported from `scripts/course-submissions-db-tests.mjs`.
/// Exercises migrations, caller grants, version locks, file-validation state transitions,
/// and timed course exams.
#[tokio::test]
async fn db_course_submissions() {
    if !qa::require_portal_test_mode("db_course_submissions") {
        return;
    }

    qa::db::with_default_test_database("course_submissions_test", |db| async move {
        let digest = "a".repeat(64);
        let admin = random_uuid();
        let teacher = random_uuid();
        let client = random_uuid();
        let unrelated = random_uuid();
        let learner = random_uuid();
        let peer = random_uuid();
        let company = random_uuid();
        let other_company = random_uuid();
        let template = random_uuid();
        let run = random_uuid();
        let other_run = random_uuid();
        let job = random_uuid();
        let claim = random_uuid();

        let users_sql = [&admin, &teacher, &client, &unrelated, &learner, &peer]
            .iter()
            .map(|id| format!("({},{})", q(id), q(&format!("{id}@example.invalid"))))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "
        insert into auth.users(id, email) values
          {users_sql};
        update auth.users set email_confirmed_at=now() where id in ({learner_q},{peer_q});
        insert into public.user_roles(user_id, role) values
          ({admin_q},'admin'),({teacher_q},'lecturer'),({client_q},'client'),
          ({unrelated_q},'client'),({learner_q},'participant'),({peer_q},'participant');
        insert into public.organisations(id, name) values
          ({company_q},'Fictional submissions school'),({other_company_q},'Fictional other school');
        insert into public.client_organisation_memberships(user_id, organisation_id)
          values ({client_q},{company_q}),({unrelated_q},{other_company_q});
        insert into public.course_templates(id, title) values ({template_q},'Fictional learning lab');
        insert into public.course_runs(id, template_id, organisation_id)
          values ({run_q},{template_q},{company_q}),({other_run_q},{template_q},{other_company_q});
        insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)
          values ({job_q},{run_q},'Fictional lab teacher','Fictional school','online','filled',100,'EUR','fixed_total',100,'Fictional terms');
        insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, amount, currency, rate_unit, total_amount, terms, terms_version)
          values ({claim_q},{job_q},{teacher_q},{claim_key_q},100,'EUR','fixed_total',100,'Fictional terms',1);
        insert into public.course_enrolments(course_run_id, user_id, status, enrolled_by)
          values ({run_q},{learner_q},'enrolled',{admin_q}),({run_q},{peer_q},'enrolled',{admin_q});
    ",
            admin_q = q(&admin),
            teacher_q = q(&teacher),
            client_q = q(&client),
            unrelated_q = q(&unrelated),
            learner_q = q(&learner),
            peer_q = q(&peer),
            company_q = q(&company),
            other_company_q = q(&other_company),
            template_q = q(&template),
            run_q = q(&run),
            other_run_q = q(&other_run),
            job_q = q(&job),
            claim_q = q(&claim),
            claim_key_q = q(&random_uuid()),
        ))
        .await?;

        for (participant, organisation) in [
            (&learner, &company),
            (&peer, &company),
            (&learner, &other_company),
        ] {
            let link = random_uuid();
            db.sql(&format!(
                "
            insert into private.company_participant_link_requests(id, organisation_id, requested_by, request_id, luminovia_user_id, target_user_id, status, expires_at)
              values ({link_q},{org_q},{admin_q},{req_q},
                (select luminovia_user_id from public.profiles where id={part_q}),{part_q},'accepted',now()+interval '1 day');
            insert into private.company_participant_memberships(organisation_id,user_id,status,link_request_id,invited_by,joined_at,version)
              values ({org_q},{part_q},'active',{link_q},{admin_q},now(),1);
        ",
                link_q = q(&link),
                org_q = q(organisation),
                admin_q = q(&admin),
                req_q = q(&random_uuid()),
                part_q = q(participant),
            ))
            .await?;
        }

        let ctx = SubmissionsCtx {
            db: db.clone(),
            run: run.clone(),
            digest: digest.clone(),
        };

        assert_err_matches(ctx.list(&learner, &run, Value::Null).await, DENIED);
        ctx.rpc(
            &admin,
            "set_company_premium",
            &[json!(company), json!(true), json!(0), json!(random_uuid())],
        )
        .await?;
        ctx.rpc(
            &admin,
            "set_company_premium",
            &[
                json!(other_company),
                json!(true),
                json!(0),
                json!(random_uuid()),
            ],
        )
        .await?;
        assert_eq!(
            ctx.list(&learner, &run, Value::Null).await?,
            json!({"enabled":false, "can_manage":false, "can_upload":false, "next":null, "entries":[]})
        );
        assert_err_matches(
            ctx.reserve(&learner, &random_uuid(), &digest, &run).await,
            DENIED,
        );
        assert_err_matches(ctx.enable(&learner, true).await, DENIED);
        assert_err_matches(ctx.enable(&teacher, true).await, DENIED);
        assert_err_matches(ctx.enable(&unrelated, true).await, DENIED);
        assert_eq!(ctx.enable(&client, true).await?, json!(true));
        assert_eq!(
            ctx.list(&learner, &run, Value::Null).await?["can_upload"],
            true
        );
        assert_eq!(
            ctx.list(&teacher, &run, Value::Null).await?["can_upload"],
            false
        );
        assert_err_matches(
            ctx.reserve(&teacher, &random_uuid(), &digest, &run).await,
            DENIED,
        );
        assert_err_matches(
            ctx.reserve(&client, &random_uuid(), &digest, &run).await,
            DENIED,
        );
        assert_err_matches(
            ctx.reserve(&learner, &random_uuid(), &digest, &other_run)
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.rpc(
                &admin,
                "reserve_document",
                &[
                    json!("lab.txt"),
                    json!("text/plain"),
                    json!(12),
                    json!("personal"),
                    json!("participant_submission"),
                    Value::Null,
                    Value::Null,
                    json!(random_uuid()),
                    Value::Null,
                    Value::Null,
                ],
            )
            .await,
            DENIED,
        );
        println!(
            "PASS default-OFF course switch, active Premium, company boundary and learner-only uploads"
        );

        // A second ordinary role must not remove a current enrolled participant's rights
        // or confer instructor review on an unassigned account.
        ctx.db
            .sql(&format!(
                "insert into public.user_roles(user_id,role) values ({},'lecturer')",
                q(&learner)
            ))
            .await?;
        assert_eq!(
            ctx.list(&learner, &run, Value::Null).await?["can_upload"],
            true
        );
        let key = random_uuid();
        let draft = ctx.reserve(&learner, &key, &digest, &run).await?;
        assert_eq!(ctx.reserve(&learner, &key, &digest, &run).await?, draft);
        assert_err_matches(
            ctx.reserve(&learner, &key, &"b".repeat(64), &run).await,
            "PT409",
        );
        assert_eq!(
            ctx.list(&learner, &run, Value::Null).await?["entries"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        assert_err_matches(
            ctx.access(&learner, &draft["version_id"], &run, false)
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.db
                .actor(
                    &learner,
                    &ctx.scan_query(
                        &draft,
                        "begin",
                        Value::Null,
                        json!(digest),
                        Value::Null,
                    ),
                )
                .await,
            DENIED,
        );
        let lease = ctx
            .scan(&draft, "begin", Value::Null, json!(digest), Value::Null)
            .await?;
        assert_err_matches(
            ctx.scan(
                &draft,
                "clean",
                json!(random_uuid()),
                json!(digest),
                json!(SCANNER),
            )
            .await,
            DENIED,
        );
        assert_err_matches(
            ctx.scan(
                &draft,
                "clean",
                lease.clone(),
                json!("b".repeat(64)),
                json!(SCANNER),
            )
            .await,
            DENIED,
        );
        assert_eq!(
            ctx.scan(
                &draft,
                "clean",
                lease.clone(),
                json!(digest),
                json!(SCANNER),
            )
            .await?,
            lease
        );
        assert_eq!(
            ctx.scan(&draft, "end", lease.clone(), Value::Null, Value::Null)
                .await?,
            lease
        );
        let learner_rows: Vec<Value> = ctx
            .list(&learner, &run, Value::Null)
            .await?["entries"]
            .as_array()
            .expect("entries array")
            .iter()
            .map(|row| json!([row["version_id"], row["can_withdraw"], row["participant"]]))
            .collect();
        assert_eq!(
            learner_rows,
            vec![json!([draft["version_id"], true, null])]
        );
        assert_eq!(
            ctx.list(&teacher, &run, Value::Null).await?["entries"][0]["version_id"],
            draft["version_id"]
        );
        assert_eq!(
            ctx.list(&client, &run, Value::Null).await?["entries"][0]["version_id"],
            draft["version_id"]
        );
        assert_eq!(
            ctx.list(&admin, &run, Value::Null).await?["entries"][0]["version_id"],
            draft["version_id"]
        );
        assert_eq!(
            ctx.list(&peer, &run, Value::Null).await?["entries"]
                .as_array()
                .map(Vec::len),
            Some(0)
        );
        assert_err_matches(ctx.list(&unrelated, &run, Value::Null).await, DENIED);
        assert_err_matches(
            ctx.access(&peer, &draft["version_id"], &run, false).await,
            DENIED,
        );
        assert_err_matches(
            ctx.access(&client, &draft["version_id"], &other_run, false)
                .await,
            DENIED,
        );
        assert_err_matches(ctx.withdraw(&peer, &draft).await, DENIED);
        assert_err_matches(ctx.withdraw(&teacher, &draft).await, DENIED);
        let bytes = ctx.access(&teacher, &draft["version_id"], &run, true).await?;
        assert!(bytes.get("object_path").is_none());
        assert_eq!(bytes["version_id"], draft["version_id"]);
        assert_eq!(
            ctx.db
                .sql("select 'course_submissions.review_accessed'=any(private.admin_audit_actions())")
                .await?,
            "t"
        );
        assert_eq!(bytes["sha256"], digest);
        let draft_ver_str = draft["version_id"]
            .as_str()
            .ok_or_else(|| QaError::new("version_id missing"))?;
        let draft_doc_str = draft["document_id"]
            .as_str()
            .ok_or_else(|| QaError::new("document_id missing"))?;
        assert_eq!(
            ctx.db
                .sql(&format!(
                    "select count(*) from public.audit_events where action='course_submissions.review_accessed' and resource_id={}",
                    q(draft_ver_str)
                ))
                .await?,
            "1"
        );
        for who in [&learner, &teacher, &client, &admin] {
            assert_eq!(
                ctx.db
                    .actor(
                        who,
                        &format!(
                            "select count(*) from public.documents where id={}",
                            q(draft_doc_str)
                        )
                    )
                    .await?,
                "0"
            );
            assert_eq!(
                ctx.db
                    .actor(
                        who,
                        &format!(
                            "select count(*) from public.document_versions where id={}",
                            q(draft_ver_str)
                        )
                    )
                    .await?,
                "0"
            );
        }
        assert_err_matches(
            ctx.rpc(
                &teacher,
                "deletion_preview",
                &[json!("document"), draft["document_id"].clone()],
            )
            .await,
            DENIED,
        );
        let document_deletion = ctx
            .rpc(
                &learner,
                "deletion_preview",
                &[json!("document"), draft["document_id"].clone()],
            )
            .await?;
        assert_eq!(
            document_deletion["counts"]["private.course_submissions"],
            1
        );
        assert_eq!(document_deletion["can_confirm"], true);
        let course_deletion = ctx
            .rpc(
                &admin,
                "deletion_preview",
                &[json!("course_run"), json!(run)],
            )
            .await?;
        assert_eq!(
            course_deletion["counts"]["private.course_submission_settings"],
            1
        );
        assert!(
            course_deletion["blockers"]
                .as_array()
                .is_some_and(|b| b.iter().any(|x| x["kind"] == "private.course_submissions"))
        );
        assert_eq!(course_deletion["can_confirm"], false);
        let empty_course = ctx
            .rpc(
                &admin,
                "deletion_preview",
                &[json!("course_run"), json!(other_run)],
            )
            .await?;
        assert_eq!(empty_course["can_confirm"], true);
        ctx.rpc(
            &admin,
            "deletion_confirm",
            &[
                empty_course["plan_id"].clone(),
                json!(random_uuid()),
                json!("DELETE"),
            ],
        )
        .await?;
        assert_err_matches(
            ctx.rpc(
                &admin,
                "set_course_submissions",
                &[json!(other_run), json!(true)],
            )
            .await,
            "55000",
        );
        println!(
            "PASS immutable scanned versions, idempotency, exact scope, RLS isolation and audited staff access"
        );

        let in_flight = ctx.reserve(&learner, &random_uuid(), &digest, &run).await?;
        let in_flight_lease = ctx
            .scan(&in_flight, "begin", Value::Null, json!(digest), Value::Null)
            .await?;
        ctx.enable(&admin, false).await?;
        assert_err_matches(
            ctx.scan(
                &in_flight,
                "clean",
                in_flight_lease.clone(),
                json!(digest),
                json!(SCANNER),
            )
            .await,
            DENIED,
        );
        assert_eq!(
            ctx.scan(
                &in_flight,
                "end",
                in_flight_lease.clone(),
                Value::Null,
                Value::Null,
            )
            .await?,
            in_flight_lease
        );
        assert_eq!(
            ctx.list(&learner, &run, Value::Null).await?["can_upload"],
            false
        );
        assert_eq!(
            ctx.list(&learner, &run, Value::Null).await?["entries"][0]["can_withdraw"],
            false
        );
        assert_eq!(
            ctx.access(&learner, &draft["version_id"], &run, false)
                .await?["version_id"],
            draft["version_id"]
        );
        assert_err_matches(ctx.withdraw(&learner, &draft).await, DENIED);
        ctx.enable(&admin, true).await?;

        // Keep an ordinary file alongside the later timed exam so both
        // projections exercise the same actual company membership removal.
        let retained_ordinary = ctx.reserve(&learner, &random_uuid(), &digest, &run).await?;
        let retained_lease = ctx
            .scan(
                &retained_ordinary,
                "begin",
                Value::Null,
                json!(digest),
                Value::Null,
            )
            .await?;
        ctx.scan(
            &retained_ordinary,
            "clean",
            retained_lease.clone(),
            json!(digest),
            json!(SCANNER),
        )
        .await?;
        ctx.scan(
            &retained_ordinary,
            "end",
            retained_lease,
            Value::Null,
            Value::Null,
        )
        .await?;
        let removed_draft = ctx.reserve(&learner, &random_uuid(), &digest, &run).await?;
        let removed_lease = ctx
            .scan(
                &removed_draft,
                "begin",
                Value::Null,
                json!(digest),
                Value::Null,
            )
            .await?;
        ctx.db
            .sql(&format!(
                "update public.course_enrolments set status='completed' where course_run_id={} and user_id={}",
                q(&run),
                q(&learner)
            ))
            .await?;
        assert_err_matches(
            ctx.scan(
                &removed_draft,
                "clean",
                removed_lease.clone(),
                json!(digest),
                json!(SCANNER),
            )
            .await,
            DENIED,
        );
        ctx.scan(
            &removed_draft,
            "end",
            removed_lease,
            Value::Null,
            Value::Null,
        )
        .await?;
        assert_eq!(
            ctx.list(&learner, &run, Value::Null).await?["can_upload"],
            false
        );
        ctx.db
            .sql(&format!(
                "update public.course_enrolments set status='enrolled' where course_run_id={} and user_id={}",
                q(&run),
                q(&learner)
            ))
            .await?;
        assert_eq!(ctx.withdraw(&learner, &draft).await?, json!(true));
        assert_err_matches(
            ctx.access(&teacher, &draft["version_id"], &run, false)
                .await,
            DENIED,
        );
        let client_entry_ids: Vec<Value> = ctx
            .list(&client, &run, Value::Null)
            .await?["entries"]
            .as_array()
            .expect("entries array")
            .iter()
            .map(|e| e["version_id"].clone())
            .collect();
        assert_eq!(client_entry_ids, vec![retained_ordinary["version_id"].clone()]);
        let retry = ctx
            .scan(&in_flight, "begin", Value::Null, json!(digest), Value::Null)
            .await?;
        ctx.rpc(
            &admin,
            "set_company_premium",
            &[json!(company), json!(false), json!(1), json!(random_uuid())],
        )
        .await?;
        assert_err_matches(
            ctx.scan(
                &in_flight,
                "clean",
                retry.clone(),
                json!(digest),
                json!(SCANNER),
            )
            .await,
            DENIED,
        );
        ctx.scan(&in_flight, "end", retry, Value::Null, Value::Null)
            .await?;
        assert_err_matches(ctx.list(&admin, &run, Value::Null).await, DENIED);
        println!(
            "PASS course closure, enrolment and Premium revocation during scanning, safe withdrawal and retained lease settlement"
        );

        ctx.db
            .actor(
                &peer,
                "set local request.method='POST';set local request.path='/rpc/course_submissions';select public.require_portal_access()",
            )
            .await?;
        assert_err_matches(
            ctx.db
                .actor(
                    &peer,
                    "set local request.method='GET';set local request.path='/rpc/course_submissions';select public.require_portal_access()",
                )
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.db
                .actor(
                    &peer,
                    "set local request.method='POST';set local request.path='/rpc/course_submission_scan';select public.require_portal_access()",
                )
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.db
                .sql("begin;set local role anon;select public.course_submissions(null);commit;")
                .await,
            DENIED,
        );
        println!("PASS allowlisted participant PostgREST methods and worker denial");

        ctx.rpc(
            &admin,
            "set_company_premium",
            &[json!(company), json!(true), json!(2), json!(random_uuid())],
        )
        .await?;
        ctx.enable(&admin, false).await?;
        let paper_document = random_uuid();
        let paper_version = random_uuid();
        ctx.db
            .sql(&format!(
                "
      insert into public.course_sessions(course_run_id,starts_at,ends_at)
        values ({run_q},now()-interval '3 hours',now()+interval '3 hours');
      insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id)
        values ({pdoc_q},{client_q},{client_q},'personal','material','exam.pdf','application/pdf',24,'clean',{pdoc_key_q});
      insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,status,sha256)
        values ({pver_q},{pdoc_q},{client_q},{pver_key_q},1,'fictional/exam.pdf','exam.pdf','application/pdf',24,'clean',{digest_q});
    ",
                run_q = q(&run),
                pdoc_q = q(&paper_document),
                client_q = q(&client),
                pdoc_key_q = q(&random_uuid()),
                pver_q = q(&paper_version),
                pver_key_q = q(&random_uuid()),
                digest_q = q(&digest),
            ))
            .await?;

        assert_err_matches(
            ctx.schedule(&teacher, "10 minutes", "20 minutes", "2 days", 0)
                .await,
            "22023",
        );
        assert_err_matches(
            ctx.schedule(&learner, "10 minutes", "20 minutes", "40 minutes", 0)
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.schedule(&unrelated, "10 minutes", "20 minutes", "40 minutes", 0)
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.rpc(
                &client,
                "share_course_exam_pdf",
                &[json!(run), json!(paper_version), json!("students")],
            )
            .await,
            DENIED,
        );
        assert_eq!(
            ctx.schedule(&client, "10 minutes", "20 minutes", "40 minutes", 0)
                .await?,
            json!(true)
        );
        assert_eq!(ctx.state(&client, &run).await?["can_grade"], false);
        let scheduled_exam = ctx.state(&teacher, &run).await?;
        ctx.db
            .sql(&format!(
                "update private.course_timed_exams set visible_from=now()-interval '10 minutes',
      starts_at=now()-interval '5 minutes',ends_at=now()+interval '30 minutes'
      where run_id={}",
                q(&run)
            ))
            .await?;
        let missing_paper = ctx.state(&learner, &run).await?;
        assert_eq!(
            ctx.navigation(&learner, &run, "navigation").await?,
            navigation_flags(&missing_paper)
        );
        assert_eq!(
            ctx.navigation(&teacher, &run, "navigation").await?,
            navigation_flags(&ctx.state(&teacher, &run).await?)
        );
        assert_eq!(
            ctx.navigation(&client, &run, "navigation").await?,
            navigation_flags(&ctx.state(&client, &run).await?)
        );
        assert_err_matches(
            ctx.navigation(&unrelated, &run, "navigation").await,
            DENIED,
        );
        assert_err_matches(ctx.navigation(&learner, &run, "invalid").await, "22023");
        assert_eq!(missing_paper["open"], true);
        assert_eq!(missing_paper["student_paper_available"], false);
        assert_eq!(missing_paper["can_submit"], false);
        assert_eq!(missing_paper["draft"], Value::Null);
        assert_err_matches(ctx.exam_reserve(&learner).await, DENIED);
        assert_eq!(
            ctx.state(&teacher, &run).await?["student_paper_available"],
            Value::Null
        );
        assert_eq!(
            ctx.state(&client, &run).await?["student_paper_available"],
            Value::Null
        );
        let vis_from = scheduled_exam["visible_from"]
            .as_str()
            .ok_or_else(|| QaError::new("visible_from missing"))?;
        let starts_at = scheduled_exam["starts_at"]
            .as_str()
            .ok_or_else(|| QaError::new("starts_at missing"))?;
        let ends_at = scheduled_exam["ends_at"]
            .as_str()
            .ok_or_else(|| QaError::new("ends_at missing"))?;
        ctx.db
            .sql(&format!(
                "update private.course_timed_exams set visible_from={},
      starts_at={},ends_at={}
      where run_id={}",
                q(vis_from),
                q(starts_at),
                q(ends_at),
                q(&run)
            ))
            .await?;
        assert_err_matches(
            ctx.rpc(
                &client,
                "share_course_exam_pdf",
                &[json!(run), json!(paper_version), json!("exam_staff")],
            )
            .await,
            DENIED,
        );
        let paper_share = ctx
            .rpc(
                &client,
                "share_course_exam_pdf",
                &[json!(run), json!(paper_version), json!("students")],
            )
            .await?;
        assert!(paper_share.as_str().is_some_and(|s| !s.is_empty()));
        ctx.db
            .actor(
                &learner,
                "set local request.method='POST';set local request.path='/rpc/course_exam_state';select public.require_portal_access()",
            )
            .await?;
        assert_err_matches(
            ctx.db
                .actor(
                    &peer,
                    "set local request.method='POST';set local request.path='/rpc/save_course_exam_grades';select public.require_portal_access()",
                )
                .await,
            DENIED,
        );
        assert_eq!(ctx.state(&learner, &run).await?, Value::Null);
        assert_err_matches(ctx.exam_reserve(&learner).await, DENIED);
        assert_err_matches(ctx.paper_access(&learner, &paper_share).await, DENIED);
        assert_eq!(
            ctx.schedule(&teacher, "-10 minutes", "20 minutes", "40 minutes", 1)
                .await?,
            json!(true)
        );
        assert_eq!(ctx.state(&learner, &run).await?["open"], false);
        assert_err_matches(ctx.paper_access(&learner, &paper_share).await, DENIED);

        // The allowance is visible to management and its recipient only.
        assert_err_matches(ctx.set_time(&teacher, &learner, 15, 0).await, DENIED);
        assert_err_matches(ctx.set_time(&client, &learner, 15, 0).await, DENIED);
        assert_err_matches(ctx.set_time(&learner, &learner, 15, 0).await, DENIED);
        assert_err_matches(ctx.set_time(&admin, &unrelated, 15, 0).await, DENIED);
        assert_err_matches(ctx.set_time(&admin, &learner, 481, 0).await, "22023");
        assert_eq!(ctx.set_time(&admin, &learner, 15, 0).await?, json!(1));
        assert_eq!(ctx.set_time(&admin, &learner, 15, 0).await?, json!(1));
        assert_err_matches(ctx.set_time(&admin, &learner, 10, 0).await, "PT409");
        assert_eq!(ctx.set_time(&admin, &learner, 10, 1).await?, json!(2));
        let admin_state = ctx.state(&admin, &run).await?;
        assert_eq!(
            find_row(&admin_state, &learner)
                .ok_or_else(|| QaError::new("learner row missing"))?["time_allowance"]
                ["extra_minutes"],
            10
        );
        let teacher_state = ctx.state(&teacher, &run).await?;
        assert_eq!(
            find_row(&teacher_state, &learner)
                .ok_or_else(|| QaError::new("learner row missing"))?["time_allowance"],
            Value::Null
        );
        let learner_window = ctx.state(&learner, &run).await?;
        assert_eq!(learner_window["rows"], json!([]));
        let learner_ends_at = OffsetDateTime::parse(
            learner_window["learner_ends_at"]
                .as_str()
                .ok_or_else(|| QaError::new("learner_ends_at missing"))?,
            &Rfc3339,
        )
        .map_err(|e| QaError::new(format!("parse learner_ends_at: {e}")))?;
        let window_ends_at = OffsetDateTime::parse(
            learner_window["ends_at"]
                .as_str()
                .ok_or_else(|| QaError::new("ends_at missing"))?,
            &Rfc3339,
        )
        .map_err(|e| QaError::new(format!("parse ends_at: {e}")))?;
        assert_eq!((learner_ends_at - window_ends_at).whole_milliseconds(), 600_000);
        let peer_window = ctx.state(&peer, &run).await?;
        assert_eq!(peer_window["learner_ends_at"], peer_window["ends_at"]);

        assert_eq!(
            ctx.schedule(&teacher, "-10 minutes", "-5 minutes", "30 minutes", 2)
                .await?,
            json!(true)
        );
        let available_paper = ctx.state(&learner, &run).await?;
        assert_eq!(available_paper["student_paper_available"], true);
        assert_eq!(available_paper["can_submit"], true);
        assert_err_matches(ctx.exam_reserve(&client).await, DENIED);
        let access_ok = ctx.paper_access(&learner, &paper_share).await?;
        assert!(!access_ok.is_null() && access_ok != Value::Bool(false));
        ctx.db
            .actor(
                &client,
                &call_sql(
                    "remove_course_exam_pdf",
                    &[json!(run), paper_share.clone()],
                ),
            )
            .await?;
        assert_eq!(
            ctx.state(&learner, &run).await?["student_paper_available"],
            false
        );
        assert_eq!(ctx.state(&learner, &run).await?["can_submit"], false);
        assert_err_matches(ctx.exam_reserve(&learner).await, DENIED);
        assert_eq!(
            ctx.rpc(
                &client,
                "share_course_exam_pdf",
                &[json!(run), json!(paper_version), json!("students")],
            )
            .await?,
            paper_share
        );
        assert_eq!(
            ctx.state(&learner, &run).await?["student_paper_available"],
            true
        );
        assert_err_matches(ctx.set_time(&admin, &learner, 20, 2).await, "PT409");

        // The base window closes, while the paper, scanner and final submit must
        // still admit the extended learner and deny a participant without extra time.
        ctx.db
            .sql(&format!(
                "update private.course_timed_exams set ends_at=clock_timestamp()-interval '1 second' where run_id={}",
                q(&run)
            ))
            .await?;
        assert_eq!(ctx.state(&teacher, &run).await?["grading_open"], false);
        assert_eq!(ctx.state(&learner, &run).await?["can_submit"], true);
        let learner_paper = ctx.paper_access(&learner, &paper_share).await?;
        assert!(!learner_paper.is_null() && learner_paper != Value::Bool(false));
        assert_eq!(ctx.state(&peer, &run).await?, Value::Null);
        assert_err_matches(ctx.exam_reserve(&peer).await, DENIED);
        assert_err_matches(ctx.paper_access(&peer, &paper_share).await, DENIED);

        let timed = ctx.exam_reserve(&learner).await?;
        assert_err_matches(ctx.submit(&learner, &timed).await, DENIED);
        let timed_lease = ctx
            .scan(&timed, "begin", Value::Null, json!(digest), Value::Null)
            .await?;
        assert_eq!(
            ctx.scan(
                &timed,
                "clean",
                timed_lease.clone(),
                json!(digest),
                json!(SCANNER),
            )
            .await?,
            timed_lease
        );
        assert_eq!(
            ctx.scan(&timed, "end", timed_lease.clone(), Value::Null, Value::Null)
                .await?,
            timed_lease
        );
        assert_eq!(
            ctx.state(&learner, &run).await?["draft"]["version_id"],
            timed["version_id"]
        );
        assert!(
            !ctx.list(&teacher, &run, Value::Null).await?["entries"]
                .as_array()
                .expect("entries array")
                .iter()
                .any(|row| row["version_id"] == timed["version_id"])
        );
        assert_err_matches(
            ctx.rpc(
                &teacher,
                "course_submissions",
                &[json!(run), timed["version_id"].clone()],
            )
            .await,
            DENIED,
        );
        assert_err_matches(ctx.submit(&peer, &timed).await, DENIED);
        assert_err_matches(
            ctx.access(&teacher, &timed["version_id"], &run, false)
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.schedule(&teacher, "-10 minutes", "-5 minutes", "30 minutes", 3)
                .await,
            "PT409",
        );
        assert_err_matches(
            ctx.grades(&teacher, json!({ learner.clone(): 82 }), 3, false)
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([reviewed_grade(&learner, None, json!(82))]),
                3,
                &run,
            )
            .await,
            DENIED,
        );
        let submitted_at = ctx.submit(&learner, &timed).await?;
        assert!(submitted_at.as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(ctx.submit(&learner, &timed).await?, submitted_at);
        assert_eq!(ctx.state(&learner, &run).await?["can_submit"], false);
        assert_err_matches(ctx.exam_reserve(&learner).await, DENIED);
        assert_err_matches(ctx.withdraw(&learner, &timed).await, DENIED);
        let teacher_timed_access = ctx
            .access(&teacher, &timed["version_id"], &run, false)
            .await?;
        assert!(!teacher_timed_access.is_null() && teacher_timed_access != Value::Bool(false));
        assert_err_matches(
            ctx.access(&client, &timed["version_id"], &run, false)
                .await,
            DENIED,
        );

        // Advance the deadline in this isolated fixture without waiting on wall time.
        ctx.db
            .sql(&format!(
                "update private.course_timed_exams set visible_from=clock_timestamp()-interval '30 minutes', starts_at=clock_timestamp()-interval '25 minutes', ends_at=clock_timestamp()-interval '11 minutes' where run_id={}",
                q(&run)
            ))
            .await?;
        assert_eq!(
            ctx.state(&learner, &run).await?["submitted_at"],
            submitted_at
        );
        assert_err_matches(ctx.paper_access(&learner, &paper_share).await, DENIED);
        assert_err_matches(ctx.exam_reserve(&peer).await, DENIED);
        assert_err_matches(
            ctx.grades(&client, json!({ learner.clone(): 82 }), 3, false)
                .await,
            DENIED,
        );
        assert_err_matches(
            ctx.grades(&teacher, json!({ learner.clone(): 101 }), 3, false)
                .await,
            "22023",
        );
        assert_err_matches(ctx.grades(&teacher, json!({}), 3, true).await, "22023");
        assert_eq!(
            ctx.grades(&teacher, json!({ learner.clone(): 82 }), 3, false)
                .await?,
            json!(true)
        );

        // A withdrawn candidate's previously saved score is retained, but
        // must not count toward releasing an otherwise empty grade report.
        ctx.db
            .sql(&format!(
                "update public.course_enrolments set status='removed'
      where course_run_id={} and user_id={}",
                q(&run),
                q(&learner)
            ))
            .await?;
        assert_err_matches(ctx.grades(&teacher, json!({}), 4, true).await, "22023");
        let after_empty_release = ctx.state(&teacher, &run).await?;
        assert_eq!(after_empty_release["published"], false);
        assert_eq!(after_empty_release["version"], 4);
        assert_eq!(
            ctx.db
                .sql(&format!(
                    "select score from private.course_exam_results
      where run_id={} and participant_id={}",
                    q(&run),
                    q(&learner)
                ))
                .await?,
            "82"
        );
        ctx.db
            .sql(&format!(
                "update public.course_enrolments set status='enrolled'
      where course_run_id={} and user_id={}",
                q(&run),
                q(&learner)
            ))
            .await?;
        assert_err_matches(
            ctx.import_grades(
                &client,
                json!([reviewed_grade(&learner, Some(82), json!(86))]),
                4,
                &run,
            )
            .await,
            DENIED,
        );
        assert_err_matches(
            ctx.import_grades(
                &learner,
                json!([reviewed_grade(&learner, Some(82), json!(86))]),
                4,
                &run,
            )
            .await,
            DENIED,
        );
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([reviewed_grade(&learner, Some(82), json!(86))]),
                4,
                &other_run,
            )
            .await,
            DENIED,
        );
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([
                    reviewed_grade(&learner, Some(82), json!(86)),
                    reviewed_grade(&learner, Some(82), json!(87))
                ]),
                4,
                &run,
            )
            .await,
            "22023",
        );
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([{ "participant_id": learner, "score": 86 }]),
                4,
                &run,
            )
            .await,
            "22023",
        );
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([reviewed_grade(&learner, Some(82), json!(86.5))]),
                4,
                &run,
            )
            .await,
            "22023",
        );
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([reviewed_grade(&learner, None, json!(86))]),
                4,
                &run,
            )
            .await,
            "PT409",
        );
        ctx.db
            .sql(&format!(
                "update private.company_participant_memberships set status='removed',removed_at=now()
      where user_id={} and organisation_id={};",
                q(&peer),
                q(&company)
            ))
            .await?;
        let peer_check = ctx.state(&teacher, &run).await?;
        assert_eq!(
            find_row(&peer_check, &peer)
                .ok_or_else(|| QaError::new("peer row missing"))?["grade_import_eligible"],
            false
        );
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([
                    reviewed_grade(&learner, Some(82), json!(86)),
                    reviewed_grade(&peer, None, json!(75))
                ]),
                4,
                &run,
            )
            .await,
            "PT409",
        );
        let before_import = ctx.state(&teacher, &run).await?;
        assert_eq!(before_import["version"], 4);
        assert_eq!(
            find_row(&before_import, &learner)
                .ok_or_else(|| QaError::new("learner row missing"))?["score"],
            82
        );
        assert_eq!(
            ctx.import_grades(
                &teacher,
                json!([reviewed_grade(&learner, Some(82), json!(86))]),
                4,
                &run,
            )
            .await?,
            json!(1)
        );
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([reviewed_grade(&learner, Some(82), json!(86))]),
                4,
                &run,
            )
            .await,
            "PT409",
        );
        let after_import = ctx.state(&teacher, &run).await?;
        assert_eq!(
            find_row(&after_import, &learner)
                .ok_or_else(|| QaError::new("learner row missing"))?["score"],
            86
        );
        assert_eq!(
            ctx.results(&learner, None, None, None).await?,
            json!({"average": null, "results": []})
        );
        assert_eq!(
            ctx.results(&client, Some(&learner), Some(&company), None)
                .await?,
            json!({"average": null, "results": []})
        );
        assert_eq!(
            ctx.results(&learner, None, None, Some(Some(&run))).await?,
            json!({"average": null, "results": []})
        );
        assert_eq!(
            ctx.grades(&teacher, json!({}), 5, true).await?,
            json!(true)
        );
        assert_eq!(
            ctx.navigation(&client, &run, "navigation").await?,
            navigation_flags(&ctx.state(&client, &run).await?)
        );
        assert_eq!(
            ctx.navigation(&learner, &run, "navigation").await?,
            navigation_flags(&ctx.state(&learner, &run).await?)
        );
        ctx.db
            .actor(
                &learner,
                "set local request.method='GET';set local request.path='/rpc/published_course_exam_results';select public.require_portal_access()",
            )
            .await?;
        assert_eq!(ctx.submit(&learner, &timed).await?, submitted_at);
        assert_err_matches(
            ctx.import_grades(
                &teacher,
                json!([reviewed_grade(&learner, Some(86), json!(99))]),
                6,
                &run,
            )
            .await,
            "PT409",
        );
        for result in [
            ctx.results(&learner, None, None, None).await?,
            ctx.results(&teacher, Some(&learner), None, None).await?,
            ctx.results(&client, Some(&learner), Some(&company), None)
                .await?,
        ] {
            assert_eq!(result["average"].as_f64(), Some(86.0));
            assert_eq!(result["results"][0]["passed"], true);
            assert_eq!(result["results"][0]["score"].as_f64(), Some(86.0));
        }
        for result in [
            ctx.results(&peer, Some(&learner), None, None).await?,
            ctx.results(&unrelated, Some(&learner), Some(&company), None)
                .await?,
            ctx.results(&client, Some(&learner), Some(&other_company), None)
                .await?,
        ] {
            assert_eq!(result, json!({"average": null, "results": []}));
        }

        // A prior result in another company belongs in the learner's history but
        // is never part of a course lookup or the current company's results.
        let previous_run = random_uuid();
        ctx.db
            .sql(&format!(
                "
      insert into public.course_runs(id, template_id, organisation_id)
        values ({prev_q},{template_q},{other_company_q});
      insert into public.course_enrolments(course_run_id, user_id, status, enrolled_by)
        values ({prev_q},{learner_q},'completed',{admin_q});
      insert into private.course_exam_settings(run_id, required)
        values ({prev_q},true);
      insert into private.course_timed_exams(run_id, title, visible_from, starts_at, ends_at, pass_percent, published_at)
        values ({prev_q},'Previous exam',now()-interval '4 days',
          now()-interval '3 days',now()-interval '2 days',60,now()-interval '1 day');
      insert into private.course_exam_results(run_id, participant_id, score)
        values ({prev_q},{learner_q},48);
    ",
                prev_q = q(&previous_run),
                template_q = q(&template),
                other_company_q = q(&other_company),
                learner_q = q(&learner),
                admin_q = q(&admin),
            ))
            .await?;
        let history = ctx.results(&learner, None, None, None).await?;
        assert_eq!(history["average"].as_f64(), Some(67.0));
        let history_run_ids: Vec<Value> = history["results"]
            .as_array()
            .expect("results array")
            .iter()
            .map(|item| item["run_id"].clone())
            .collect();
        assert_eq!(history_run_ids, vec![json!(run), json!(previous_run)]);
        let current = json!({"average": 86.0, "results": [history["results"][0]]});
        assert_eq!(
            ctx.results(&learner, None, None, Some(Some(&run))).await?,
            current
        );
        assert_eq!(
            ctx.results(&teacher, Some(&learner), None, Some(Some(&run)))
                .await?,
            current
        );
        assert_eq!(
            ctx.results(&client, Some(&learner), Some(&company), Some(Some(&run)))
                .await?,
            current
        );
        let prev_res = ctx.results(&learner, None, None, Some(Some(&previous_run))).await?;
        assert_eq!(prev_res["average"].as_f64(), Some(48.0));
        assert_eq!(prev_res["results"], json!([history["results"][1]]));
        for response in [
            ctx.results(&learner, None, None, Some(Some(&other_run)))
                .await?,
            ctx.results(&peer, Some(&learner), None, Some(Some(&run)))
                .await?,
            ctx.results(&client, Some(&learner), None, Some(Some(&previous_run)))
                .await?,
            ctx.results(&unrelated, Some(&learner), None, Some(Some(&run)))
                .await?,
            ctx.results(&client, Some(&learner), Some(&other_company), Some(Some(&run)))
                .await?,
            ctx.results(&teacher, Some(&learner), None, Some(Some(&previous_run)))
                .await?,
        ] {
            assert_eq!(response, json!({"average": null, "results": []}));
        }
        assert_err_matches(
            ctx.results(&learner, None, None, Some(None)).await,
            "22023",
        );
        assert_err_matches(
            ctx.db
                .sql(&format!(
                    "begin;set local role anon;{};commit;",
                    call_sql(
                        "published_course_exam_results",
                        &[Value::Null, Value::Null, json!(run)],
                    )
                ))
                .await,
            DENIED,
        );
        println!(
            "PASS course-scoped exam results, exact tenant and actor permissions and compatible history average"
        );

        // Completing a course does not end a current learner's company affiliation.
        // A withdrawn enrolment, however, cannot appear while the company link remains.
        let previous = json!({"average": 48.0, "results": [history["results"][1]]});
        let unavailable = json!({"average": null, "results": []});
        assert_eq!(
            ctx.results(
                &unrelated,
                Some(&learner),
                Some(&other_company),
                Some(Some(&previous_run)),
            )
            .await?,
            previous
        );
        let prev_unrelated = ctx.state(&unrelated, &previous_run).await?;
        assert_eq!(
            find_row(&prev_unrelated, &learner)
                .ok_or_else(|| QaError::new("learner row missing"))?["score"]
                .as_f64(),
            Some(48.0)
        );
        ctx.db
            .sql(&format!(
                "update public.course_enrolments set status='removed'
      where course_run_id={} and user_id={}",
                q(&previous_run),
                q(&learner)
            ))
            .await?;
        assert_eq!(
            ctx.results(
                &unrelated,
                Some(&learner),
                Some(&other_company),
                Some(Some(&previous_run)),
            )
            .await?,
            unavailable
        );
        assert!(find_row(&ctx.state(&unrelated, &previous_run).await?, &learner).is_none());
        ctx.db
            .sql(&format!(
                "update public.course_enrolments set status='completed'
      where course_run_id in ({},{}) and user_id={}",
                q(&run),
                q(&previous_run),
                q(&learner)
            ))
            .await?;
        assert_eq!(
            ctx.results(&client, Some(&learner), Some(&company), Some(Some(&run)))
                .await?,
            current
        );
        assert_eq!(
            ctx.results(&client, Some(&learner), Some(&company), None)
                .await?,
            current
        );
        let client_state = ctx.state(&client, &run).await?;
        let company_completion = find_row(&client_state, &learner)
            .ok_or_else(|| QaError::new("learner row missing"))?;
        assert_eq!(company_completion["score"], 86);
        assert_eq!(company_completion["file_name"], Value::Null);
        assert_eq!(company_completion["version_id"], Value::Null);
        for who in [&learner, &teacher, &client, &admin] {
            assert_eq!(
                ctx.access(who, &retained_ordinary["version_id"], &run, false)
                    .await?["version_id"],
                retained_ordinary["version_id"]
            );
        }
        assert_eq!(
            ctx.list(&client, &run, Value::Null).await?["entries"][0]["can_withdraw"],
            true
        );
        assert_eq!(
            ctx.list(&client, &run, retained_ordinary["version_id"].clone())
                .await?["entries"],
            json!([])
        );

        // A withdrawn course row is distinct from an active company association.
        ctx.db
            .sql(&format!(
                "update public.course_enrolments set status='removed'
      where course_run_id={} and user_id={}",
                q(&run),
                q(&learner)
            ))
            .await?;
        assert_eq!(
            ctx.list(&client, &run, Value::Null).await?["entries"],
            json!([])
        );
        assert_err_matches(ctx.withdraw(&client, &retained_ordinary).await, DENIED);
        assert_err_matches(
            ctx.access(&teacher, &retained_ordinary["version_id"], &run, false)
                .await,
            DENIED,
        );
        ctx.db
            .sql(&format!(
                "update public.course_enrolments set status='completed'
      where course_run_id={} and user_id={}",
                q(&run),
                q(&learner)
            ))
            .await?;

        // The real company-removal command retains a completed enrolment and its
        // score. The former company loses the result via either public overload.
        let removal = ctx
            .rpc(
                &client,
                "remove_company_participant",
                &[
                    json!(company),
                    json!(learner),
                    json!(1),
                    json!(random_uuid()),
                ],
            )
            .await?;
        assert_eq!(removal["status"], "removed");
        assert_eq!(
            ctx.db
                .sql(&format!(
                    "select status from public.course_enrolments
      where course_run_id={} and user_id={}",
                    q(&run),
                    q(&learner)
                ))
                .await?,
            "completed"
        );
        assert_eq!(
            ctx.db
                .sql(&format!(
                    "select score from private.course_exam_results
      where run_id={} and participant_id={}",
                    q(&run),
                    q(&learner)
                ))
                .await?,
            "86"
        );
        assert_eq!(
            ctx.results(&client, Some(&learner), Some(&company), Some(Some(&run)))
                .await?,
            unavailable
        );
        assert_eq!(
            ctx.results(&client, Some(&learner), Some(&company), None)
                .await?,
            unavailable
        );
        assert_eq!(
            ctx.results(&teacher, Some(&learner), Some(&company), Some(Some(&run)))
                .await?,
            current
        );
        assert_eq!(
            ctx.results(&admin, Some(&learner), Some(&company), Some(Some(&run)))
                .await?,
            current
        );
        assert_eq!(
            ctx.results(
                &unrelated,
                Some(&learner),
                Some(&other_company),
                Some(Some(&previous_run)),
            )
            .await?,
            previous
        );
        assert!(find_row(&ctx.state(&client, &run).await?, &learner).is_none());
        let prev_unrelated_after = ctx.state(&unrelated, &previous_run).await?;
        assert_eq!(
            find_row(&prev_unrelated_after, &learner)
                .ok_or_else(|| QaError::new("learner row missing"))?["score"],
            48
        );
        for who in [&teacher, &admin] {
            let st = ctx.state(who, &run).await?;
            assert_eq!(
                find_row(&st, &learner)
                    .ok_or_else(|| QaError::new("learner row missing"))?["score"],
                86
            );
        }
        for who in [&client, &teacher] {
            assert_eq!(
                ctx.list(who, &run, Value::Null).await?["entries"],
                json!([])
            );
            assert_err_matches(
                ctx.list(who, &run, retained_ordinary["version_id"].clone())
                    .await,
                DENIED,
            );
            assert_err_matches(
                ctx.access(who, &retained_ordinary["version_id"], &run, true)
                    .await,
                DENIED,
            );
        }
        assert_err_matches(
            ctx.access(
                &unrelated,
                &retained_ordinary["version_id"],
                &previous_run,
                false,
            )
            .await,
            DENIED,
        );
        assert_err_matches(ctx.withdraw(&client, &retained_ordinary).await, DENIED);
        assert_eq!(
            ctx.list(&admin, &run, Value::Null).await?["entries"][0]["version_id"],
            retained_ordinary["version_id"]
        );
        assert_eq!(
            ctx.access(&admin, &retained_ordinary["version_id"], &run, false)
                .await?["version_id"],
            retained_ordinary["version_id"]
        );
        assert_eq!(ctx.results(&learner, None, None, None).await?, previous);
        println!(
            "PASS Company results distinguish current completions, withdrawn enrolments and retained former-participant grades"
        );

        let exam_required_version: i64 = ctx
            .db
            .sql(&format!(
                "select version from private.course_exam_settings where run_id={}",
                q(&run)
            ))
            .await?
            .parse()
            .map_err(|e| QaError::new(format!("parse exam_required_version: {e}")))?;
        ctx.rpc(
            &teacher,
            "set_course_exam_required",
            &[json!(run), json!(false), json!(exam_required_version)],
        )
        .await?;
        assert_eq!(ctx.state(&teacher, &run).await?["required"], false);
        assert_eq!(ctx.state(&teacher, &run).await?["rows"], json!([]));
        assert_eq!(
            ctx.results(&learner, None, None, Some(Some(&run))).await?,
            json!({"average": null, "results": []})
        );
        let final_hist = ctx.results(&learner, None, None, None).await?;
        assert_eq!(final_hist["average"].as_f64(), Some(48.0));
        assert_eq!(final_hist["results"], json!([history["results"][1]]));
        println!(
            "PASS timed exam announcement, paper window, scanned final submission, reviewed grade import, publication and scoped averages"
        );

        Ok(())
    })
    .await
    .expect("db_course_submissions failed");
}

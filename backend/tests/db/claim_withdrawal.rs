//! Ported from `scripts/claim-withdrawal-db-tests.mjs`.
//! Real isolated PostgreSQL withdrawal decisions, privacy and complete-block release.
//! Auth helpers are emulated here; native Auth/HTTP acceptance remains separate.

use std::collections::HashSet;
use std::future::Future;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::process::Command;
use tokio::task::JoinSet;

use crate::qa::QaError;
use crate::qa::academy::{format_utc_millis, now_ms};
use crate::qa::contracts::{ecma_regex_matches, rpc_response};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{collect_utf8, random_uuid};

#[derive(Clone)]
struct Fixture {
    job: String,
    claim: String,
    who: String,
}

struct ParticipantRoom {
    run: String,
    room: String,
    organisation: String,
}

struct Harness {
    db: Arc<TestDatabase>,
    admin: String,
    manager: String,
    teacher: String,
    peer: String,
    participant: String,
    manager_teacher: String,
    sequence: AtomicI64,
}

impl Harness {
    async fn rpc(
        &self,
        who: &str,
        name: &str,
        args: &[String],
        aal: &str,
    ) -> Result<Value, QaError> {
        let wire = self
            .db
            .actor_with_aal(
                who,
                aal,
                &format!("select public.{name}({})", args.join(",")),
            )
            .await?;
        let parsed: Value = serde_json::from_str(&wire)?;
        if matches!(
            name,
            "request_assignment_withdrawal"
                | "review_assignment_withdrawal"
                | "assignment_withdrawals"
        ) {
            rpc_response(name, 200, &parsed)?;
        }
        Ok(parsed)
    }

    async fn create(&self, days: i64, who: &str) -> Result<Fixture, QaError> {
        let seq = self.sequence.fetch_add(1, Ordering::Relaxed);
        let start = now_ms() + days * 86_400_000 + seq * 7_200_000;
        let sessions = [0_i64, 1_i64]
            .into_iter()
            .map(|n| {
                let starts_at = format_utc_millis(start + n * 1_800_000)?;
                let ends_at = format_utc_millis(start + n * 1_800_000 + 900_000)?;
                Ok(json!({ "starts_at": starts_at, "ends_at": ends_at }))
            })
            .collect::<Result<Vec<Value>, QaError>>()?;
        let payload = json!({
            "title": "Fictional withdrawal teaching block",
            "customer_name": "Fictional withdrawal organisation",
            "delivery_type": "online",
            "status": "published",
            "amount": 100,
            "total_amount": 200,
            "currency": "EUR",
            "rate_unit": "per_day",
            "terms": "Accepted fictional withdrawal terms",
            "sessions": sessions,
        })
        .to_string();

        let job = self
            .db
            .actor_with_aal(
                &self.admin,
                "aal1",
                &format!("select public.create_job({}::jsonb)", q(&payload)),
            )
            .await?;
        let version = self
            .db
            .actor_with_aal(
                who,
                "aal1",
                &format!(
                    "select item->>'terms_version' from jsonb_array_elements(public.job_offers()) item where item->>'id'={}",
                    q(&job)
                ),
            )
            .await?;
        assert!(
            ecma_regex_matches("^[1-9][0-9]*$", &version)?,
            "unexpected version: {version}"
        );
        let claim = self
            .rpc(
                who,
                "claim_job",
                &[q(&job), q(&random_uuid()), version],
                "aal1",
            )
            .await?;
        assert_eq!(claim["status"], "confirmed");
        let claim_id = claim["claim_id"]
            .as_str()
            .ok_or_else(|| QaError::new("claim_job missing claim_id"))?
            .to_owned();
        Ok(Fixture {
            job,
            claim: claim_id,
            who: who.to_owned(),
        })
    }

    async fn list(&self, who: &str, job: Option<&str>, aal: &str) -> Result<Value, QaError> {
        let args = match job {
            Some(j) => vec![q(j)],
            None => Vec::new(),
        };
        self.rpc(who, "assignment_withdrawals", &args, aal).await
    }

    async fn request(&self, fixture: &Fixture, reason: &str, key: &str) -> Result<Value, QaError> {
        self.rpc(
            &fixture.who,
            "request_assignment_withdrawal",
            &[q(&fixture.claim), q(reason), q(key)],
            "aal1",
        )
        .await
    }

    async fn review(
        &self,
        id: &str,
        approve: bool,
        who: &str,
        key: &str,
        reason: &str,
        aal: &str,
    ) -> Result<Value, QaError> {
        self.rpc(
            who,
            "review_assignment_withdrawal",
            &[q(id), approve.to_string(), q(reason), q(key)],
            aal,
        )
        .await
    }

    async fn cancel(&self, fixture: &Fixture, who: &str, aal: &str) -> Result<String, QaError> {
        self.db
            .actor_with_aal(
                who,
                aal,
                &format!(
                    "select public.cancel_job_assignment({},'Fictional cancellation reason',{})",
                    q(&fixture.claim),
                    q(&random_uuid())
                ),
            )
            .await
    }

    async fn snapshot(&self, fixture: &Fixture) -> Result<Value, QaError> {
        self.db
            .sql_json(&format!(
                "select jsonb_build_object('claim',to_jsonb(c),'sessions',(select jsonb_agg(to_jsonb(s) order by s.starts_at) from public.assignment_sessions s where s.claim_id=c.id),'ledger',(select to_jsonb(l) from private.claim_revenue_ledger l where l.claim_id=c.id),'members',(select jsonb_agg(to_jsonb(m) order by m.room_id,m.user_id) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id=c.job_id),'job_status',(select status from public.jobs where id=c.job_id)) from public.job_claims c where c.id={}",
                q(&fixture.claim)
            ))
            .await
    }

    async fn assert_released(&self, fixture: &Fixture, before: &Value) -> Result<(), QaError> {
        let after = self.snapshot(fixture).await?;
        let mut expected_claim = before["claim"].clone();
        expected_claim["status"] = json!("cancelled");
        assert_eq!(after["claim"], expected_claim);
        assert_eq!(after["ledger"], before["ledger"]);
        let after_sessions = after["sessions"]
            .as_array()
            .ok_or_else(|| QaError::new("after.sessions missing"))?;
        let before_sessions = before["sessions"]
            .as_array()
            .ok_or_else(|| QaError::new("before.sessions missing"))?;
        assert_eq!(after_sessions.len(), 2);
        for (index, session) in after_sessions.iter().enumerate() {
            assert!(
                session["released_at"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty()),
                "expected released_at, got {:?}",
                session["released_at"]
            );
            let mut normalized = session.clone();
            normalized["released_at"] = Value::Null;
            assert_eq!(normalized, before_sessions[index]);
        }
        assert_eq!(after["job_status"], "published");
        assert_eq!(
            self.db
                .sql(&format!(
                    "select count(*) from public.chat_members m join public.chat_rooms r on r.id=m.room_id where r.job_id={} and m.user_id={} and m.removed_at is null",
                    q(&fixture.job),
                    q(&fixture.who)
                ))
                .await?,
            "0"
        );
        Ok(())
    }

    async fn participant_room(
        &self,
        fixture: &Fixture,
        mode: &str,
    ) -> Result<ParticipantRoom, QaError> {
        let room = random_uuid();
        let run = self
            .db
            .sql(&format!(
                "select course_run_id from public.jobs where id={}",
                q(&fixture.job)
            ))
            .await?;
        assert!(
            ecma_regex_matches("^[0-9a-f-]{36}$", &run)?,
            "unexpected run id: {run}"
        );
        let organisation = random_uuid();
        self.db
            .sql(&format!(
                "insert into public.organisations(id,name) values({},'Fictional withdrawal course company');update public.course_runs set organisation_id={} where id={}",
                q(&organisation),
                q(&organisation),
                q(&run)
            ))
            .await?;
        self.db
            .actor_with_aal(
                &self.admin,
                "aal1",
                &format!(
                    "select public.set_company_premium({},true,0,{})",
                    q(&organisation),
                    q(&random_uuid())
                ),
            )
            .await?;
        self.db
            .sql(&format!(
                "insert into public.chat_rooms(id,kind,title,owner_id,course_run_id) values({},'participant_course','Fictional participant room',{},{});\n\
                 insert into public.chat_members(room_id,user_id) values({},{});",
                q(&room),
                q(&self.admin),
                q(&run),
                q(&room),
                q(&self.admin)
            ))
            .await?;
        if mode == "assignment" {
            self.db
                .sql(&format!(
                    "select private.participant_chat_assignment_grant({},{});",
                    q(&room),
                    q(&fixture.who)
                ))
                .await?;
        }
        self.db
            .sql(&format!(
                "insert into public.chat_members(room_id,user_id) values({},{});",
                q(&room),
                q(&fixture.who)
            ))
            .await?;
        Ok(ParticipantRoom {
            run,
            room,
            organisation,
        })
    }

    async fn link_participant(&self, organisation: &str) -> Result<(), QaError> {
        let account_id = self
            .db
            .sql(&format!(
                "select luminovia_user_id from public.profiles where id={}",
                q(&self.participant)
            ))
            .await?;
        self.db
            .actor(
                &self.admin,
                &format!(
                    "select public.request_company_participant_link(\n\
                     {},{},{})",
                    q(organisation),
                    q(&account_id),
                    q(&random_uuid())
                ),
            )
            .await?;
        let invitations = self
            .db
            .actor_json(
                &self.participant,
                "select public.my_company_participant_invitations()",
            )
            .await?;
        let current = invitations
            .as_array()
            .and_then(|arr| {
                arr.iter()
                    .find(|item| item["organisation_id"] == organisation)
            })
            .ok_or_else(|| QaError::new("expected participant invitation"))?;
        self.db
            .actor(
                &self.participant,
                &format!(
                    "select public.accept_company_participant_invitation(\n\
                     {},{},{})",
                    q(organisation),
                    current["version"],
                    q(&random_uuid())
                ),
            )
            .await?;
        Ok(())
    }

    async fn is_member(&self, room: &str, who: &str) -> Result<String, QaError> {
        self.db
            .sql(&format!(
                "select exists(select 1 from public.chat_members where room_id={} and user_id={} and removed_at is null)",
                q(room),
                q(who)
            ))
            .await
    }

    async fn barrier(&self, tag: &str, condition: &str, attempts: usize) -> Result<(), QaError> {
        for _ in 0..attempts {
            if self
                .db
                .sql(&format!(
                    "select exists(select 1 from pg_stat_activity where datname=current_database() and application_name={} and {condition})",
                    q(tag)
                ))
                .await?
                == "t"
            {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Err(QaError::new(
            "The actual withdrawal profile-lock barrier was not observed",
        ))
    }

    async fn revoke_while_queued(
        &self,
        who: &str,
        statement: &str,
        aal: &str,
    ) -> Result<(), QaError> {
        let revoke_tag = format!("withdrawal_revoke_{}", random_uuid().replace('-', ""));
        let write_tag = format!("withdrawal_write_{}", random_uuid().replace('-', ""));
        let revoker_db = self.db.clone();
        let revoker_admin = self.admin.clone();
        let revoker_who = who.to_owned();
        let revoker_tag_sql = revoke_tag.clone();
        let revoker = tokio::spawn(async move {
            revoker_db
                .actor_with_aal(
                    &revoker_admin,
                    "aal1",
                    &format!(
                        "set local application_name={};select public.set_account_roles({},array['guest']);select pg_sleep(2)",
                        q(&revoker_tag_sql),
                        q(&revoker_who)
                    ),
                )
                .await
        });

        let mut writer_handle: Option<tokio::task::JoinHandle<Result<String, QaError>>> = None;
        let res: Result<(), QaError> = async {
            self.barrier(&revoke_tag, "wait_event='PgSleep'", 100)
                .await?;
            let writer_db = self.db.clone();
            let writer_who = who.to_owned();
            let writer_aal = aal.to_owned();
            let writer_stmt = format!("set local application_name={};{}", q(&write_tag), statement);
            let writer = tokio::spawn(async move {
                writer_db
                    .actor_with_aal(&writer_who, &writer_aal, &writer_stmt)
                    .await
            });
            writer_handle = Some(writer);
            self.barrier(&write_tag, "wait_event_type='Lock'", 100)
                .await?;
            let w_handle = writer_handle.take().expect("writer handle present");
            let (revoker_res, writer_res) = tokio::join!(revoker, w_handle);
            let revoker_out = revoker_res.map_err(|e| QaError::new(e.to_string()))?;
            let writer_out = writer_res.map_err(|e| QaError::new(e.to_string()))?;
            revoker_out?;
            let err = writer_out.expect_err("expected queued writer rejection");
            assert!(err.matches("42501"), "{err}");
            Ok(())
        }
        .await;

        if let Some(w_handle) = writer_handle {
            let _ = w_handle.await;
        }
        let restore_role = if who == self.manager {
            "management"
        } else {
            "lecturer"
        };
        let restore_res = self
            .db
            .actor_with_aal(
                &self.admin,
                "aal1",
                &format!(
                    "select public.set_account_roles({},array[{}])",
                    q(who),
                    q(restore_role)
                ),
            )
            .await;
        res?;
        restore_res?;
        Ok(())
    }

    async fn propose(&self, fixture: &Fixture, who: &str) -> Result<String, QaError> {
        self.db
            .actor_with_aal(
                who,
                "aal1",
                &format!(
                    "select public.propose_job_substitution({},{},'Fictional complete replacement request',{})",
                    q(&fixture.claim),
                    q(&self.peer),
                    q(&random_uuid())
                ),
            )
            .await
    }

    async fn target_offer(&self, id: &str) -> Result<Value, QaError> {
        let offers = self
            .rpc(&self.peer, "job_substitutions", &[], "aal1")
            .await?;
        offers
            .as_array()
            .and_then(|arr| arr.iter().find(|offer| offer["id"] == id).cloned())
            .ok_or_else(|| QaError::new(format!("missing substitution offer {id}")))
    }

    async fn accept(&self, offer: &Value, key: &str) -> Result<Value, QaError> {
        let offer_id = offer["id"]
            .as_str()
            .ok_or_else(|| QaError::new("offer missing id"))?;
        let quote_hash = offer["quote_hash"]
            .as_str()
            .ok_or_else(|| QaError::new("offer missing quote_hash"))?;
        self.rpc(
            &self.peer,
            "respond_job_substitution",
            &[
                q(offer_id),
                "'accept'".to_owned(),
                q(quote_hash),
                q(key),
                "true".to_owned(),
            ],
            "aal1",
        )
        .await
    }

    async fn handover_snapshot(&self, fixture: &Fixture) -> Result<String, QaError> {
        self.db
            .sql(&format!(
                "select jsonb_build_object(\n\
                 'claims',(select jsonb_agg(to_jsonb(c) order by c.id) from public.job_claims c where c.job_id={}),\n\
                 'sessions',(select jsonb_agg(to_jsonb(s) order by s.id) from public.assignment_sessions s join public.job_claims c on c.id=s.claim_id where c.job_id={}),\n\
                 'directed',(select jsonb_agg(to_jsonb(o) order by o.id) from private.job_substitutions o where o.job_id={}),\n\
                 'marketplace',(select jsonb_agg(to_jsonb(o) order by o.id) from private.replacement_offers o where o.original_claim_id={}),\n\
                 'ledger',(select jsonb_agg(to_jsonb(l) order by l.claim_id) from private.claim_revenue_ledger l where l.job_id={}))",
                q(&fixture.job),
                q(&fixture.job),
                q(&fixture.job),
                q(&fixture.claim),
                q(&fixture.job)
            ))
            .await
    }

    async fn request_market(&self, fixture: &Fixture, who: &str) -> Result<String, QaError> {
        self.db
            .actor_with_aal(
                who,
                "aal1",
                &format!(
                    "select public.request_replacement({},'Fictional marketplace replacement','open','{{}}',false,{})",
                    q(&fixture.claim),
                    q(&random_uuid())
                ),
            )
            .await
    }

    async fn market_offer(&self, id: &str) -> Result<Value, QaError> {
        let offers = self
            .rpc(&self.peer, "replacement_marketplace", &[], "aal1")
            .await?;
        offers
            .as_array()
            .and_then(|arr| arr.iter().find(|offer| offer["id"] == id).cloned())
            .ok_or_else(|| QaError::new(format!("missing marketplace offer {id}")))
    }

    async fn take_market(&self, offer: &Value) -> Result<Value, QaError> {
        let id = offer["id"]
            .as_str()
            .ok_or_else(|| QaError::new("market offer missing id"))?;
        let version = offer["version"].to_string();
        let terms_version = offer["quote"]["terms_version"].to_string();
        self.rpc(
            &self.peer,
            "claim_replacement",
            &[q(id), version, terms_version, q(&random_uuid())],
            "aal1",
        )
        .await
    }

    async fn desk(
        &self,
        who: &str,
        history: bool,
        cursor: Option<&Value>,
    ) -> Result<Value, QaError> {
        let mut args = vec![history.to_string()];
        if let Some(c) = cursor {
            let at = c["at"]
                .as_str()
                .ok_or_else(|| QaError::new("cursor missing at"))?;
            let id = c["id"]
                .as_str()
                .ok_or_else(|| QaError::new("cursor missing id"))?;
            args.push(q(at));
            args.push(q(id));
        }
        self.rpc(who, "assignment_withdrawal_cases", &args, "aal1")
            .await
    }
}

fn assert_short_notice_rejection(err: &QaError) -> Result<(), QaError> {
    assert!(
        ecma_regex_matches(r"22023:[^\n]*Short-notice withdrawal", &err.message)?,
        "expected Short-notice withdrawal error, got: {err}"
    );
    Ok(())
}

async fn create_plpgsql_check_extension(db: &TestDatabase) -> Result<(), QaError> {
    let has_url = std::env::var("PORTAL_TEST_DATABASE_URL")
        .ok()
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .is_some_and(|s| !s.trim().is_empty());
    if has_url {
        db.sql("create extension plpgsql_check with schema extensions")
            .await?;
        return Ok(());
    }
    let mut child = Command::new("docker")
        .args([
            "exec",
            db.container(),
            "psql",
            "-U",
            "supabase_admin",
            "-d",
            db.database(),
            "-X",
            "-qAt",
            "-v",
            "ON_ERROR_STOP=1",
            "-c",
            "create extension plpgsql_check with schema extensions",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| QaError::new("Failed to open docker stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| QaError::new("Failed to open docker stderr"))?;
    let (out_res, err_res, status_res) =
        tokio::join!(collect_utf8(stdout), collect_utf8(stderr), child.wait());
    let status = status_res?;
    let out = out_res?;
    let err = err_res?;
    if !status.success() {
        let msg = if !err.trim().is_empty() { err } else { out };
        return Err(QaError::new(msg));
    }
    Ok(())
}

#[tokio::test]
async fn db_claim_withdrawal() {
    if !crate::qa::require_portal_test_mode("db_claim_withdrawal") {
        return;
    }

    with_default_test_database("claim_withdrawal", |db| async move {
        let admin = random_uuid();
        let manager = random_uuid();
        let teacher = random_uuid();
        let peer = random_uuid();
        let participant = random_uuid();
        let manager_teacher = random_uuid();

        let users_sql = [
            &admin,
            &manager,
            &teacher,
            &peer,
            &participant,
            &manager_teacher,
        ]
        .into_iter()
        .map(|id| format!("({},{},now())", q(id), q(&format!("{id}@example.invalid"))))
        .collect::<Vec<_>>()
        .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email,email_confirmed_at) values {users_sql};\n\
             insert into public.user_roles(user_id,role) values({admin_q},'admin'),({manager_q},'management'),({teacher_q},'lecturer'),({peer_q},'lecturer'),({participant_q},'participant'),({mt_q},'management'),({mt_q},'lecturer');",
            admin_q = q(&admin),
            manager_q = q(&manager),
            teacher_q = q(&teacher),
            peer_q = q(&peer),
            participant_q = q(&participant),
            mt_q = q(&manager_teacher),
        ))
        .await?;

        takeover_lecturer_fixtures(&db, &[&teacher, &peer, &manager_teacher], true).await?;
        db.actor_with_aal(
            &admin,
            "aal1",
            "select public.configure_compensation_policy(31,73,0)",
        )
        .await?;

        let h = Arc::new(Harness {
            db: db.clone(),
            admin,
            manager,
            teacher,
            peer,
            participant,
            manager_teacher,
            sequence: AtomicI64::new(0),
        });

        let mut checks = 0_usize;
        async fn run_check<F, Fut>(checks: &mut usize, name: &str, f: F) -> Result<(), QaError>
        where
            F: FnOnce() -> Fut,
            Fut: Future<Output = Result<(), QaError>>,
        {
            f().await?;
            *checks += 1;
            println!("PASS {name}");
            Ok(())
        }

        run_check(
            &mut checks,
            "Only own assignments or current managers expose withdrawal reasons and capabilities",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let own = h.list(&h.teacher, Some(&fixture.job), "aal1").await?;
                assert_eq!(own["claims"][0]["requires_approval"], true);
                assert_eq!(own["claims"][0]["can_withdraw"], true);
                assert_eq!(own["can_review"], false);
                assert_eq!(
                    h.list(&h.manager, Some(&fixture.job), "aal1").await?["can_review"],
                    true
                );
                let hidden = h.list(&h.peer, Some(&fixture.job), "aal1").await?;
                assert_eq!(hidden["items"], json!([]));
                assert_eq!(hidden["claims"], json!([]));
                assert_eq!(hidden["can_review"], false);

                let err = h
                    .list(&h.participant, Some(&fixture.job), "aal1")
                    .await
                    .expect_err("expected Authentication required");
                assert!(err.matches("Authentication required"), "{err}");

                for table in ["assignment_withdrawals", "assignment_withdrawal_commands"] {
                    let err = h
                        .db
                        .actor(&h.teacher, &format!("select * from private.{table}"))
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                }
                let err = h
                    .db
                    .actor(
                        &h.teacher,
                        &format!(
                            "select private.cancel_job_assignment_immediate({},'Fictional bypass attempt',{})",
                            q(&fixture.claim),
                            q(&random_uuid())
                        ),
                    )
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                for name in [
                    "assignment_withdrawals(uuid)",
                    "request_assignment_withdrawal(uuid,text,uuid)",
                    "review_assignment_withdrawal(uuid,boolean,text,uuid)",
                ] {
                    assert_eq!(
                        h.db
                            .sql(&format!(
                                "select has_function_privilege('anon',{},'execute')",
                                q(&format!("public.{name}"))
                            ))
                            .await?,
                        "f"
                    );
                }
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Strict PostgreSQL diagnostics validate all new withdrawal routines and trigger",
            || async {
                create_plpgsql_check_extension(&h.db).await?;
                for signature in [
                    "private.cancel_job_assignment(uuid,text,uuid)",
                    "private.assignment_withdrawals(uuid)",
                    "private.request_assignment_withdrawal(uuid,text,uuid)",
                    "private.review_assignment_withdrawal(uuid,boolean,text,uuid)",
                    "private.job_lifecycle(uuid)",
                    "private.notification_target_before_finance_inbox(text,uuid)",
                    "private.check_substitution_claim(uuid)",
                    "private.respond_job_substitution(uuid,text,text,uuid,boolean)",
                    "private.request_replacement(uuid,text,text,uuid[],boolean,uuid)",
                    "private.claim_replacement(uuid,integer,integer,uuid)",
                    "private.replacement_assignments()",
                    "private.participant_chat_assignment_grant(uuid,uuid)",
                    "private.participant_chat_assignment_release(uuid,uuid,uuid)",
                    "private.resolve_participant_chat_origin(uuid,uuid,boolean)",
                    "private.manage_chat_member(uuid,uuid,boolean)",
                    "private.create_chat_group(text,uuid[],text,uuid)",
                    "private.manage_course_enrolment(uuid,uuid,text)",
                    "private.cancel_job_assignment_immediate(uuid,text,uuid)",
                ] {
                    let diag = h
                        .db
                        .sql_json(&format!(
                            "select coalesce(jsonb_agg(to_jsonb(t)),'[]'::jsonb) from extensions.plpgsql_check_function_tb({}::regprocedure)t",
                            q(signature)
                        ))
                        .await?;
                    assert_eq!(diag, json!([]), "{signature}");
                }
                let trigger_diag = h
                    .db
                    .sql_json("select coalesce(jsonb_agg(to_jsonb(t)),'[]'::jsonb) from extensions.plpgsql_check_function_tb('private.supersede_assignment_withdrawals()'::regprocedure,'public.job_claims'::regclass)t")
                    .await?;
                assert_eq!(trigger_diag, json!([]));
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Seven-day-or-more withdrawal releases the entire block and preserves accepted snapshots",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let before = h.snapshot(&fixture).await?;
                assert_eq!(
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["claims"][0]
                        ["requires_approval"],
                    false
                );
                let key = random_uuid();
                let result = h.request(&fixture, "", &key).await?;
                assert_eq!(result["status"], "withdrawn");
                h.assert_released(&fixture, &before).await?;
                assert_eq!(h.request(&fixture, "", &key).await?, result);
                let err = h
                    .request(&fixture, "Changed retry reason", &key)
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                assert_eq!(
                    h.db
                        .sql(&format!(
                            "select count(*) from public.claim_events where claim_id={} and event_type='cancelled'",
                            q(&fixture.claim)
                        ))
                        .await?,
                    "1"
                );
                assert_eq!(
                    h.db
                        .sql(&format!(
                            "select count(*) from public.notifications where resource_id={} and kind='claim_cancelled'",
                            q(&fixture.claim)
                        ))
                        .await?,
                    "1"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Unknown legacy participant access blocks withdrawal atomically until an authorised room manager explicitly resolves it",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let pr = h.participant_room(&fixture, "legacy").await?;
                let before = h.snapshot(&fixture).await?;
                let err = h
                    .request(&fixture, "", &random_uuid())
                    .await
                    .expect_err("expected PZ002");
                assert!(err.matches("PZ002"), "{err}");
                assert_eq!(h.snapshot(&fixture).await?, before);
                assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "t");
                let err = h
                    .db
                    .actor(
                        &h.peer,
                        &format!(
                            "select public.manage_chat_member({},{},false)",
                            q(&pr.room),
                            q(&h.teacher)
                        ),
                    )
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                h.db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.manage_chat_member({},{},false)",
                            q(&pr.room),
                            q(&h.teacher)
                        ),
                    )
                    .await?;
                assert_eq!(
                    h.request(&fixture, "", &random_uuid()).await?["status"],
                    "withdrawn"
                );
                assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "t");
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "A manager can resolve unknown access as assignment-only without granting independent membership",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let pr = h.participant_room(&fixture, "legacy").await?;
                let err = h
                    .db
                    .actor(
                        &h.peer,
                        &format!(
                            "select public.resolve_participant_chat_origin({},{},false)",
                            q(&pr.room),
                            q(&h.teacher)
                        ),
                    )
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                h.db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.resolve_participant_chat_origin({},{},false)",
                            q(&pr.room),
                            q(&h.teacher)
                        ),
                    )
                    .await?;
                assert_eq!(
                    h.request(&fixture, "", &random_uuid()).await?["status"],
                    "withdrawn"
                );
                assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "f");
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Assignment-only participant access is removed atomically while explicit grants remain",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let pr = h.participant_room(&fixture, "assignment").await?;
                assert_eq!(
                    h.request(&fixture, "", &random_uuid()).await?["status"],
                    "withdrawn"
                );
                assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "f");
                let manual = h.create(10, &h.teacher).await?;
                let second = h.participant_room(&manual, "assignment").await?;
                h.db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.manage_chat_member({},{},false)",
                            q(&second.room),
                            q(&h.teacher)
                        ),
                    )
                    .await?;
                assert_eq!(
                    h.request(&manual, "", &random_uuid()).await?["status"],
                    "withdrawn"
                );
                assert_eq!(h.is_member(&second.room, &h.teacher).await?, "t");
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Withdrawal preserves historical enrolment provenance without preserving the former lecturer's chat access",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let pr = h.participant_room(&fixture, "assignment").await?;
                h.db
                    .sql(&format!(
                        "insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by) values({},{},'enrolled',{})",
                        q(&pr.run),
                        q(&h.teacher),
                        q(&h.admin)
                    ))
                    .await?;
                assert_eq!(
                    h.request(&fixture, "", &random_uuid()).await?["status"],
                    "withdrawn"
                );
                assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "t");
                h.db
                    .sql(&format!(
                        "insert into public.user_roles(user_id,role) values({},'participant')",
                        q(&h.teacher)
                    ))
                    .await?;
                let err = h
                    .db
                    .actor(
                        &h.admin,
                        &format!(
                            "select public.manage_course_enrolment({},{},'removed')",
                            q(&pr.run),
                            q(&h.teacher)
                        ),
                    )
                    .await
                    .expect_err("expected Active company participant required");
                assert!(err.matches("Active company participant required"), "{err}");
                h.db
                    .sql(&format!(
                        "delete from public.user_roles where user_id={} and role='participant'",
                        q(&h.teacher)
                    ))
                    .await?;
                assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "t");
                assert_eq!(
                    h.db
                        .actor(
                            &h.teacher,
                            &format!("select private.can_access_chat_room({})", q(&pr.room))
                        )
                        .await?,
                    "f"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "A second confirmed course assignment preserves participant access until its own release",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let pr = h.participant_room(&fixture, "assignment").await?;
                let other_job = random_uuid();
                let other_claim = random_uuid();
                h.db
                    .sql(&format!(
                        "insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, currency, rate_unit, total_amount, terms)\n\
                         values ({}, {}, 'Fictional second assignment', 'Fictional academy', 'online', 'published', 100, 'EUR', 'per_day', 100, 'Fictional terms');\n\
                         insert into public.job_claims(id, job_id, lecturer_id, idempotency_key, amount, currency, rate_unit, total_amount, terms, terms_version)\n\
                         values ({}, {}, {}, {}, 100, 'EUR', 'per_day', 100, 'Fictional terms', 1);\n\
                         insert into public.assignment_sessions(claim_id, lecturer_id, starts_at, ends_at)\n\
                         values ({}, {}, now() + interval '40 days', now() + interval '40 days 1 hour');",
                        q(&other_job),
                        q(&pr.run),
                        q(&other_claim),
                        q(&other_job),
                        q(&h.teacher),
                        q(&random_uuid()),
                        q(&other_claim),
                        q(&h.teacher),
                    ))
                    .await?;
                assert_eq!(
                    h.request(&fixture, "", &random_uuid()).await?["status"],
                    "withdrawn"
                );
                assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "t");
                let second_fixture = Fixture {
                    job: other_job,
                    claim: other_claim,
                    who: h.teacher.clone(),
                };
                assert_eq!(
                    h.request(&second_fixture, "", &random_uuid()).await?["status"],
                    "withdrawn"
                );
                assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "f");
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Removing a legacy learner enrolment revokes live access and preserves unresolved membership provenance",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let pr = h.participant_room(&fixture, "legacy").await?;
                h.link_participant(&pr.organisation).await?;
                h.db
                    .sql(&format!(
                        "insert into public.chat_members(room_id,user_id) values({},{});\n\
                         insert into public.course_enrolments(course_run_id,user_id,status,enrolled_by) values({},{},'enrolled',{});",
                        q(&pr.room),
                        q(&h.participant),
                        q(&pr.run),
                        q(&h.participant),
                        q(&h.admin),
                    ))
                    .await?;
                let can_enter_stmt = format!("select private.can_access_chat_room({})", q(&pr.room));
                assert_eq!(h.db.actor(&h.participant, &can_enter_stmt).await?, "t");
                h.db
                    .actor(
                        &h.admin,
                        &format!(
                            "select public.manage_course_enrolment({},{},'removed')",
                            q(&pr.run),
                            q(&h.participant)
                        ),
                    )
                    .await?;
                assert_eq!(
                    h.db
                        .sql(&format!(
                            "select status from public.course_enrolments where course_run_id={} and user_id={}",
                            q(&pr.run),
                            q(&h.participant)
                        ))
                        .await?,
                    "removed"
                );
                assert_eq!(h.is_member(&pr.room, &h.participant).await?, "t");
                assert_eq!(h.db.actor(&h.participant, &can_enter_stmt).await?, "f");
                h.db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.resolve_participant_chat_origin({},{},true)",
                            q(&pr.room),
                            q(&h.participant)
                        ),
                    )
                    .await?;
                assert_eq!(h.is_member(&pr.room, &h.participant).await?, "t");
                assert_eq!(h.db.actor(&h.participant, &can_enter_stmt).await?, "f");
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "The notice window uses 168 elapsed hours at the first session, across the seven-day boundary",
            || async {
                for (seconds, expected) in [(60_i64, "withdrawn"), (-60_i64, "pending")] {
                    let fixture = h.create(8, &h.teacher).await?;
                    h.db
                        .sql(&format!(
                            "update public.assignment_sessions set starts_at=starts_at+shift.delta,ends_at=ends_at+shift.delta\n\
                             from(select clock_timestamp()+interval '168 hours'+{seconds}*interval '1 second'-min(starts_at) delta from public.assignment_sessions where claim_id={})shift where claim_id={}",
                            q(&fixture.claim),
                            q(&fixture.claim),
                        ))
                        .await?;
                    let current = h.list(&h.teacher, Some(&fixture.job), "aal1").await?;
                    assert_eq!(current["claims"][0]["requires_approval"], seconds < 0);
                    assert_eq!(
                        h.request(&fixture, "Fictional scheduling conflict", &random_uuid())
                            .await?["status"],
                        expected
                    );
                }
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Under seven days requires a bounded reason and pending requests retain all allocations and access",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let before = h.snapshot(&fixture).await?;
                let long_reason = "x".repeat(1001);
                for reason in ["", "  ", "no", long_reason.as_str()] {
                    let err = h
                        .request(&fixture, reason, &random_uuid())
                        .await
                        .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");
                }
                assert_eq!(h.snapshot(&fixture).await?, before);
                let result = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                assert_eq!(result["status"], "pending");
                assert_eq!(h.snapshot(&fixture).await?, before);
                assert_eq!(
                    h.db
                        .sql("select count(*) from public.audit_events where details::text like '%Fictional scheduling conflict%'")
                        .await?,
                    "0",
                    "Potentially sensitive application text stays outside public audit details"
                );
                let own = h.list(&h.teacher, Some(&fixture.job), "aal1").await?;
                assert_eq!(own["claims"][0]["can_withdraw"], false);
                assert_eq!(own["items"][0]["id"], result["id"]);
                assert_eq!(
                    own["items"][0]["reason"],
                    "Fictional scheduling conflict"
                );
                assert_eq!(own["items"][0]["can_review"], false);
                assert_eq!(
                    h.list(&h.manager, Some(&fixture.job), "aal1").await?["items"][0]["can_review"],
                    true
                );
                assert_eq!(
                    h.list(&h.peer, None, "aal1").await?["items"]
                        .as_array()
                        .expect("peer items")
                        .len(),
                    0
                );
                let job_href = format!("/jobs/{}", fixture.job);
                for who in [&h.admin, &h.manager, &h.teacher] {
                    let inbox = h.rpc(who, "notification_inbox", &[], "aal1").await?;
                    assert!(
                        inbox["items"]
                            .as_array()
                            .expect("inbox items")
                            .iter()
                            .any(|item| {
                                item["kind"] == "assignment_withdrawal_requested"
                                    && item["href"] == job_href
                            })
                    );
                }
                let peer_inbox = h.rpc(&h.peer, "notification_inbox", &[], "aal1").await?;
                assert_eq!(
                    peer_inbox["items"]
                        .as_array()
                        .expect("peer inbox items")
                        .iter()
                        .filter(|item| item["href"] == job_href)
                        .count(),
                    0
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Legacy direct cancellation and forged peer requests cannot bypass the short-notice decision",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let before = h.snapshot(&fixture).await?;
                let err = h
                    .cancel(&fixture, &fixture.who, "aal1")
                    .await
                    .expect_err("expected 22023|42501");
                assert!(err.matches("22023") || err.matches("42501"), "{err}");

                let peer_forged = Fixture {
                    who: h.peer.clone(),
                    ..fixture.clone()
                };
                let err = h
                    .request(&peer_forged, "Fictional scheduling conflict", &random_uuid())
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                let part_forged = Fixture {
                    who: h.participant.clone(),
                    ..fixture.clone()
                };
                let err = h
                    .request(&part_forged, "Fictional scheduling conflict", &random_uuid())
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                assert_eq!(h.snapshot(&fixture).await?, before);

                let manager_fixture = h.create(3, &h.manager_teacher).await?;
                let err = h
                    .cancel(&manager_fixture, &h.manager_teacher, "aal1")
                    .await
                    .expect_err("expected 22023|42501");
                assert!(err.matches("22023") || err.matches("42501"), "{err}");

                let result = h
                    .request(
                        &manager_fixture,
                        "Fictional scheduling conflict",
                        &random_uuid(),
                    )
                    .await?;
                let result_id = result["id"].as_str().expect("result id");
                let err = h
                    .review(
                        result_id,
                        true,
                        &h.manager_teacher,
                        &random_uuid(),
                        "Fictional management decision",
                        "aal1",
                    )
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");
                assert_eq!(h.snapshot(&manager_fixture).await?["claim"]["status"], "confirmed");
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Management rejection leaves the complete assignment binding and sends one durable receipt",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let before = h.snapshot(&fixture).await?;
                let result = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                let result_id = result["id"].as_str().expect("result id");
                let key = random_uuid();
                let long_reason = "x".repeat(1001);
                for invalid_reason in ["", "no", long_reason.as_str()] {
                    let err = h
                        .review(
                            result_id,
                            false,
                            &h.manager,
                            &random_uuid(),
                            invalid_reason,
                            "aal1",
                        )
                        .await
                        .expect_err("expected 22023");
                    assert!(err.matches("22023"), "{err}");
                }
                let rejected = h
                    .review(
                        result_id,
                        false,
                        &h.manager,
                        &key,
                        "Fictional management decision",
                        "aal1",
                    )
                    .await?;
                assert_eq!(rejected["status"], "rejected");
                assert_eq!(
                    h.review(
                        result_id,
                        false,
                        &h.manager,
                        &key,
                        "Fictional management decision",
                        "aal1",
                    )
                    .await?,
                    rejected
                );
                let err = h
                    .review(
                        result_id,
                        true,
                        &h.manager,
                        &key,
                        "Fictional management decision",
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                assert_eq!(h.snapshot(&fixture).await?, before);
                let own = h.list(&h.teacher, Some(&fixture.job), "aal1").await?;
                assert_eq!(
                    own["items"][0]["review_reason"],
                    "Fictional management decision"
                );
                assert_eq!(own["items"][0]["status"], "rejected");
                assert_eq!(own["claims"][0]["can_withdraw"], true);
                let job_href = format!("/jobs/{}", fixture.job);
                assert_eq!(
                    h.rpc(&h.teacher, "notification_inbox", &[], "aal1").await?["items"]
                        .as_array()
                        .expect("teacher inbox items")
                        .iter()
                        .filter(|item| {
                            item["href"] == job_href
                                && item["kind"] == "assignment_withdrawal_rejected"
                        })
                        .count(),
                    1
                );
                assert_eq!(
                    h.request(&fixture, "Fictional new circumstances", &random_uuid())
                        .await?["status"],
                    "pending"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Administration approval is atomic and releases every session once with immutable money and terms",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let before = h.snapshot(&fixture).await?;
                let result = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                let result_id = result["id"].as_str().expect("result id");
                let key = random_uuid();
                let approved = h
                    .review(
                        result_id,
                        true,
                        &h.admin,
                        &key,
                        "Fictional management decision",
                        "aal1",
                    )
                    .await?;
                assert_eq!(approved["status"], "approved");
                assert_eq!(
                    h.review(
                        result_id,
                        true,
                        &h.admin,
                        &key,
                        "Fictional management decision",
                        "aal1",
                    )
                    .await?,
                    approved
                );
                h.assert_released(&fixture, &before).await?;
                assert_eq!(
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["items"][0]["can_review"],
                    false
                );
                let job_href = format!("/jobs/{}", fixture.job);
                assert_eq!(
                    h.rpc(&h.teacher, "notification_inbox", &[], "aal1").await?["items"]
                        .as_array()
                        .expect("teacher inbox items")
                        .iter()
                        .filter(|item| {
                            item["href"] == job_href
                                && item["kind"] == "assignment_withdrawal_approved"
                        })
                        .count(),
                    1
                );
                assert_eq!(
                    h.db
                        .sql(&format!(
                            "select count(*) from public.claim_events where claim_id={} and event_type='cancelled'",
                            q(&fixture.claim)
                        ))
                        .await?,
                    "1"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Request retries converge; competing approval/rejection commits exactly one decision",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let key = random_uuid();
                let mut set = JoinSet::new();
                for _ in 0..8 {
                    let h_clone = h.clone();
                    let fix_clone = fixture.clone();
                    let key_clone = key.clone();
                    set.spawn(async move {
                        h_clone
                            .request(&fix_clone, "Fictional concurrent retry", &key_clone)
                            .await
                    });
                }
                let mut attempts = Vec::with_capacity(8);
                while let Some(res) = set.join_next().await {
                    let val = res.map_err(|e| QaError::new(e.to_string()))??;
                    attempts.push(val);
                }
                let unique_ids: HashSet<&str> = attempts
                    .iter()
                    .map(|item| item["id"].as_str().expect("attempt id"))
                    .collect();
                assert_eq!(unique_ids.len(), 1);
                assert_eq!(
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["items"]
                        .as_array()
                        .expect("items")
                        .len(),
                    1
                );
                let result_id = attempts[0]["id"].as_str().expect("result id");
                let key_a = random_uuid();
                let key_b = random_uuid();
                let (r1, r2) = tokio::join!(
                    h.review(
                        result_id,
                        true,
                        &h.admin,
                        &key_a,
                        "Fictional management decision",
                        "aal1",
                    ),
                    h.review(
                        result_id,
                        false,
                        &h.manager,
                        &key_b,
                        "Fictional management decision",
                        "aal1",
                    ),
                );
                let fulfilled_count = [r1, r2].into_iter().filter(|r| r.is_ok()).count();
                assert_eq!(fulfilled_count, 1);
                let final_item =
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["items"][0].clone();
                let final_status = final_item["status"].as_str().expect("final status");
                assert!(matches!(final_status, "approved" | "rejected"));
                assert_eq!(
                    h.snapshot(&fixture).await?["claim"]["status"],
                    if final_status == "approved" {
                        "cancelled"
                    } else {
                        "confirmed"
                    }
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "permission, current role and requester boundaries remain authoritative for every review",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let result = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                let result_id = result["id"].as_str().expect("result id");
                let before = h.snapshot(&fixture).await?;
                for who in [&h.teacher, &h.peer, &h.participant] {
                    let err = h
                        .review(
                            result_id,
                            true,
                            who,
                            &random_uuid(),
                            "Fictional management decision",
                            "aal1",
                        )
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                }
                h.db
                    .sql(&format!(
                        "delete from public.user_roles where user_id={} and role='management'",
                        q(&h.manager)
                    ))
                    .await?;
                let try_res: Result<(), QaError> = async {
                    let err = h
                        .review(
                            result_id,
                            true,
                            &h.manager,
                            &random_uuid(),
                            "Fictional management decision",
                            "aal1",
                        )
                        .await
                        .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                    assert_eq!(h.snapshot(&fixture).await?, before);
                    assert_eq!(
                        h.list(&h.teacher, Some(&fixture.job), "aal1").await?["items"][0]["status"],
                        "pending"
                    );
                    Ok(())
                }
                .await;
                let restore_res = h
                    .db
                    .sql(&format!(
                        "insert into public.user_roles(user_id,role) values({},'management')",
                        q(&h.manager)
                    ))
                    .await;
                try_res?;
                restore_res?;
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "A real concurrent claim serializes enrolment and manual membership removal",
            || async {
                for mode in ["enrolment", "manual"] {
                    let fixture = h.create(10, &h.teacher).await?;
                    let pr = h.participant_room(&fixture, "assignment").await?;
                    if mode == "enrolment" {
                        h.link_participant(&pr.organisation).await?;
                        h.db
                            .actor(
                                &h.admin,
                                &format!(
                                    "select public.manage_course_enrolment({},{},'enrolled')",
                                    q(&pr.run),
                                    q(&h.participant)
                                ),
                            )
                            .await?;
                    } else {
                        h.db
                            .actor_with_aal(
                                &h.admin,
                                "aal1",
                                &format!(
                                    "select public.manage_chat_member({},{},false)",
                                    q(&pr.room),
                                    q(&h.teacher)
                                ),
                            )
                            .await?;
                    }
                    assert_eq!(
                        h.request(&fixture, "", &random_uuid()).await?["status"],
                        "withdrawn"
                    );
                    assert_eq!(
                        h.is_member(&pr.room, &h.teacher).await?,
                        if mode == "enrolment" { "f" } else { "t" }
                    );
                    let next_job = random_uuid();
                    let starts_offset = if mode == "enrolment" {
                        "interval '80 days'"
                    } else {
                        "interval '100 days'"
                    };
                    let ends_offset = if mode == "enrolment" {
                        "interval '80 days 1 hour'"
                    } else {
                        "interval '100 days 1 hour'"
                    };
                    h.db
                        .sql(&format!(
                            "insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,status,amount,currency,rate_unit,total_amount,terms)\n\
                             values({},{},'Fictional simultaneous claim','Fictional academy','online','published',100,'EUR','per_day',100,'Fictional terms');\n\
                             insert into public.job_sessions(job_id,starts_at,ends_at) values({},now()+{starts_offset},now()+{ends_offset});",
                            q(&next_job),
                            q(&pr.run),
                            q(&next_job),
                        ))
                        .await?;
                    let claim_tag = format!("origin_claim_{}", random_uuid().replace('-', ""));
                    let remove_tag = format!("origin_remove_{}", random_uuid().replace('-', ""));
                    let claim_key = random_uuid();

                    let claim_db = h.db.clone();
                    let claim_teacher = h.teacher.clone();
                    let claim_stmt = format!(
                        "set local application_name={};select public.claim_job({},{},1);select pg_sleep(2)",
                        q(&claim_tag),
                        q(&next_job),
                        q(&claim_key)
                    );
                    let claiming =
                        tokio::spawn(async move { claim_db.actor(&claim_teacher, &claim_stmt).await });

                    let mut removing_handle: Option<tokio::task::JoinHandle<Result<String, QaError>>> =
                        None;
                    let try_res: Result<(), QaError> = async {
                        h.barrier(&claim_tag, "wait_event='PgSleep'", 100).await?;
                        let statement = if mode == "enrolment" {
                            format!(
                                "select public.manage_course_enrolment({},{},'removed')",
                                q(&pr.run),
                                q(&h.participant)
                            )
                        } else {
                            format!(
                                "select public.manage_chat_member({},{},true)",
                                q(&pr.room),
                                q(&h.teacher)
                            )
                        };
                        let rem_db = h.db.clone();
                        let rem_admin = h.admin.clone();
                        let rem_stmt =
                            format!("set local application_name={};{}", q(&remove_tag), statement);
                        let removing = tokio::spawn(async move {
                            rem_db.actor_with_aal(&rem_admin, "aal1", &rem_stmt).await
                        });
                        removing_handle = Some(removing);

                        h.barrier(&remove_tag, "wait_event_type='Lock'", 100).await?;
                        let r_handle = removing_handle.take().expect("removing handle");
                        let (claimed_join, removed_join) = tokio::join!(claiming, r_handle);
                        let claimed_res = claimed_join.map_err(|e| QaError::new(e.to_string()))?;
                        let removed_res = removed_join.map_err(|e| QaError::new(e.to_string()))?;

                        let claimed_val = claimed_res?;
                        assert!(
                            ecma_regex_matches(r#""status": "confirmed""#, &claimed_val)?,
                            "expected confirmed claim status in {claimed_val}"
                        );
                        if mode == "enrolment" {
                            removed_res?;
                        } else {
                            let err = removed_res.expect_err("expected 22023");
                            assert!(err.matches("22023"), "{err}");
                        }

                        assert_eq!(h.is_member(&pr.room, &h.teacher).await?, "t");
                        assert_eq!(
                            h.db
                                .actor(
                                    &h.teacher,
                                    &format!(
                                        "select private.can_access_chat_room({})",
                                        q(&pr.room)
                                    )
                                )
                                .await?,
                            "t"
                        );
                        assert_eq!(
                            h.db
                                .sql(&format!(
                                    "select assignment from private.participant_chat_origins where room_id={} and user_id={}",
                                    q(&pr.room),
                                    q(&h.teacher)
                                ))
                                .await?,
                            "t"
                        );

                        let joined_sql = format!(
                            "select joined_at from public.chat_members where room_id={} and user_id={}",
                            q(&pr.room),
                            q(&h.teacher)
                        );
                        let first_join = h.db.sql(&joined_sql).await?;
                        let first_line = claimed_val.lines().next().unwrap_or("");
                        let first_receipt: Value = serde_json::from_str(first_line)?;
                        assert_eq!(
                            h.rpc(
                                &h.teacher,
                                "claim_job",
                                &[q(&next_job), q(&claim_key), "1".to_owned()],
                                "aal1",
                            )
                            .await?,
                            first_receipt
                        );
                        assert_eq!(h.db.sql(&joined_sql).await?, first_join);
                        if mode == "enrolment" {
                            assert_eq!(
                                h.db
                                    .actor(
                                        &h.participant,
                                        &format!(
                                            "select private.can_access_chat_room({})",
                                            q(&pr.room)
                                        )
                                    )
                                    .await?,
                                "f"
                            );
                        }
                        Ok(())
                    }
                    .await;

                    if let Some(r_handle) = removing_handle {
                        let _ = r_handle.await;
                    }
                    try_res?;
                }
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Queued lecturer withdrawal rechecks committed role revocation after the profile lock",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let before = h.snapshot(&fixture).await?;
                h.revoke_while_queued(
                    &h.teacher,
                    &format!(
                        "select public.request_assignment_withdrawal({},'Fictional queued request',{})",
                        q(&fixture.claim),
                        q(&random_uuid())
                    ),
                    "aal1",
                )
                .await?;
                assert_eq!(h.snapshot(&fixture).await?, before);
                assert_eq!(
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["items"],
                    json!([])
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Queued management review rechecks committed role revocation after the profile lock",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let pending = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                let pending_id = pending["id"].as_str().expect("pending id");
                let before = h.snapshot(&fixture).await?;
                h.revoke_while_queued(
                    &h.manager,
                    &format!(
                        "select public.review_assignment_withdrawal({},true,'Fictional queued decision',{})",
                        q(pending_id),
                        q(&random_uuid())
                    ),
                    "aal1",
                )
                .await?;
                assert_eq!(h.snapshot(&fixture).await?, before);
                assert_eq!(
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["items"][0]["status"],
                    "pending"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Administrative cancellation closes a pending application and prevents a stale later decision",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let pending = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                let pending_id = pending["id"].as_str().expect("pending id");
                let before = h.snapshot(&fixture).await?;
                h.cancel(&fixture, &h.admin, "aal1").await?;
                h.assert_released(&fixture, &before).await?;
                assert_eq!(
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["items"][0]["status"],
                    "superseded"
                );
                assert_eq!(
                    h.list(&h.manager, Some(&fixture.job), "aal1").await?["items"][0]["can_review"],
                    false
                );
                let err = h
                    .review(
                        pending_id,
                        true,
                        &h.manager,
                        &random_uuid(),
                        "Fictional management decision",
                        "aal1",
                    )
                    .await
                    .expect_err("expected 40001");
                assert!(err.matches("40001"), "{err}");
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Started work cannot create or approve a withdrawal and never partially releases a block",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let pending = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                let pending_id = pending["id"].as_str().expect("pending id");
                h.db
                    .sql(&format!(
                        "update public.assignment_sessions set starts_at=starts_at-interval '10 days',ends_at=ends_at-interval '10 days' where claim_id={}",
                        q(&fixture.claim)
                    ))
                    .await?;
                let before = h.snapshot(&fixture).await?;
                let err = h
                    .review(
                        pending_id,
                        true,
                        &h.manager,
                        &random_uuid(),
                        "Fictional management decision",
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                let err = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                assert_eq!(h.snapshot(&fixture).await?, before);
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Invoiced work blocks release even after the original short-notice application was submitted",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let pending = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                let pending_id = pending["id"].as_str().expect("pending id");
                let document = random_uuid();
                let version = random_uuid();
                let key = random_uuid();
                let obj_path = format!("{}/{document}/{version}", h.teacher);
                let sha = "1".repeat(64);
                h.db
                    .sql(&format!(
                        "insert into public.documents(id,owner_id,uploaded_by,scope,kind,original_name,mime_type,size_bytes,status,client_id) values({},{},{},'personal','invoice','Fictional withdrawal invoice.pdf','application/pdf',100,'clean',{});\n\
                         insert into public.document_versions(id,document_id,uploaded_by,client_id,version,object_path,original_name,mime_type,size_bytes,sha256,status) values({},{},{},{},1,{},'Fictional withdrawal invoice.pdf','application/pdf',100,{},'clean');\n\
                         update public.documents set current_version_id={} where id={}",
                        q(&document),
                        q(&h.teacher),
                        q(&h.teacher),
                        q(&key),
                        q(&version),
                        q(&document),
                        q(&h.teacher),
                        q(&key),
                        q(&obj_path),
                        q(&sha),
                        q(&version),
                        q(&document),
                    ))
                    .await?;
                let err = h
                    .db
                        .actor(
                            &h.teacher,
                            &format!(
                                "select public.submit_invoice('Fictional withdrawal invoice',\n\
                                 array[{}::uuid],{},current_date,current_date+7,{})",
                                q(&fixture.claim),
                                q(&version),
                                q(&random_uuid())
                            ),
                        )
                        .await
                        .expect_err("expected invoice_not_ready");
                assert!(err.matches("invoice_not_ready"), "{err}");

                let historical_invoice = random_uuid();
                h.db
                    .sql(&format!(
                        "insert into public.invoices(id,user_id,number,issued_on,due_on,currency,\n\
                           total_amount,document_version_id,client_id)\n\
                         select {},lecturer_id,'Fictional retained invoice',\n\
                           current_date,current_date+7,currency,total_amount,{},{}\n\
                         from public.job_claims where id={};\n\
                         insert into public.invoice_items(invoice_id,claim_id)\n\
                         values({},{});",
                        q(&historical_invoice),
                        q(&version),
                        q(&random_uuid()),
                        q(&fixture.claim),
                        q(&historical_invoice),
                        q(&fixture.claim),
                    ))
                    .await?;
                let before = h.snapshot(&fixture).await?;
                let err = h
                    .review(
                        pending_id,
                        true,
                        &h.manager,
                        &random_uuid(),
                        "Fictional management decision",
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                let err = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");
                assert_eq!(h.snapshot(&fixture).await?, before);
                assert_eq!(
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["claims"][0]
                        ["can_withdraw"],
                    false
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "A short-notice source lecturer cannot bypass review through a directed substitute, including management's own assignment",
            || async {
                for who in [h.teacher.clone(), h.manager_teacher.clone()] {
                    let fixture = h.create(3, &who).await?;
                    let before = h.handover_snapshot(&fixture).await?;
                    let err = h
                        .propose(&fixture, &fixture.who)
                        .await
                        .expect_err("expected Short-notice withdrawal");
                    assert_short_notice_rejection(&err)?;
                    assert_eq!(h.handover_snapshot(&fixture).await?, before);
                }
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "An earlier lecturer-proposed substitute cannot cross into the short-notice window without review",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let proposed_id = h.propose(&fixture, &fixture.who).await?;
                let offer = h.target_offer(&proposed_id).await?;
                h.db
                    .sql(&format!(
                        "update public.assignment_sessions set starts_at=starts_at-interval '7 days',ends_at=ends_at-interval '7 days' where claim_id={}",
                        q(&fixture.claim)
                    ))
                    .await?;
                let before = h.handover_snapshot(&fixture).await?;
                let err = h
                    .accept(&offer, &random_uuid())
                    .await
                    .expect_err("expected Short-notice withdrawal");
                assert_short_notice_rejection(&err)?;
                assert_eq!(h.handover_snapshot(&fixture).await?, before);
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Exact historical lecturer-proposed consent inside seven days still cannot release the source",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let id = random_uuid();
                h.db
                    .sql(&format!(
                        "insert into private.job_substitutions(id, original_claim_id, job_id, target_user_id, proposed_by, request_id, reason, quote, quote_hash, pricing_context, expires_at, created_at)\n\
                         select {},\n\
                                {},\n\
                                {},\n\
                                {},\n\
                                {},\n\
                                {},\n\
                                'Fictional historical source proposal',\n\
                                quote,\n\
                                encode(sha256(convert_to(quote::text, 'UTF8')), 'hex'),\n\
                                private.substitution_pricing_context({}, {}),\n\
                                clock_timestamp() + interval '2 days', clock_timestamp()- interval '5 days'\n\
                         from (select private.substitution_target_quote({}, {}) quote) canonical",
                        q(&id),
                        q(&fixture.claim),
                        q(&fixture.job),
                        q(&h.peer),
                        q(&h.teacher),
                        q(&random_uuid()),
                        q(&fixture.claim),
                        q(&h.peer),
                        q(&fixture.claim),
                        q(&h.peer),
                    ))
                    .await?;
                let offer = h.target_offer(&id).await?;
                assert_eq!(
                    h.db
                        .sql(&format!(
                            "select (quote=private.substitution_target_quote(original_claim_id,target_user_id))::text from private.job_substitutions where id={}",
                            q(&id)
                        ))
                        .await?,
                    "true"
                );
                let before = h.handover_snapshot(&fixture).await?;
                let err = h
                    .accept(&offer, &random_uuid())
                    .await
                    .expect_err("expected Short-notice withdrawal");
                assert_short_notice_rejection(&err)?;
                assert_eq!(h.handover_snapshot(&fixture).await?, before);
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "A distinct current management proposal permits an atomic short-notice substitute and historical receipt retries",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let before = h.snapshot(&fixture).await?;
                let proposed_id = h.propose(&fixture, &h.manager).await?;
                let offer = h.target_offer(&proposed_id).await?;
                let key = random_uuid();
                let result = h.accept(&offer, &key).await?;
                assert_eq!(result["status"], "confirmed");
                let after = h.snapshot(&fixture).await?;
                let mut expected_claim = before["claim"].clone();
                expected_claim["status"] = json!("cancelled");
                assert_eq!(after["claim"], expected_claim);
                assert_eq!(after["ledger"], before["ledger"]);
                let released_count = after["sessions"]
                    .as_array()
                    .expect("sessions")
                    .iter()
                    .filter(|s| s["released_at"].as_str().is_some_and(|v| !v.is_empty()))
                    .count();
                assert_eq!(released_count, 2);
                let result_claim_id = result["claim_id"].as_str().expect("result claim_id");
                assert_eq!(
                    h.db
                        .sql(&format!(
                            "select count(*) from public.assignment_sessions where claim_id={} and lecturer_id={} and released_at is null",
                            q(result_claim_id),
                            q(&h.peer)
                        ))
                        .await?,
                    "2"
                );
                h.db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['guest'])",
                            q(&h.manager)
                        ),
                    )
                    .await?;
                let retry_res = h.accept(&offer, &key).await;
                let restore_res = h
                    .db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['management'])",
                            q(&h.manager)
                        ),
                    )
                    .await;
                let retry_val = retry_res?;
                restore_res?;
                assert_eq!(
                    retry_val,
                    result,
                    "Historical acceptance remains a truthful receipt after the approving manager's later role change"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Revoked management provenance cannot authorize a pending short-notice substitute",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let proposed_id = h.propose(&fixture, &h.manager).await?;
                let offer = h.target_offer(&proposed_id).await?;
                let before = h.handover_snapshot(&fixture).await?;
                h.db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['guest'])",
                            q(&h.manager)
                        ),
                    )
                    .await?;
                let try_res: Result<(), QaError> = async {
                    let err = h
                        .accept(&offer, &random_uuid())
                        .await
                        .expect_err("expected Short-notice withdrawal");
                    assert_short_notice_rejection(&err)?;
                    assert_eq!(h.handover_snapshot(&fixture).await?, before);
                    Ok(())
                }
                .await;
                let restore_res = h
                    .db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['management'])",
                            q(&h.manager)
                        ),
                    )
                    .await;
                try_res?;
                restore_res?;
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Queued short-notice substitute acceptance observes the proposer's committed management revocation",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let proposed_id = h.propose(&fixture, &h.manager).await?;
                let offer = h.target_offer(&proposed_id).await?;
                let before = h.handover_snapshot(&fixture).await?;
                let revoke_tag = format!("substitute_revoke_{}", random_uuid().replace('-', ""));
                let write_tag = format!("substitute_accept_{}", random_uuid().replace('-', ""));

                let rev_db = h.db.clone();
                let rev_admin = h.admin.clone();
                let rev_manager = h.manager.clone();
                let rev_stmt = format!(
                    "set local application_name={};select public.set_account_roles({},array['guest']);select pg_sleep(2)",
                    q(&revoke_tag),
                    q(&rev_manager)
                );
                let revoker = tokio::spawn(async move {
                    rev_db.actor_with_aal(&rev_admin, "aal1", &rev_stmt).await
                });

                let mut writer_handle: Option<tokio::task::JoinHandle<Result<String, QaError>>> =
                    None;
                let try_res: Result<(), QaError> = async {
                    h.barrier(&revoke_tag, "wait_event='PgSleep'", 100).await?;
                    let offer_id = offer["id"].as_str().expect("offer id");
                    let quote_hash = offer["quote_hash"].as_str().expect("quote_hash");
                    let wr_db = h.db.clone();
                    let wr_peer = h.peer.clone();
                    let wr_stmt = format!(
                        "set local application_name={};select public.respond_job_substitution({},'accept',{},{},true)",
                        q(&write_tag),
                        q(offer_id),
                        q(quote_hash),
                        q(&random_uuid())
                    );
                    let writer = tokio::spawn(async move { wr_db.actor(&wr_peer, &wr_stmt).await });
                    writer_handle = Some(writer);
                    h.barrier(&write_tag, "wait_event_type='Lock'", 100).await?;
                    let w_handle = writer_handle.take().expect("writer handle");
                    let (rev_join, wr_join) = tokio::join!(revoker, w_handle);
                    let rev_out = rev_join.map_err(|e| QaError::new(e.to_string()))?;
                    let wr_out = wr_join.map_err(|e| QaError::new(e.to_string()))?;
                    rev_out?;
                    let err = wr_out.expect_err("expected Short-notice withdrawal");
                    assert_short_notice_rejection(&err)?;
                    assert_eq!(h.handover_snapshot(&fixture).await?, before);
                    Ok(())
                }
                .await;

                if let Some(w_handle) = writer_handle {
                    let _ = w_handle.await;
                }
                let restore_res = h
                    .db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['management'])",
                            q(&h.manager)
                        ),
                    )
                    .await;
                try_res?;
                restore_res?;
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "A short-notice source cannot bypass review through an open replacement marketplace offer",
            || async {
                for who in [h.teacher.clone(), h.manager_teacher.clone()] {
                    let fixture = h.create(3, &who).await?;
                    let before = h.handover_snapshot(&fixture).await?;
                    let err = h
                        .request_market(&fixture, &fixture.who)
                        .await
                        .expect_err("expected Short-notice withdrawal");
                    assert_short_notice_rejection(&err)?;
                    assert_eq!(h.handover_snapshot(&fixture).await?, before);
                }
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "An older source-opened marketplace offer cannot release work after entering the short-notice window",
            || async {
                let fixture = h.create(10, &h.teacher).await?;
                let id = h.request_market(&fixture, &fixture.who).await?;
                h.db
                    .sql(&format!(
                        "update public.assignment_sessions set starts_at=starts_at-interval '7 days',ends_at=ends_at-interval '7 days' where claim_id={};\n\
                         update public.job_sessions set starts_at=starts_at-interval '7 days',ends_at=ends_at-interval '7 days' where job_id={}",
                        q(&fixture.claim),
                        q(&fixture.job)
                    ))
                    .await?;
                let offer = h.market_offer(&id).await?;
                assert!(offer.get("quote").is_some_and(|v| !v.is_null()));
                let before = h.handover_snapshot(&fixture).await?;
                let err = h
                    .take_market(&offer)
                    .await
                    .expect_err("expected Short-notice withdrawal");
                assert_short_notice_rejection(&err)?;
                assert_eq!(h.handover_snapshot(&fixture).await?, before);
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Distinct management may authorize a complete short-notice marketplace replacement",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let market_id = h.request_market(&fixture, &h.manager).await?;
                let offer = h.market_offer(&market_id).await?;
                let result = h.take_market(&offer).await?;
                assert_eq!(result["status"], "confirmed");
                assert_eq!(
                    h.db
                        .sql(&format!(
                            "select status from public.job_claims where id={}",
                            q(&fixture.claim)
                        ))
                        .await?,
                    "cancelled"
                );
                let result_claim_id = result["claim_id"].as_str().expect("result claim_id");
                assert_eq!(
                    h.db
                        .sql(&format!(
                            "select count(*) from public.assignment_sessions where claim_id={} and lecturer_id={} and released_at is null",
                            q(result_claim_id),
                            q(&h.peer)
                        ))
                        .await?,
                    "2"
                );
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Marketplace claims recheck management provenance after both committed revocation and a real profile-lock wait",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let market_id = h.request_market(&fixture, &h.manager).await?;
                let offer = h.market_offer(&market_id).await?;
                let before = h.handover_snapshot(&fixture).await?;
                h.db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['guest'])",
                            q(&h.manager)
                        ),
                    )
                    .await?;
                let try_res: Result<(), QaError> = async {
                    let err = h
                        .take_market(&offer)
                        .await
                        .expect_err("expected Short-notice withdrawal");
                    assert_short_notice_rejection(&err)?;
                    assert_eq!(h.handover_snapshot(&fixture).await?, before);
                    Ok(())
                }
                .await;
                let restore_res = h
                    .db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['management'])",
                            q(&h.manager)
                        ),
                    )
                    .await;
                try_res?;
                restore_res?;

                let revoke_tag = format!("market_revoke_{}", random_uuid().replace('-', ""));
                let write_tag = format!("market_claim_{}", random_uuid().replace('-', ""));
                let rev_db = h.db.clone();
                let rev_admin = h.admin.clone();
                let rev_manager = h.manager.clone();
                let rev_stmt = format!(
                    "set local application_name={};select public.set_account_roles({},array['guest']);select pg_sleep(2)",
                    q(&revoke_tag),
                    q(&rev_manager)
                );
                let revoker = tokio::spawn(async move {
                    rev_db.actor_with_aal(&rev_admin, "aal1", &rev_stmt).await
                });

                let mut writer_handle: Option<tokio::task::JoinHandle<Result<String, QaError>>> =
                    None;
                let lock_res: Result<(), QaError> = async {
                    h.barrier(&revoke_tag, "wait_event='PgSleep'", 100).await?;
                    let offer_id = offer["id"].as_str().expect("offer id");
                    let version = &offer["version"];
                    let terms_version = &offer["quote"]["terms_version"];
                    let wr_db = h.db.clone();
                    let wr_peer = h.peer.clone();
                    let wr_stmt = format!(
                        "set local application_name={};select public.claim_replacement({},{version},{terms_version},{})",
                        q(&write_tag),
                        q(offer_id),
                        q(&random_uuid())
                    );
                    let writer = tokio::spawn(async move { wr_db.actor(&wr_peer, &wr_stmt).await });
                    writer_handle = Some(writer);
                    h.barrier(&write_tag, "wait_event_type='Lock'", 100).await?;
                    let w_handle = writer_handle.take().expect("writer handle");
                    let (rev_join, wr_join) = tokio::join!(revoker, w_handle);
                    let rev_out = rev_join.map_err(|e| QaError::new(e.to_string()))?;
                    let wr_out = wr_join.map_err(|e| QaError::new(e.to_string()))?;
                    rev_out?;
                    let err = wr_out.expect_err("expected Short-notice withdrawal");
                    assert_short_notice_rejection(&err)?;
                    assert_eq!(h.handover_snapshot(&fixture).await?, before);
                    Ok(())
                }
                .await;

                if let Some(w_handle) = writer_handle {
                    let _ = w_handle.await;
                }
                let restore_res = h
                    .db
                    .actor_with_aal(
                        &h.admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['management'])",
                            q(&h.manager)
                        ),
                    )
                    .await;
                lock_res?;
                restore_res?;
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "A directed acceptance waiting across the exact 168-hour cutoff rechecks actual post-lock time",
            || async {
                let source = random_uuid();
                h.db
                    .sql(&format!(
                        "insert into auth.users(id,email) values({},{});insert into public.user_roles(user_id,role) values({},'lecturer')",
                        q(&source),
                        q(&format!("{source}@example.invalid")),
                        q(&source)
                    ))
                    .await?;
                takeover_lecturer_fixtures(&h.db, &[&source], true).await?;
                let fixture = h.create(8, &source).await?;
                h.db
                    .sql(&format!(
                        "update public.assignment_sessions set starts_at=starts_at+shift.delta,ends_at=ends_at+shift.delta\n\
                         from(select clock_timestamp()+interval '168 hours 30 seconds'-min(starts_at) delta from public.assignment_sessions where claim_id={})shift where claim_id={}",
                        q(&fixture.claim),
                        q(&fixture.claim),
                    ))
                    .await?;
                let proposed_id = h.propose(&fixture, &fixture.who).await?;
                let offer = h.target_offer(&proposed_id).await?;
                let before = h.handover_snapshot(&fixture).await?;
                let lock_tag = format!("cutoff_holder_{}", random_uuid().replace('-', ""));
                let accept_tag = format!("cutoff_accept_{}", random_uuid().replace('-', ""));

                let holder_db = h.db.clone();
                let holder_stmt = format!(
                    "begin;set local application_name={};select id from public.jobs where id={} for update;select pg_sleep(120);commit",
                    q(&lock_tag),
                    q(&fixture.job)
                );
                let holder = tokio::spawn(async move { holder_db.sql(&holder_stmt).await });

                let mut holder_opt = Some(holder);
                let mut writer_opt: Option<tokio::task::JoinHandle<Result<String, QaError>>> = None;

                let try_res: Result<(), QaError> = async {
                    h.barrier(&lock_tag, "wait_event='PgSleep'", 500).await?;
                    h.db.sql("select pg_sleep(4)").await?;
                    let offer_id = offer["id"].as_str().expect("offer id");
                    let quote_hash = offer["quote_hash"].as_str().expect("quote_hash");
                    let wr_db = h.db.clone();
                    let wr_peer = h.peer.clone();
                    let wr_stmt = format!(
                        "set local application_name={};select public.respond_job_substitution({},'accept',{},{},true)",
                        q(&accept_tag),
                        q(offer_id),
                        q(quote_hash),
                        q(&random_uuid())
                    );
                    writer_opt = Some(tokio::spawn(async move { wr_db.actor(&wr_peer, &wr_stmt).await }));

                    h.barrier(&accept_tag, "wait_event_type='Lock'", 500).await?;
                    assert_eq!(
                        h.db
                            .sql(&format!(
                                "select a.query_start < (select min(starts_at)-interval '168 hours' from public.assignment_sessions where claim_id={}) from pg_stat_activity a where a.datname=current_database() and a.application_name={} and a.wait_event_type='Lock'",
                                q(&fixture.claim),
                                q(&accept_tag),
                            ))
                            .await?,
                        "t",
                        "The blocked acceptance statement actually started outside the cutoff"
                    );
                    h.db
                        .sql(&format!(
                            "select pg_sleep(greatest(0,extract(epoch from ((select min(starts_at)-interval '168 hours' from public.assignment_sessions where claim_id={})-clock_timestamp()))+0.05))",
                            q(&fixture.claim)
                        ))
                        .await?;
                    assert_eq!(
                        h.db
                            .sql(&format!(
                                "select min(starts_at)<=clock_timestamp()+interval '168 hours' from public.assignment_sessions where claim_id={}",
                                q(&fixture.claim)
                            ))
                            .await?,
                        "t",
                        "The real cutoff passed before releasing the row lock"
                    );
                    assert_eq!(
                        h.db
                            .sql(&format!(
                                "select coalesce(bool_or(pg_cancel_backend(pid)),false) from pg_stat_activity where datname=current_database() and application_name={} and wait_event='PgSleep'",
                                q(&lock_tag)
                            ))
                            .await?,
                        "t",
                        "The exact fixture lock holder was released"
                    );
                    let h_handle = holder_opt.take().expect("holder handle");
                    let w_handle = writer_opt.take().expect("writer handle");
                    let (h_join, w_join) = tokio::join!(h_handle, w_handle);
                    let h_res = h_join.map_err(|e| QaError::new(e.to_string()))?;
                    let w_res = w_join.map_err(|e| QaError::new(e.to_string()))?;
                    let h_err = h_res.expect_err("expected cancelled holder");
                    assert!(
                        h_err.matches("57014")
                            || h_err.message.to_ascii_lowercase().contains("canceling statement"),
                        "{h_err}"
                    );
                    let w_err = w_res.expect_err("expected Short-notice withdrawal");
                    assert_short_notice_rejection(&w_err)?;
                    assert_eq!(h.handover_snapshot(&fixture).await?, before);
                    Ok(())
                }
                .await;

                let _ = h
                    .db
                    .sql(&format!(
                        "select pg_cancel_backend(pid) from pg_stat_activity where datname=current_database() and application_name={} and pid<>pg_backend_pid()",
                        q(&lock_tag)
                    ))
                    .await;
                if let Some(h_handle) = holder_opt {
                    let _ = h_handle.await;
                }
                if let Some(w_handle) = writer_opt {
                    let _ = w_handle.await;
                }
                try_res?;
                Ok(())
            },
        )
        .await?;

        run_check(
            &mut checks,
            "Desk reads pending and closed records before the cap, with complete scoped keyset history",
            || async {
                let fixture = h.create(3, &h.teacher).await?;
                let foreign = h.create(3, &h.peer).await?;
                let mut ids: Vec<String> = (0..205).map(|_| random_uuid()).collect();
                ids.sort();
                let ids_sql = ids.iter().map(|id| q(id)).collect::<Vec<_>>().join(",");
                h.db
                    .sql(&format!(
                        "insert into private.assignment_withdrawals(id,claim_id,lecturer_id,status,reason,created_at,resolved_at)\n\
                         select id,{},{},'rejected','Fictional private older reason',now()-interval '1 day',now()\n\
                         from unnest(array[{ids_sql}]::uuid[]) as ids(id);",
                        q(&fixture.claim),
                        q(&h.teacher),
                    ))
                    .await?;
                let pending = h
                    .request(&fixture, "Fictional scheduling conflict", &random_uuid())
                    .await?;
                let other_pending = h
                    .request(&foreign, "Fictional scheduling conflict", &random_uuid())
                    .await?;

                let open = h.desk(&h.teacher, false, None).await?;
                let open_items = open["items"].as_array().expect("open items");
                assert!(open_items.iter().any(|row| row["id"] == pending["id"]));
                assert!(
                    open_items
                        .iter()
                        .all(|row| row["status"] == "pending" && row["can_review"] == false)
                );
                assert!(open_items.iter().all(|row| row["id"] != other_pending["id"]));

                let managed = h.desk(&h.admin, false, None).await?;
                assert_eq!(
                    managed["items"]
                        .as_array()
                        .expect("managed items")
                        .iter()
                        .find(|row| row["id"] == other_pending["id"])
                        .map(|row| &row["can_review"]),
                    Some(&json!(true))
                );
                let err = h
                    .desk(&h.participant, false, None)
                    .await
                    .expect_err("expected 42501");
                assert!(err.matches("42501"), "{err}");

                let history = h.desk(&h.teacher, true, None).await?;
                let history_items = history["items"].as_array().expect("history items");
                assert_eq!(history_items.len(), 200);
                let history_ids: Vec<String> = history_items
                    .iter()
                    .map(|row| row["id"].as_str().unwrap().to_owned())
                    .collect();
                assert_eq!(history_ids, ids[..200]);
                assert!(history.get("next_cursor").is_some_and(|v| !v.is_null()));

                let previous = h.desk(&h.teacher, true, Some(&history["next_cursor"])).await?;
                let previous_items = previous["items"].as_array().expect("previous items");
                let prev_ids: Vec<String> = previous_items[..5]
                    .iter()
                    .map(|row| row["id"].as_str().unwrap().to_owned())
                    .collect();
                assert_eq!(prev_ids, ids[200..]);

                assert!(
                    history_items
                        .iter()
                        .chain(previous_items.iter())
                        .all(|row| {
                            row["status"] != "pending"
                                && row["can_review"] == false
                                && row.get("reason").is_none()
                        })
                );

                let peer_history = h.desk(&h.peer, true, None).await?;
                let id_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
                assert!(
                    peer_history["items"]
                        .as_array()
                        .expect("peer history items")
                        .iter()
                        .all(|row| !id_set.contains(row["id"].as_str().unwrap_or_default()))
                );

                assert!(
                    h.list(&h.teacher, Some(&fixture.job), "aal1").await?["items"]
                        .as_array()
                        .expect("list items")
                        .iter()
                        .any(|row| row["id"] == pending["id"])
                );

                let next_at = history["next_cursor"]["at"]
                    .as_str()
                    .expect("next_cursor.at");
                let err = h
                    .rpc(
                        &h.teacher,
                        "assignment_withdrawal_cases",
                        &["true".to_owned(), q(next_at)],
                        "aal1",
                    )
                    .await
                    .expect_err("expected 22023");
                assert!(err.matches("22023"), "{err}");

                for role in ["anon", "service_role"] {
                    assert_eq!(
                        h.db
                            .sql(&format!(
                                "select has_function_privilege({}, 'public.assignment_withdrawal_cases(boolean,timestamptz,uuid)', 'EXECUTE')",
                                q(role)
                            ))
                            .await?,
                        "f"
                    );
                }
                Ok(())
            },
        )
        .await?;

        println!("{checks} withdrawal SQL groups passed");
        Ok(())
    })
    .await
    .expect("db_claim_withdrawal failed");
}

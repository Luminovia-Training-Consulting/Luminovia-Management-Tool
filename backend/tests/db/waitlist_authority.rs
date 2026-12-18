//! Ported from `scripts/waitlist-authority-db-tests.mjs`.
//! Waitlist writes observe committed activation/role revocation after real profile
//! lock waits. UUID databases and fictional users are owned and dropped by the
//! shared fixture; no ordinary development state or real mail is accessed.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::takeover::takeover_lecturer_fixtures;
use crate::qa::util::{random_uuid, read_migration_text};

fn extract_routine<'a>(source: &'a str, signature_prefix: &str) -> Option<&'a str> {
    let start = source.find(signature_prefix)?;
    let tail = &source[start..];
    let end_rel = tail.find("end;$$;")?;
    Some(&tail[..end_rel + "end;$$;".len()])
}

fn assert_rejects<T: std::fmt::Debug>(res: Result<T, QaError>, pattern: &str, msg: &str) {
    let err = res.expect_err(msg);
    assert!(err.matches(pattern), "expected {pattern}, got: {err}");
}

async fn check<F, Fut>(name: &str, checks: &mut usize, run: F) -> Result<(), QaError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(), QaError>>,
{
    run().await?;
    *checks += 1;
    println!("PASS {name}");
    Ok(())
}

async fn make_filled_job(db: &TestDatabase) -> Result<String, QaError> {
    let job = random_uuid();
    db.sql(&format!(
        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract)\n\
         values({},'Fictional waitlist authority','Fictional academy','online','published',1,1,'EUR','fixed_total','Fictional complete agreement',false);\n\
         insert into public.job_sessions(job_id,starts_at,ends_at)values({},'2055-01-01T08:00:00Z','2055-01-01T09:00:00Z');",
        q(&job),
        q(&job),
    ))
    .await?;
    // A unique teacher per target avoids unrelated calendar collisions.
    let lecturer = random_uuid();
    let email = format!("{lecturer}@example.invalid");
    db.sql(&format!(
        "insert into auth.users(id,email)values({},{});insert into public.user_roles(user_id,role)values({},'lecturer');",
        q(&lecturer),
        q(&email),
        q(&lecturer),
    ))
    .await?;
    takeover_lecturer_fixtures(db, &[lecturer.as_str()], true).await?;
    let receipt = db
        .actor_json(
            &lecturer,
            &format!(
                "select public.claim_job({},{},1)",
                q(&job),
                q(&random_uuid())
            ),
        )
        .await?;
    assert_eq!(receipt["status"], "confirmed");
    Ok(job)
}

async fn retain_interest(db: &TestDatabase, job: &str, who: &str) -> Result<(), QaError> {
    db.sql(&format!(
        "insert into private.job_waitlist(job_id,user_id) values({},{})",
        q(job),
        q(who),
    ))
    .await?;
    Ok(())
}

async fn snapshot(db: &TestDatabase, waiter: &str, job: &str) -> Result<String, QaError> {
    db.sql(&format!(
        "select jsonb_build_object('waitlist',(select to_jsonb(w)from private.job_waitlist w where w.job_id={} and w.user_id={}),\n\
         'notice',(select to_jsonb(n)from public.notifications n where n.user_id={} and n.resource_id={} and n.kind='job_waitlist_available'))",
        q(job),
        q(waiter),
        q(waiter),
        q(job),
    ))
    .await
}

async fn barrier(db: &TestDatabase, tag: &str, condition: &str) -> Result<(), QaError> {
    for _ in 0..100 {
        let observed = db
            .sql(&format!(
                "select exists(select 1 from pg_stat_activity where datname=current_database() and application_name={} and {condition})",
                q(tag),
            ))
            .await?;
        if observed == "t" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err(QaError::new(
        "The actual PostgreSQL profile-lock barrier was not observed",
    ))
}

async fn race(
    db: &Arc<TestDatabase>,
    admin: &str,
    waiter: &str,
    job: &str,
    join: bool,
    change: &str,
) -> Result<Result<String, QaError>, QaError> {
    let revoke_tag = format!("waitlist_revoke_{}", random_uuid().replace('-', ""));
    let write_tag = format!("waitlist_write_{}", random_uuid().replace('-', ""));

    let revoked_handle = {
        let db = Arc::clone(db);
        let admin = admin.to_owned();
        let stmt = format!(
            "set local application_name={};select {change};select pg_sleep(2)",
            q(&revoke_tag),
        );
        tokio::spawn(async move { db.actor_with_aal(&admin, "aal1", &stmt).await })
    };

    if let Err(err) = barrier(db, &revoke_tag, "wait_event='PgSleep'").await {
        let _ = revoked_handle.await;
        return Err(err);
    }

    let writer_handle = {
        let db = Arc::clone(db);
        let waiter = waiter.to_owned();
        let stmt = format!(
            "set local application_name={};select public.set_job_waitlist({},{join})",
            q(&write_tag),
            q(job),
        );
        tokio::spawn(async move { db.actor(&waiter, &stmt).await })
    };

    if let Err(err) = barrier(db, &write_tag, "wait_event_type='Lock'").await {
        let _ = tokio::join!(revoked_handle, writer_handle);
        return Err(err);
    }

    let (revoked_res, writer_res) = tokio::join!(revoked_handle, writer_handle);
    let revoked_inner =
        revoked_res.map_err(|err| QaError::new(format!("revoked task panicked: {err}")))?;
    revoked_inner?;
    writer_res.map_err(|err| QaError::new(format!("writer task panicked: {err}")))
}

fn left_receipt(job: &str) -> Value {
    json!({
        "job_id": job,
        "title": "",
        "joined": false,
        "can_join": false,
        "available": false,
    })
}

async fn private_job(db: &TestDatabase, status: &str) -> Result<String, QaError> {
    let job = random_uuid();
    db.sql(&format!(
        "insert into public.jobs(id,title,customer_name,delivery_type,status,amount,total_amount,currency,rate_unit,terms,requires_contract)\n\
         values({},'Fictional confidential private title','Fictional private academy','online',{},1,1,'EUR','fixed_total','Fictional private terms',false);",
        q(&job),
        q(status),
    ))
    .await?;
    Ok(job)
}

#[tokio::test]
async fn db_waitlist_authority() {
    if !qa::require_portal_test_mode("db_waitlist_authority") {
        return;
    }

    with_default_test_database("waitlist_authority", |db| async move {
        if std::env::var("PORTAL_WAITLIST_VULNERABLE_CONTROL").ok().as_deref() == Some("1") {
            let source =
                read_migration_text("20261116091012_assignment_waitlist_and_substitution.sql")?;
            let routine = extract_routine(source, "create function private.set_job_waitlist(")
                .ok_or_else(|| {
                    QaError::new("The actual original routine must remain available")
                })?;
            db.sql(&routine.replacen("create function", "create or replace function", 1))
                .await?;
        }
        if std::env::var("PORTAL_WAITLIST_TITLE_VULNERABLE_CONTROL")
            .ok()
            .as_deref()
            == Some("1")
        {
            let source = read_migration_text(
                "20261116091534_waitlist_current_authority_after_profile_lock.sql",
            )?;
            let routine =
                extract_routine(source, "create or replace function private.set_job_waitlist(")
                    .ok_or_else(|| {
                        QaError::new("The actual pre-privacy routine must remain available")
                    })?;
            db.sql(routine).await?;
        }
        if std::env::var("PORTAL_WAITLIST_GETTER_VULNERABLE_CONTROL")
            .ok()
            .as_deref()
            == Some("1")
        {
            let source =
                read_migration_text("20261116091012_assignment_waitlist_and_substitution.sql")?;
            let routine =
                extract_routine(source, "create function private.job_waitlist(").ok_or_else(
                    || QaError::new("The actual original getter must remain available"),
                )?;
            db.sql(&routine.replacen("create function", "create or replace function", 1))
                .await?;
        }

        let admin = random_uuid();
        let waiter = random_uuid();
        let user_values = [&admin, &waiter]
            .into_iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{})", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id, email) values {user_values};\n\
             insert into public.user_roles(user_id,role)values({},'admin'),({},'lecturer');",
            q(&admin),
            q(&waiter),
        ))
        .await?;

        let mut checks = 0_usize;

        check(
            "A queued leave observes committed suspension and retains its exact waitlist/notification",
            &mut checks,
            || async {
                let job = make_filled_job(&db).await?;
                retain_interest(&db, &job, &waiter).await?;
                db.sql(&format!(
                    "insert into public.notifications(user_id,kind,resource_id)values({},'job_waitlist_available',{})",
                    q(&waiter),
                    q(&job),
                ))
                .await?;
                let before = snapshot(&db, &waiter, &job).await?;
                let result = race(
                    &db,
                    &admin,
                    &waiter,
                    &job,
                    false,
                    &format!("public.set_user_active({},false)", q(&waiter)),
                )
                .await?;
                assert_rejects(
                    result,
                    "42501",
                    "Completed suspension must deny the waiting write",
                );
                assert_eq!(snapshot(&db, &waiter, &job).await?, before);
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!("select public.set_user_active({},true)", q(&waiter)),
                )
                .await?;
                Ok(())
            },
        )
        .await?;

        check(
            "A queued join also observes committed suspension without storing interest",
            &mut checks,
            || async {
                let job = make_filled_job(&db).await?;
                let before = snapshot(&db, &waiter, &job).await?;
                let result = race(
                    &db,
                    &admin,
                    &waiter,
                    &job,
                    true,
                    &format!("public.set_user_active({},false)", q(&waiter)),
                )
                .await?;
                assert_rejects(result, "42501", "expected 42501 rejection");
                assert_eq!(snapshot(&db, &waiter, &job).await?, before);
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!("select public.set_user_active({},true)", q(&waiter)),
                )
                .await?;
                Ok(())
            },
        )
        .await?;

        check(
            "A queued join rechecks current lecturer roles after committed downgrade",
            &mut checks,
            || async {
                let job = make_filled_job(&db).await?;
                let result = race(
                    &db,
                    &admin,
                    &waiter,
                    &job,
                    true,
                    &format!("public.set_account_roles({},array['guest'])", q(&waiter)),
                )
                .await?;
                assert_rejects(result, "42501", "expected 42501 rejection");
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)from private.job_waitlist where job_id={} and user_id={}",
                        q(&job),
                        q(&waiter),
                    ))
                    .await?,
                    "0"
                );
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!("select public.set_account_roles({},array['lecturer'])", q(&waiter)),
                )
                .await?;
                Ok(())
            },
        )
        .await?;

        check(
            "Removing every operational role revokes portal waitlist access",
            &mut checks,
            || async {
                let job = make_filled_job(&db).await?;
                retain_interest(&db, &job, &waiter).await?;
                let result = race(
                    &db,
                    &admin,
                    &waiter,
                    &job,
                    false,
                    &format!("public.set_account_roles({},array['guest'])", q(&waiter)),
                )
                .await?;
                assert_rejects(result, "42501", "expected 42501 rejection");
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)from private.job_waitlist where job_id={} and user_id={}",
                        q(&job),
                        q(&waiter),
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)from public.job_claims where job_id={} and lecturer_id={}",
                        q(&job),
                        q(&waiter),
                    ))
                    .await?,
                    "0"
                );
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!("select public.set_account_roles({},array['lecturer'])", q(&waiter)),
                )
                .await?;
                Ok(())
            },
        )
        .await?;

        let uninterested_lecturer = random_uuid();
        let private_lecturer = random_uuid();
        let extra_users = [&uninterested_lecturer, &private_lecturer]
            .into_iter()
            .map(|id| {
                let email = format!("{id}@example.invalid");
                format!("({},{})", q(id), q(&email))
            })
            .collect::<Vec<_>>()
            .join(",");
        db.sql(&format!(
            "insert into auth.users(id,email)values{extra_users};\n\
             insert into public.user_roles(user_id,role)values({},'lecturer'),({},'lecturer');",
            q(&uninterested_lecturer),
            q(&private_lecturer),
        ))
        .await?;

        check(
            "Retirement rejects new joins, keeps past notices and preserves an ordinary reopened claim",
            &mut checks,
            || async {
                let job = make_filled_job(&db).await?;
                retain_interest(&db, &job, &waiter).await?;
                db.sql(&format!(
                    "insert into public.notifications(user_id,kind,resource_id)values({},'job_waitlist_available',{})",
                    q(&waiter),
                    q(&job),
                ))
                .await?;
                let before = snapshot(&db, &waiter, &job).await?;
                for who in [&waiter, &uninterested_lecturer] {
                    for target in [job.clone(), random_uuid()] {
                        assert_rejects(
                            db.actor(
                                who,
                                &format!("select public.set_job_waitlist({},true)", q(&target)),
                            )
                            .await,
                            "0A000",
                            "expected 0A000 retirement rejection",
                        );
                    }
                }
                assert_eq!(
                    db.actor_json(&waiter, &format!("select public.job_waitlist({})", q(&job)))
                        .await?,
                    json!({
                        "job_id": job,
                        "title": "Fictional waitlist authority",
                        "joined": true,
                        "can_join": false,
                        "available": false,
                    })
                );
                let empty_list = db
                    .actor_json(&uninterested_lecturer, "select public.my_job_waitlist()")
                    .await?;
                assert_eq!(empty_list.as_array().map(Vec::len), Some(0));
                assert_rejects(
                    db.actor(
                        &uninterested_lecturer,
                        &format!("select public.job_waitlist({})", q(&job)),
                    )
                    .await,
                    "42501",
                    "expected 42501 rejection",
                );

                // Keep a second real historic interest with enabled job updates.
                // Reopening must preserve the first notice and send nothing to the peer.
                retain_interest(&db, &job, &uninterested_lecturer).await?;
                let claim_info = db
                    .sql_json(&format!(
                        "select jsonb_build_object('claim',id,'lecturer',lecturer_id) from public.job_claims where job_id={}",
                        q(&job),
                    ))
                    .await?;
                let claim = claim_info["claim"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected claim id"))?;
                let lecturer = claim_info["lecturer"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected lecturer id"))?;
                db.actor(
                    lecturer,
                    &format!(
                        "select public.cancel_job_assignment({},'Fictional cancellation for reopening',{})",
                        q(claim),
                        q(&random_uuid()),
                    ),
                )
                .await?;
                // Cancellation can publish an available position by itself. Use
                // an explicit draft as well to exercise the normal reopen command.
                db.sql(&format!("update public.jobs set status='draft' where id={}", q(&job)))
                    .await?;
                let lifecycle_version = db
                    .sql(&format!("select lifecycle_version from public.jobs where id={}", q(&job)))
                    .await?;
                db.actor_with_aal(
                    &admin,
                    "aal1",
                    &format!(
                        "select public.manage_job_offer({},'reopen',{lifecycle_version},{},'{{\"reason\":\"Fictional offer reopened\"}}')",
                        q(&job),
                        q(&random_uuid()),
                    ),
                )
                .await?;
                assert_eq!(snapshot(&db, &waiter, &job).await?, before);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.notifications where kind='job_waitlist_available' and resource_id={}",
                        q(&job),
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from private.job_waitlist where job_id={}",
                        q(&job),
                    ))
                    .await?,
                    "2"
                );
                takeover_lecturer_fixtures(&db, &[uninterested_lecturer.as_str()], true).await?;
                let receipt = db
                    .actor_json(
                        &uninterested_lecturer,
                        &format!("select public.claim_job({},{},1)", q(&job), q(&random_uuid())),
                    )
                    .await?;
                assert_eq!(receipt["status"], "confirmed");
                Ok(())
            },
        )
        .await?;

        check(
            "Uninterested lecturer withdrawals reveal no draft, archived or unknown job metadata",
            &mut checks,
            || async {
                let jobs = [
                    private_job(&db, "draft").await?,
                    private_job(&db, "archived").await?,
                    random_uuid(),
                ];
                for who in [&uninterested_lecturer, &private_lecturer] {
                    for job in &jobs {
                        assert_eq!(
                            db.actor(who, &format!("select count(*)from public.jobs where id={}", q(job)))
                                .await?,
                            "0"
                        );
                        assert_eq!(
                            db.sql(&format!(
                                "select count(*)from private.job_waitlist where job_id={} and user_id={}",
                                q(job),
                                q(who),
                            ))
                            .await?,
                            "0"
                        );
                        assert_eq!(
                            db.actor_json(
                                who,
                                &format!("select public.set_job_waitlist({},false)", q(job)),
                            )
                            .await?,
                            left_receipt(job)
                        );
                        assert_eq!(
                            db.actor_json(
                                who,
                                &format!("select public.set_job_waitlist({},false)", q(job)),
                            )
                            .await?,
                            left_receipt(job)
                        );
                    }
                }
                Ok(())
            },
        )
        .await?;

        check(
            "Unknown identifiers clean only the caller's stale notice without exposing existence or another account",
            &mut checks,
            || async {
                let job = random_uuid();
                db.sql(&format!(
                    "insert into public.notifications(user_id,kind,resource_id)values({},'job_waitlist_available',{}),({},'job_waitlist_available',{})",
                    q(&uninterested_lecturer),
                    q(&job),
                    q(&private_lecturer),
                    q(&job),
                ))
                .await?;
                let foreign = db
                    .sql(&format!(
                        "select to_jsonb(n)from public.notifications n where user_id={}and resource_id={}",
                        q(&private_lecturer),
                        q(&job),
                    ))
                    .await?;
                assert_eq!(
                    db.actor_json(
                        &uninterested_lecturer,
                        &format!("select public.set_job_waitlist({},false)", q(&job)),
                    )
                    .await?,
                    left_receipt(&job)
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)from public.notifications where user_id={}and resource_id={}",
                        q(&uninterested_lecturer),
                        q(&job),
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select to_jsonb(n)from public.notifications n where user_id={}and resource_id={}",
                        q(&private_lecturer),
                        q(&job),
                    ))
                    .await?,
                    foreign
                );
                Ok(())
            },
        )
        .await?;

        check(
            "Null and malformed job identifiers never produce a malformed public receipt",
            &mut checks,
            || async {
                for who in [&uninterested_lecturer, &private_lecturer] {
                    assert_rejects(
                        db.actor(who, "select public.set_job_waitlist(null,false)")
                            .await,
                        "42501",
                        "expected 42501 for null job id",
                    );
                    assert_rejects(
                        db.actor(who, "select public.set_job_waitlist('malformed-uuid',false)")
                            .await,
                        "22P02",
                        "expected 22P02 for malformed uuid",
                    );
                }
                Ok(())
            },
        )
        .await?;

        check(
            "Removing every operational role revokes reads and preserves existing interest",
            &mut checks,
            || async {
                for status in ["draft", "archived"] {
                    let job = private_job(&db, "filled").await?;
                    db.sql(&format!(
                        "insert into public.job_sessions(job_id,starts_at,ends_at)values({},'2056-01-01T08:00:00Z','2056-01-01T09:00:00Z')",
                        q(&job),
                    ))
                    .await?;
                    retain_interest(&db, &job, &private_lecturer).await?;
                    db.sql(&format!(
                        "update public.jobs set status={},title='Fictional newly private changed title'where id={}",
                        q(status),
                        q(&job),
                    ))
                    .await?;
                    assert_eq!(
                        db.actor(
                            &private_lecturer,
                            &format!("select count(*)from public.jobs where id={}", q(&job)),
                        )
                        .await?,
                        "0"
                    );
                    let detail = db
                        .actor_json(
                            &private_lecturer,
                            &format!("select public.job_waitlist({})", q(&job)),
                        )
                        .await?;
                    assert_eq!(detail["title"], "");
                    let own_list = db
                        .actor_json(&private_lecturer, "select public.my_job_waitlist()")
                        .await?;
                    let matching = own_list
                        .as_array()
                        .and_then(|items| items.iter().find(|item| item["job_id"] == job))
                        .ok_or_else(|| QaError::new("expected job in my_job_waitlist"))?;
                    assert_eq!(matching["title"], "");
                    db.actor_with_aal(
                        &admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['guest'])",
                            q(&private_lecturer),
                        ),
                    )
                    .await?;
                    assert_rejects(
                        db.actor(
                            &private_lecturer,
                            &format!("select public.job_waitlist({})", q(&job)),
                        )
                        .await,
                        "42501",
                        "expected 42501 for job_waitlist",
                    );
                    assert_rejects(
                        db.actor(&private_lecturer, "select public.my_job_waitlist()")
                            .await,
                        "42501",
                        "expected 42501 for my_job_waitlist",
                    );
                    assert_rejects(
                        db.actor(
                            &private_lecturer,
                            &format!("select public.set_job_waitlist({},false)", q(&job)),
                        )
                        .await,
                        "42501",
                        "expected 42501 for set_job_waitlist",
                    );
                    assert_eq!(
                        db.sql(&format!(
                            "select count(*)from private.job_waitlist where job_id={}and user_id={}",
                            q(&job),
                            q(&private_lecturer),
                        ))
                        .await?,
                        "1"
                    );
                    db.actor_with_aal(
                        &admin,
                        "aal1",
                        &format!(
                            "select public.set_account_roles({},array['lecturer'])",
                            q(&private_lecturer),
                        ),
                    )
                    .await?;
                }
                Ok(())
            },
        )
        .await?;

        println!("{checks} actual waitlist authority PostgreSQL groups passed.");
        Ok(())
    })
    .await
    .expect("db_waitlist_authority failed");
}

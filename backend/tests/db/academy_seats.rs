//! Ported from `scripts/academy-seats-db-tests.mjs`.
//! Verify signed seat occupancy and concurrent admissions on native PostgreSQL.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::qa;
use crate::qa::QaError;
use crate::qa::academy::{
    AcademyCourseAccessOptions, AcademyExpected, AcademyKeyPair, AcademyLimits, AcademyTerms,
    PrepareAcademyOptions, configure_academy_course_access, format_utc_millis, now_ms,
    prepare_academy_installation, sign_academy_licence,
};
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

fn is_seat_limit(err: &QaError) -> bool {
    let msg = err.to_string();
    (err.sqlstate.as_deref() == Some("PT409") || msg.contains("PT409:"))
        && msg
            .lines()
            .any(|line| line.contains("DETAIL:") && line.contains("academy_seat_limit"))
}

fn gate(name: &str) -> String {
    format!(
        "set local request.path={};\n  set local request.method='POST'; select public.require_portal_access()",
        q(&format!("/rpc/{name}"))
    )
}

fn call(name: &str, args: &[&str]) -> String {
    format!("{}; select public.{name}({})", gate(name), args.join(","))
}

fn reservation(request: &str, email: &str) -> String {
    let req_sql = q(request);
    let email_sql = q(email);
    call(
        "reserve_academy_account",
        &[
            &req_sql,
            &email_sql,
            "'Fictional account'",
            "'lecturer'",
            "null",
            "'invite'",
        ],
    )
}

fn activation(id: &str, active: bool) -> String {
    let id_sql = q(id);
    let active_str = active.to_string();
    let inactive_str = (!active).to_string();
    call(
        "academy_set_member_active",
        &[&id_sql, &active_str, &inactive_str],
    )
}

async fn wait_for_barrier(db: &TestDatabase, name: &str) -> Result<(), QaError> {
    for _ in 0..100 {
        let waiting = db
            .sql(&format!(
                "select exists(select 1 from pg_stat_activity
      where datname=current_database() and application_name={}
      and wait_event='PgSleep')",
                q(name)
            ))
            .await?;
        if waiting == "t" {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    Err(QaError::new(
        "Seat holder did not reach its PostgreSQL barrier",
    ))
}

#[tokio::test]
async fn db_academy_seats() {
    if !qa::require_portal_test_mode("db_academy_seats") {
        return;
    }

    for edition in ["customer-self-hosted", "customer-managed"] {
        with_default_test_database("academy_seats", |db: Arc<TestDatabase>| async move {
            let admin = random_uuid();
            let second_admin = random_uuid();
            let instructor = random_uuid();
            let suspended = random_uuid();
            let roleless = random_uuid();

            let key = AcademyKeyPair::generate()?;
            let now = now_ms();
            let date = |days: i64| format_utc_millis(now + days * 86_400_000);
            let terms = AcademyTerms {
                installation_id: random_uuid(),
                edition: edition.to_owned(),
                release_commit: "ac".repeat(20),
                issued_at: date(-10)?,
                starts_at: date(-1)?,
                expires_at: date(2)?,
                grace_until: date(4)?,
                modules: ["lms".to_owned()],
                limits: AcademyLimits {
                    seat_count: 1,
                    storage_bytes: 20_000_000,
                    api_requests_per_minute: 60,
                },
            };

            let seed_identity = |id: &str, email: Option<&str>, confirmed: bool| {
                let db = db.clone();
                let id = id.to_owned();
                let email = email
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{id}@example.invalid"));
                let conf = if confirmed { "now()" } else { "null" };
                async move {
                    db.sql(&format!(
                        "insert into auth.users(id,email,email_confirmed_at,created_at)
        values ({},{},{conf},clock_timestamp())",
                        q(&id),
                        q(&email)
                    ))
                    .await
                }
            };

            let bootstrap = || {
                let db = db.clone();
                let terms = terms.clone();
                let key = key.clone();
                let admin = admin.clone();
                async move {
                    prepare_academy_installation(
                        &db,
                        &PrepareAcademyOptions {
                            envelope: sign_academy_licence(&terms, &key.signing_key)?,
                            public_key: key.verifying_key,
                            expected: AcademyExpected::from(&terms),
                            now_ms: Some(now),
                            first_administrator: Some(admin),
                            release_pdf_brand: None,
                        },
                    )
                    .await
                }
            };

            let usage = |maximum: i64, occupied: i64| {
                let db = db.clone();
                async move {
                    let row = db
                        .sql("select seat_limit,occupied from private.academy_seat_usage()")
                        .await?;
                    assert_eq!(row, format!("{maximum}|{occupied}"));
                    Ok::<(), QaError>(())
                }
            };

            let rpc = |who: &str, statement: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let statement = statement.to_owned();
                async move { db.actor_json(&who, &statement).await }
            };

            let reserve = |who: &str, request_id: &str, email: &str| {
                let stmt = reservation(request_id, email);
                let db = db.clone();
                let who = who.to_owned();
                async move { db.actor_json(&who, &stmt).await }
            };

            let set_active = |who: &str, id: &str, active: bool| {
                let stmt = activation(id, active);
                let db = db.clone();
                let who = who.to_owned();
                async move { db.actor_json(&who, &stmt).await }
            };

            let finish = |id: &str, decision: &str, user: Option<&str>| {
                let db = db.clone();
                let id_sql = q(id);
                let user_sql = match user {
                    Some(u) => q(u),
                    None => "null".to_owned(),
                };
                let dec_sql = q(decision);
                let finish_call = call("finish_academy_account", &[&id_sql, &user_sql, &dec_sql]);
                async move {
                    db.sql_json(&format!(
                        "begin; set local role service_role;\n        {finish_call}; commit;"
                    ))
                    .await
                }
            };

            // Trigger the real aged-reservation recovery without a ten-minute wall-clock delay.
            let clear_abandoned = |id: &str| {
                let db = db.clone();
                let id = id.to_owned();
                async move {
                    db.sql(&format!(
                        "update private.academy_account_requests
        set created_at = clock_timestamp() - interval '11 minutes' where id={}",
                        q(&id)
                    ))
                    .await?;
                    let id_sql = q(&id);
                    let finish_call = call(
                        "finish_academy_account",
                        &[&id_sql, "null", "'cleanup'"],
                    );
                    let res = db
                        .sql_json(&format!(
                            "begin; set local role service_role;\n        {finish_call}; commit;"
                        ))
                        .await?;
                    assert_eq!(res, json!({ "status": "failed" }));
                    Ok::<(), QaError>(())
                }
            };

            let mut renewal: i64 = 0;
            let mut renew = |seat_count: i64| {
                renewal += 1;
                let db = db.clone();
                let mut renewed_terms = terms.clone();
                let days = -10 + renewal;
                let key = key.clone();
                async move {
                    renewed_terms.issued_at = date(days)?;
                    renewed_terms.limits.seat_count = seat_count;
                    prepare_academy_installation(
                        &db,
                        &PrepareAcademyOptions {
                            envelope: sign_academy_licence(&renewed_terms, &key.signing_key)?,
                            public_key: key.verifying_key,
                            expected: AcademyExpected::from(&renewed_terms),
                            now_ms: Some(now),
                            first_administrator: None,
                            release_pdf_brand: None,
                        },
                    )
                    .await
                }
            };

            let overlap = |first: String,
                           second_statement: String,
                           check_err: fn(&QaError) -> bool,
                           repeatable: bool| {
                let db = db.clone();
                let admin = admin.clone();
                let second_admin = second_admin.clone();
                async move {
                    let holder = format!("seat-holder-{}", &random_uuid()[..8]);
                    let contender = format!("seat-contender-{}", &random_uuid()[..8]);
                    let holder_stmt = format!(
                        "set local application_name={holder_q}; {first}; reset role;
        do $barrier$ declare deadline timestamptz := clock_timestamp()+interval '10 seconds'; begin loop
          perform pg_stat_clear_snapshot();
          exit when exists(select 1 from pg_stat_activity where datname=current_database()
            and application_name={contender_q} and wait_event_type='Lock');
          if clock_timestamp()>deadline then raise exception 'Seat contender did not reach the lock'; end if;
          perform pg_sleep(0.03);
        end loop; end;$barrier$",
                        holder_q = q(&holder),
                        contender_q = q(&contender),
                    );
                    let db_winner = db.clone();
                    let winner_handle = tokio::spawn(async move {
                        db_winner.actor(&admin, &holder_stmt).await
                    });

                    let contender_prefix = if repeatable {
                        "set transaction isolation level repeatable read;"
                    } else {
                        ""
                    };
                    let contender_stmt = format!(
                        "{contender_prefix}\n          set local application_name={}; {second_statement}",
                        q(&contender)
                    );
                    let contender_res = async {
                        wait_for_barrier(&db, &holder).await?;
                        let err = db
                            .actor(&second_admin, &contender_stmt)
                            .await
                            .expect_err("expected contender failure");
                        assert!(check_err(&err), "unexpected contender error: {err}");
                        Ok::<(), QaError>(())
                    }
                    .await;

                    if let Err(err) = contender_res {
                        winner_handle.abort();
                        return Err(err);
                    }

                    let winner_raw = winner_handle
                        .await
                        .map_err(|err| QaError::new(format!("winner task join error: {err}")))??;
                    Ok::<Value, QaError>(serde_json::from_str(&winner_raw)?)
                }
            };

            prepare_academy_installation(
                &db,
                &PrepareAcademyOptions {
                    envelope: sign_academy_licence(&terms, &key.signing_key)?,
                    public_key: key.verifying_key,
                    expected: AcademyExpected::from(&terms),
                    now_ms: Some(now),
                    first_administrator: None,
                    release_pdf_brand: None,
                },
            )
            .await?;

            for id in [&admin, &second_admin, &instructor, &suspended, &roleless] {
                seed_identity(id, None, true).await?;
            }
            db.sql(&format!(
                "insert into public.user_roles(user_id,role) values ({},'lecturer')",
                q(&instructor)
            ))
            .await?;
            usage(1, 1).await?;
            let err = bootstrap().await.expect_err("expected seatLimit");
            assert!(is_seat_limit(&err), "{err}");
            db.sql(&format!(
                "update public.profiles set active=false where id={}",
                q(&instructor)
            ))
            .await?;
            assert_eq!(
                bootstrap().await?.first_administrator.as_deref(),
                Some(admin.as_str())
            );
            assert_eq!(
                bootstrap().await?.first_administrator.as_deref(),
                Some(admin.as_str())
            );
            usage(1, 1).await?;

            renew(4).await?;
            configure_academy_course_access(
                &db,
                &AcademyCourseAccessOptions {
                    envelope: sign_academy_licence(&terms, &key.signing_key)?,
                    public_key: key.verifying_key,
                    expected: AcademyExpected::from(&terms),
                    now_ms: Some(now),
                    enabled: true,
                    release_pdf_brand: None,
                },
            )
            .await?;
            db.sql(&format!(
                "insert into public.user_roles(user_id,role)
      values ({},'admin'),({},'lecturer');
      update public.profiles set active=false where id={}",
                q(&second_admin),
                q(&suspended),
                q(&suspended)
            ))
            .await?;
            set_active(&admin, &instructor, true).await?;
            rpc(
                &admin,
                &call("academy_set_management", &[&q(&instructor), "true", "0"]),
            )
            .await?;
            usage(4, 3).await?;

            let err = db
                .actor(&admin, "select * from private.academy_seat_usage()")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = db
                .sql("begin;set local role service_role;select * from private.academy_seat_usage();commit")
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let request = random_uuid();
            let email = "last-seat@example.invalid";
            let held = overlap(
                reservation(&request, email),
                reservation(&random_uuid(), "second-admin@example.invalid"),
                is_seat_limit,
                false,
            )
            .await?;
            assert_eq!(held["status"], "reserved");
            usage(4, 4).await?;
            assert_eq!(
                reserve(&admin, &request, email).await?,
                json!({
                    "status": "in_progress",
                    "creation_id": held["creation_id"],
                    "user_id": null,
                })
            );
            let err = reserve(&admin, &request, "changed@example.invalid")
                .await
                .expect_err("expected Account request changed");
            assert!(
                err.to_string()
                    .lines()
                    .any(|line| line.contains("PT409:") && line.contains("Account request changed")),
                "{err}"
            );
            let err = set_active(&second_admin, &suspended, true)
                .await
                .expect_err("expected seatLimit");
            assert!(is_seat_limit(&err), "{err}");
            assert_eq!(
                rpc(&admin, &activation(&instructor, true)).await?["active"],
                true
            );

            let held_creation_id = held["creation_id"]
                .as_str()
                .expect("held creation_id string")
                .to_owned();
            let incomplete_auth = random_uuid();
            seed_identity(&incomplete_auth, Some(email), false).await?;
            assert_eq!(
                finish(&held_creation_id, "cleanup", Some(&incomplete_auth)).await?,
                json!({
                    "status": "cleanup",
                    "user_id": incomplete_auth,
                })
            );
            usage(4, 4).await?;
            let err = finish(&held_creation_id, "discard", Some(&incomplete_auth))
                .await
                .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            let err = reserve(&second_admin, &random_uuid(), "cleanup-holds@example.invalid")
                .await
                .expect_err("expected seatLimit");
            assert!(is_seat_limit(&err), "{err}");
            db.sql(&format!(
                "delete from auth.users where id={}",
                q(&incomplete_auth)
            ))
            .await?;
            assert_eq!(
                finish(&held_creation_id, "discard", Some(&incomplete_auth)).await?,
                json!({ "status": "failed" })
            );
            usage(4, 3).await?;

            let invite_request = random_uuid();
            let invite_email = "invited-lecturer@example.invalid";
            let invited = overlap(
                reservation(&invite_request, invite_email),
                activation(&suspended, true),
                is_seat_limit,
                false,
            )
            .await?;
            let invited_creation_id = invited["creation_id"]
                .as_str()
                .expect("invited creation_id string")
                .to_owned();
            let invite_user = random_uuid();
            seed_identity(&invite_user, Some(invite_email), false).await?;
            // Lowering the signed limit preserves existing active accounts and the already-held reservation.
            renew(2).await?;
            usage(2, 4).await?;
            assert_eq!(
                finish(&invited_creation_id, "complete", Some(&invite_user)).await?,
                json!({
                    "status": "created",
                    "user_id": invite_user,
                })
            );
            assert_eq!(
                reserve(&admin, &invite_request, invite_email).await?,
                json!({
                    "status": "created",
                    "creation_id": invited_creation_id,
                    "user_id": invite_user,
                })
            );
            usage(2, 4).await?;
            let err = reserve(&admin, &random_uuid(), "above-limit@example.invalid")
                .await
                .expect_err("expected seatLimit");
            assert!(is_seat_limit(&err), "{err}");
            assert_eq!(
                set_active(&admin, &instructor, false).await?["active"],
                false
            );
            let err = set_active(&second_admin, &suspended, true)
                .await
                .expect_err("expected seatLimit");
            assert!(is_seat_limit(&err), "{err}");
            usage(2, 3).await?;

            // Historical inconsistent saga records are counted once when they already
            // name the exact active role-holder, with or without a persisted Auth ID.
            let invite_user_sql = q(&invite_user);
            for identity in ["null", invite_user_sql.as_str()] {
                db.sql(&format!(
                    "update private.academy_account_requests
        set status='cleanup', user_id={identity} where id={}",
                    q(&invited_creation_id)
                ))
                .await?;
                usage(2, 3).await?;
            }
            assert_eq!(
                set_active(&admin, &invite_user, false).await?["active"],
                false
            );
            usage(2, 3).await?;
            assert_eq!(
                set_active(&admin, &invite_user, true).await?["active"],
                true
            );
            usage(2, 3).await?;
            db.sql(&format!(
                "update private.academy_account_requests set status='created'
      where id={}",
                q(&invited_creation_id)
            ))
            .await?;
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.profiles
      where id in ({},{},{}) and active",
                    q(&admin),
                    q(&second_admin),
                    q(&invite_user)
                ))
                .await?,
                "3"
            );

            renew(4).await?;
            let reactivated = overlap(
                activation(&suspended, true),
                reservation(&random_uuid(), "reactivation-wins@example.invalid"),
                is_seat_limit,
                false,
            )
            .await?;
            assert_eq!(reactivated["active"], true);
            usage(4, 4).await?;
            set_active(&admin, &suspended, false).await?;
            let stale = overlap(
                reservation(&random_uuid(), "repeatable-holder@example.invalid"),
                activation(&suspended, true),
                |err| {
                    err.to_string()
                        .lines()
                        .any(|line| line.contains("40001:") && line.contains("concurrent update"))
                },
                true,
            )
            .await?;
            let stale_creation_id = stale["creation_id"]
                .as_str()
                .expect("stale creation_id string")
                .to_owned();
            usage(4, 4).await?;
            clear_abandoned(&stale_creation_id).await?;
            usage(4, 3).await?;
            set_active(&second_admin, &suspended, true).await?;
            usage(4, 4).await?;
            println!(
                "PASS {edition} signed seats, first admin, deduplicated humans, Auth compensation, cap reductions, reliable retries, concurrent creation/reactivation and repeatable-read isolation"
            );
            Ok(())
        })
        .await
        .expect("db_academy_seats failed");
    }
}

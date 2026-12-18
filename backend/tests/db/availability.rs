//! Ported from `scripts/availability-db-tests.mjs`.
//! Availability's actual mutex, privacy and atomic claim boundaries.

use serde_json::{Value, json};

use crate::qa::QaError;
use crate::qa::db::{TestDatabaseOptions, q, with_test_database};
use crate::qa::util::random_uuid;

enum RpcArg {
    Int(i64),
    Text(String),
    Json(Value),
}

impl RpcArg {
    fn text(s: impl Into<String>) -> Self {
        Self::Text(s.into())
    }

    fn to_sql(&self) -> String {
        match self {
            Self::Int(n) => n.to_string(),
            Self::Text(s) => q(s),
            Self::Json(v) => q(&v.to_string()),
        }
    }
}

#[tokio::test]
async fn db_availability() {
    if !crate::qa::require_portal_test_mode("db_availability") {
        return;
    }

    with_test_database(
        "availability_test",
        TestDatabaseOptions::migrations_through("20261115210134"),
        |db| async move {
            let teacher = random_uuid();
            let peer = random_uuid();
            let admin = random_uuid();
            let participant = random_uuid();
            let users_values = [&teacher, &peer, &admin, &participant]
                .iter()
                .map(|id| format!("('{id}','{id}@example.invalid')"))
                .collect::<Vec<_>>()
                .join(",");

            db.sql(&format!(
                "insert into auth.users(id, email)\n             values {users_values};\n            insert into public.user_roles(user_id, role)\n            values ('{teacher}', 'lecturer'),\n                   ('{peer}', 'lecturer'),\n                   ('{admin}', 'admin'),\n                   ('{participant}', 'participant');\n            update public.profiles\n            set display_name='Fictional available teacher',\n                phone='PRIVATE CONTACT'\n            where id = '{teacher}'"
            ))
            .await?;
            db.apply_password_only_permission_policy().await?;

            let rpc = |who: &str, name: &str, args: Vec<RpcArg>, aal: &str| {
                let db = db.clone();
                let who = who.to_owned();
                let aal = aal.to_owned();
                let args_sql = args.iter().map(RpcArg::to_sql).collect::<Vec<_>>().join(",");
                let stmt = format!("select public.{name}({args_sql})");
                async move {
                    let value = db.actor_with_aal(&who, &aal, &stmt).await?;
                    Ok::<Value, QaError>(
                        serde_json::from_str::<Value>(&value).unwrap_or(Value::String(value)),
                    )
                }
            };

            let window = |from: &str, to: &str, kind: &str, shared: bool| -> Value {
                json!({
                    "kind": kind,
                    "starts_at": from,
                    "ends_at": to,
                    "time_zone": "Europe/Berlin",
                    "notes": "PRIVATE availability note",
                    "share_with_management": shared,
                })
            };

            let save = |id: &str, payload: Value, version: i64, who: &str| {
                rpc(
                    who,
                    "save_lecturer_availability",
                    vec![
                        RpcArg::text(id),
                        RpcArg::Json(payload),
                        RpcArg::Int(version),
                    ],
                    "aal1",
                )
            };

            let create = |sessions: Value| {
                rpc(
                    &admin,
                    "create_job",
                    vec![RpcArg::Json(json!({
                        "title": "Fictional availability course",
                        "customer_name": "Fictional customer",
                        "delivery_type": "online",
                        "status": "published",
                        "amount": 100,
                        "total_amount": 100,
                        "currency": "EUR",
                        "rate_unit": "fixed_total",
                        "terms": "Preserved accepted agreement",
                        "requires_contract": false,
                        "sessions": sessions,
                    }))],
                    "aal1",
                )
            };

            let claim = |job: &str| {
                let db = db.clone();
                let teacher = teacher.clone();
                let job = job.to_owned();
                async move {
                    let tv_raw = db
                        .sql(&format!(
                            "select terms_version\n                               from public.jobs\n                               where id = '{job}'"
                        ))
                        .await?;
                    let tv: i64 = tv_raw
                        .trim()
                        .parse()
                        .map_err(|e| QaError::new(format!("parse terms_version: {e}")))?;
                    rpc(
                        &teacher,
                        "claim_job",
                        vec![
                            RpcArg::text(&job),
                            RpcArg::text(random_uuid()),
                            RpcArg::Int(tv),
                        ],
                        "aal1",
                    )
                    .await
                }
            };

            let mut count = 0_usize;
            let id = random_uuid();
            let first = window("2041-01-01T08:00:00Z", "2041-01-01T09:00:00Z", "available", false);

            // Case 1: Own windows are private by default, exact-ID retries are idempotent and direct writes denied
            {
                for role in ["anon", "authenticated"] {
                    for signature in [
                        "private.check_availability_window()",
                        "private.check_assignment_availability()",
                        "private.validate_availability_range(timestamp with time zone,timestamp with time zone,integer)",
                    ] {
                        assert_eq!(
                            db.sql(&format!(
                                "select has_function_privilege({},{},'execute')",
                                q(role),
                                q(signature)
                            ))
                            .await?,
                            "f",
                            "{role} must not execute internal availability helpers"
                        );
                    }
                }
                let err = db
                    .actor(
                        &teacher,
                        "select private.validate_availability_range(now(),now()+interval '1 hour',1)",
                    )
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");

                assert_eq!(save(&id, first.clone(), 0, &teacher).await?, id);
                assert_eq!(save(&id, first.clone(), 0, &teacher).await?, id);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)\n                         from public.lecturer_availability\n                         where id = '{id}'"
                    ))
                    .await?,
                    "1"
                );
                assert_eq!(
                    db.actor(&peer, "select count(*) from public.lecturer_availability")
                        .await?,
                    "0"
                );
                assert_eq!(
                    db.actor_with_aal(
                        &admin,
                        "aal1",
                        "select count(*) from public.lecturer_availability"
                    )
                    .await?,
                    "0"
                );
                let err = db
                    .actor(
                        &teacher,
                        &format!(
                            "insert into public.lecturer_availability(id, user_id, kind, starts_at, ends_at)\n                         values ('{}', '{teacher}', 'available', '2041-01-02', '2041-01-03')",
                            random_uuid()
                        ),
                    )
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");

                let err = save(&id, first.clone(), 1, &admin)
                    .await
                    .expect_err("expected Availability access denied");
                assert!(err.matches("Availability access denied"), "{err}");

                let err = save(&random_uuid(), first.clone(), 0, &participant)
                    .await
                    .expect_err("expected Active lecturer account required");
                assert!(err.matches("Active lecturer account required"), "{err}");

                count += 1;
                println!(
                    "PASS Own windows are private by default, exact-ID retries are idempotent and direct writes denied"
                );
            }

            // Case 2: Explicit shared projection requires current permission capability and never exposes notes, contacts or private events
            {
                let err = rpc(
                    &peer,
                    "shared_availability",
                    vec![RpcArg::text("2041-01-01"), RpcArg::text("2041-02-01")],
                    "aal1",
                )
                .await
                .expect_err("expected availability.read_shared required");
                let msg = err.to_string().to_ascii_lowercase();
                assert!(
                    msg.contains("availability.read_shared") && msg.contains("required"),
                    "{err}"
                );
                assert_eq!(
                    rpc(
                        &admin,
                        "shared_availability",
                        vec![RpcArg::text("2041-01-01"), RpcArg::text("2041-02-01")],
                        "aal1",
                    )
                    .await?,
                    json!([])
                );
                let mut shared_payload = first.clone();
                shared_payload["share_with_management"] = Value::Bool(true);
                save(&id, shared_payload, 1, &teacher).await?;
                let shared = rpc(
                    &admin,
                    "shared_availability",
                    vec![RpcArg::text("2041-01-01"), RpcArg::text("2041-02-01")],
                    "aal1",
                )
                .await?;
                let shared_arr = shared
                    .as_array()
                    .ok_or_else(|| QaError::new("expected shared_availability array"))?;
                assert_eq!(shared_arr.len(), 1);
                assert_eq!(shared_arr[0]["user_id"], teacher);
                let obj = shared_arr[0]
                    .as_object()
                    .ok_or_else(|| QaError::new("expected object"))?;
                assert!(!obj.contains_key("notes"));
                assert!(!obj.contains_key("phone"));
                assert!(!obj.contains_key("share_with_management"));
                save(&id, first.clone(), 2, &teacher).await?;
                assert_eq!(
                    rpc(
                        &admin,
                        "shared_availability",
                        vec![RpcArg::text("2041-01-01"), RpcArg::text("2041-02-01")],
                        "aal1",
                    )
                    .await?,
                    json!([])
                );

                count += 1;
                println!(
                    "PASS Explicit shared projection requires current permission capability and never exposes notes, contacts or private events"
                );
            }

            // Case 3: Finite local-time metadata, strict payloads, bounded lists and stale updates are enforced
            {
                let mut bad_user = first.clone();
                bad_user["user_id"] = Value::String(peer.clone());
                let mut bad_start_inf = first.clone();
                bad_start_inf["starts_at"] = Value::String("-infinity".to_owned());
                let mut bad_end_inf = first.clone();
                bad_end_inf["ends_at"] = Value::String("infinity".to_owned());
                let mut bad_equal_range = first.clone();
                bad_equal_range["ends_at"] = first["starts_at"].clone();
                let mut bad_tz = first.clone();
                bad_tz["time_zone"] = Value::String("Not/AZone".to_owned());
                let mut bad_naive = first.clone();
                bad_naive["starts_at"] = Value::String("2041-01-01T08:00:00".to_owned());
                let mut bad_notes = first.clone();
                bad_notes["notes"] = json!([]);
                let mut bad_share = first.clone();
                bad_share["share_with_management"] = Value::String("yes".to_owned());

                for bad in [
                    bad_user,
                    bad_start_inf,
                    bad_end_inf,
                    bad_equal_range,
                    bad_tz,
                    bad_naive,
                    bad_notes,
                    bad_share,
                ] {
                    save(&random_uuid(), bad, 0, &teacher)
                        .await
                        .expect_err("expected invalid availability payload rejection");
                }
                let err = save(&id, first.clone(), 1, &teacher)
                    .await
                    .expect_err("expected Stale availability version");
                assert!(err.matches("Stale availability version"), "{err}");

                let err = rpc(
                    &teacher,
                    "remove_lecturer_availability",
                    vec![RpcArg::text(&id), RpcArg::Int(1)],
                    "aal1",
                )
                .await
                .expect_err("expected Stale availability version");
                assert!(err.matches("Stale availability version"), "{err}");

                assert_eq!(
                    rpc(
                        &teacher,
                        "my_availability",
                        vec![RpcArg::text("2041-01-01"), RpcArg::text("2041-02-01")],
                        "aal1",
                    )
                    .await?
                    .as_array()
                    .map(Vec::len),
                    Some(1)
                );
                let err = rpc(
                    &teacher,
                    "my_availability",
                    vec![RpcArg::text("2041-01-01"), RpcArg::text("2043-01-01")],
                    "aal1",
                )
                .await
                .expect_err("expected Invalid bounded availability range");
                assert!(err.matches("Invalid bounded availability range"), "{err}");

                let err = rpc(
                    &admin,
                    "shared_availability",
                    vec![RpcArg::text("2041-01-01"), RpcArg::text("2041-07-01")],
                    "aal1",
                )
                .await
                .expect_err("expected Invalid bounded availability range");
                assert!(err.matches("Invalid bounded availability range"), "{err}");

                let err = rpc(
                    &admin,
                    "shared_availability",
                    vec![RpcArg::text("-infinity"), RpcArg::text("2041-02-01")],
                    "aal1",
                )
                .await
                .expect_err("expected Invalid bounded availability range");
                assert!(err.matches("Invalid bounded availability range"), "{err}");

                count += 1;
                println!(
                    "PASS Finite local-time metadata, strict payloads, bounded lists and stale updates are enforced"
                );
            }

            // Case 4: An unavailable final session rolls back every earlier allocation and claim side effect
            {
                let block = random_uuid();
                save(
                    &block,
                    window(
                        "2041-02-02T08:15:00Z",
                        "2041-02-02T08:45:00Z",
                        "unavailable",
                        false,
                    ),
                    0,
                    &teacher,
                )
                .await?;
                let job_val = create(json!([
                    { "starts_at": "2041-02-01T08:00:00Z", "ends_at": "2041-02-01T09:00:00Z" },
                    { "starts_at": "2041-02-02T08:00:00Z", "ends_at": "2041-02-02T09:00:00Z" },
                ]))
                .await?;
                let job = job_val
                    .as_str()
                    .ok_or_else(|| QaError::new("expected job id"))?;
                assert_eq!(claim(job).await?["status"], "conflict");
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)\n                         from public.job_claims\n                         where job_id = '{job}'"
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)\n                         from public.assignment_sessions a\n                                  join public.job_claims c on c.id = a.claim_id\n                         where c.job_id = '{job}'"
                    ))
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.sql(&format!(
                        "select status\n                               from public.jobs\n                               where id = '{job}'"
                    ))
                    .await?,
                    "published"
                );

                count += 1;
                println!(
                    "PASS An unavailable final session rolls back every earlier allocation and claim side effect"
                );
            }

            // Case 5: Available hints do not reserve time and half-open adjacent unavailable windows still allow claims
            {
                save(
                    &random_uuid(),
                    window(
                        "2041-03-01T08:00:00Z",
                        "2041-03-01T09:00:00Z",
                        "unavailable",
                        false,
                    ),
                    0,
                    &teacher,
                )
                .await?;
                save(
                    &random_uuid(),
                    window(
                        "2041-03-01T09:00:00Z",
                        "2041-03-01T10:00:00Z",
                        "available",
                        false,
                    ),
                    0,
                    &teacher,
                )
                .await?;
                let job_val = create(json!([
                    { "starts_at": "2041-03-01T09:00:00Z", "ends_at": "2041-03-01T10:00:00Z" }
                ]))
                .await?;
                let job = job_val
                    .as_str()
                    .ok_or_else(|| QaError::new("expected job id"))?;
                assert_eq!(claim(job).await?["status"], "confirmed");

                count += 1;
                println!(
                    "PASS Available hints do not reserve time and half-open adjacent unavailable windows still allow claims"
                );
            }

            // Case 6: An unavailable edit cannot cover an accepted assignment; cancellation releases time without mutating its interval
            {
                let starts = "2041-04-01T08:00:00Z";
                let ends = "2041-04-01T09:00:00Z";
                let job_val = create(json!([{ "starts_at": starts, "ends_at": ends }])).await?;
                let job = job_val
                    .as_str()
                    .ok_or_else(|| QaError::new("expected job id"))?;
                let accepted = claim(job).await?;
                assert_eq!(accepted["status"], "confirmed");
                let err = save(
                    &random_uuid(),
                    window(starts, ends, "unavailable", false),
                    0,
                    &teacher,
                )
                .await
                .expect_err("expected Availability conflicts with a confirmed assignment");
                assert!(
                    err.matches("Availability conflicts with a confirmed assignment"),
                    "{err}"
                );
                let available = random_uuid();
                save(
                    &available,
                    window(starts, ends, "available", false),
                    0,
                    &teacher,
                )
                .await?;
                let err = save(
                    &available,
                    window(starts, ends, "unavailable", false),
                    1,
                    &teacher,
                )
                .await
                .expect_err("expected Availability conflicts with a confirmed assignment");
                assert!(
                    err.matches("Availability conflicts with a confirmed assignment"),
                    "{err}"
                );
                let accepted_claim_id = accepted["claim_id"]
                    .as_str()
                    .ok_or_else(|| QaError::new("expected claim_id"))?;
                rpc(
                    &teacher,
                    "cancel_job_assignment",
                    vec![
                        RpcArg::text(accepted_claim_id),
                        RpcArg::text("Fictional cancellation"),
                        RpcArg::text(random_uuid()),
                    ],
                    "aal1",
                )
                .await?;
                save(
                    &random_uuid(),
                    window(starts, ends, "unavailable", false),
                    0,
                    &teacher,
                )
                .await?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)\n                         from public.assignment_sessions\n                         where claim_id = '{accepted_claim_id}'\n                           and released_at is not null\n                           and starts_at = '{starts}'::timestamptz and ends_at='{ends}'::timestamptz"
                    ))
                    .await?,
                    "1"
                );

                count += 1;
                println!(
                    "PASS An unavailable edit cannot cover an accepted assignment; cancellation releases time without mutating its interval"
                );
            }

            // Case 7: A simultaneous actual claim and blockout have one winner with no partially accepted graph
            {
                let starts = "2041-05-01T08:00:00Z";
                let ends = "2041-05-01T09:00:00Z";
                let job_val = create(json!([{ "starts_at": starts, "ends_at": ends }])).await?;
                let job = job_val
                    .as_str()
                    .ok_or_else(|| QaError::new("expected job id"))?;
                let block = random_uuid();
                let (booking, blocking) = tokio::join!(
                    claim(job),
                    save(
                        &block,
                        window(starts, ends, "unavailable", false),
                        0,
                        &teacher
                    ),
                );
                let accepted = booking
                    .as_ref()
                    .is_ok_and(|val| val["status"] == "confirmed");
                let blocked = blocking.is_ok();
                assert_ne!(accepted, blocked);
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)\n                         from public.job_claims\n                         where job_id = '{job}'\n                           and status = 'confirmed'"
                    ))
                    .await?,
                    if accepted { "1" } else { "0" }
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)\n                         from public.lecturer_availability\n                         where id = '{block}'"
                    ))
                    .await?,
                    if blocked { "1" } else { "0" }
                );

                count += 1;
                println!(
                    "PASS A simultaneous actual claim and blockout have one winner with no partially accepted graph"
                );
            }

            // Case 8: Own removal is versioned and old suspended tokens and anonymous calls remain denied
            {
                let err = rpc(
                    &peer,
                    "remove_lecturer_availability",
                    vec![RpcArg::text(&id), RpcArg::Int(3)],
                    "aal1",
                )
                .await
                .expect_err("expected Availability access denied");
                assert!(err.matches("Availability access denied"), "{err}");
                rpc(
                    &teacher,
                    "remove_lecturer_availability",
                    vec![RpcArg::text(&id), RpcArg::Int(3)],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*)\n                         from public.lecturer_availability\n                         where id = '{id}'"
                    ))
                    .await?,
                    "0"
                );
                db.sql(&format!(
                    "update public.profiles\n                     set active= false\n                     where id = '{teacher}'"
                ))
                .await?;
                let err = rpc(
                    &teacher,
                    "my_availability",
                    vec![RpcArg::text("2041-01-01"), RpcArg::text("2041-02-01")],
                    "aal1",
                )
                .await
                .expect_err("expected Active login required");
                assert!(err.matches("Active login required"), "{err}");
                let err = save(&random_uuid(), first, 0, &teacher)
                    .await
                    .expect_err("expected Active lecturer account required");
                assert!(err.matches("Active lecturer account required"), "{err}");
                assert_eq!(
                    db.actor(&teacher, "select count(*) from public.lecturer_availability")
                        .await?,
                    "0"
                );
                let err = db
                    .sql("set role anon;select public.my_availability('2041-01-01','2041-02-01')")
                    .await
                    .expect_err("expected permission denied");
                assert!(err.matches("permission denied"), "{err}");

                count += 1;
                println!(
                    "PASS Own removal is versioned and old suspended tokens and anonymous calls remain denied"
                );
            }

            println!("{count} availability PostgreSQL checks passed.");
            Ok(())
        },
    )
    .await
    .expect("db_availability failed");
}

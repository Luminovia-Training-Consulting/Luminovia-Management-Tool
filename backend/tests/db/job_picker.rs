//! Ported from `scripts/job-picker-db-tests.mjs`.
//! Actual UUID-database checks; no external services or default database writes.

use std::collections::HashSet;

use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::qa;
use crate::qa::QaError;
use crate::qa::contracts::rpc_response;
use crate::qa::db::{TestDatabase, q, with_default_test_database};
use crate::qa::util::random_uuid;

#[derive(Default)]
struct PickerOpts<'a> {
    search: &'a str,
    cursor: Option<Value>,
    limit: i64,
    selected: Option<&'a str>,
    aal: &'a str,
}

impl<'a> PickerOpts<'a> {
    fn new() -> Self {
        Self {
            search: "",
            cursor: None,
            limit: 100,
            selected: None,
            aal: "aal1",
        }
    }
}

fn assert_err_code(res: Result<impl std::fmt::Debug, QaError>, code: &str) {
    let err = res.expect_err(&format!("expected error matching {code}"));
    assert!(err.matches(code), "expected {code}, got {err}");
}

fn parse_timestamp_ms(raw: &str) -> Result<i128, QaError> {
    let dt = OffsetDateTime::parse(raw, &Rfc3339)
        .or_else(|_| {
            let normalized = if let Some(utc) = raw.strip_suffix("+00") {
                format!("{}Z", utc.replace(' ', "T"))
            } else {
                raw.replace(' ', "T")
            };
            OffsetDateTime::parse(&normalized, &Rfc3339)
        })
        .map_err(|e| QaError::new(format!("invalid timestamp {raw:?}: {e}")))?;
    Ok(dt.unix_timestamp_nanos() / 1_000_000)
}

#[tokio::test]
async fn db_job_picker() {
    if !qa::require_portal_test_mode("db_job_picker") {
        return;
    }

    let mut checks = 0_usize;
    with_default_test_database("job_picker", |db: std::sync::Arc<TestDatabase>| async move {
        let admin = random_uuid();
        let teacher = random_uuid();
        let course_only = random_uuid();
        let files_only = random_uuid();
        let learner = random_uuid();
        let org = random_uuid();
        let template = random_uuid();
        let old_template = random_uuid();

        let user_values = [&admin, &teacher, &course_only, &files_only, &learner]
            .iter()
            .enumerate()
            .map(|(i, id)| format!("('{id}','picker-{i}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
         values {user_values};
        insert into public.user_roles(user_id, role)
        values ('{admin}', 'admin'),
               ('{teacher}', 'lecturer'),
               ('{course_only}', 'participant'),
               ('{course_only}', 'client'),
               ('{files_only}', 'senior_lecturer'),
               ('{learner}', 'client');
        insert into public.role_permissions(role, permission)
        values ('participant', 'courses.manage'),
               ('senior_lecturer', 'jobs.manage');
        insert into public.organisations(id, name)
        values ('{org}', 'Fictional course organisation');
        insert into public.course_templates(id, title)
        values ('{template}', 'Fictional generic course'),
               ('{old_template}', 'Older literal %_ course');
        insert into public.course_runs(id, template_id, organisation_id, created_at)
        select ('e8000000-0000-4000-8000-' || lpad(n::text, 12, '0'))::uuid,case when n = 1 then '{old_template}'::uuid else '{template}'::uuid end, '{org}', '2040-01-01T00:00:00Z'
        from generate_series(1, 1057) n;
        insert into public.jobs(id, course_run_id, title, customer_name, delivery_type, status, amount, total_amount, currency, rate_unit, terms, created_at)
        select ('d8000000-0000-4000-8000-' || lpad(n::text, 12, '0'))::uuid,case when n <= 1057 then ('e8000000-0000-4000-8000-' || lpad(n::text, 12, '0'))::uuid when n > 1060 then 'e8000000-0000-4000-8000-000000000001'::uuid else null end,
               case when n = 1 then 'SECRET %_ job description' else 'Hidden commercial offer ' || n end,
               'Hidden job customer',
               'online',
               case when n%2=0 then 'draft' else 'archived' end,
               99,
               999,
               'EUR',
               'fixed_total',
               'Fictional private terms',
               '2040-01-01T00:00:00Z'
        from generate_series(1, 1062) n;"
        ))
        .await?;

        db.sql(
            "insert into public.course_sessions(course_run_id,starts_at,ends_at)values('e8000000-0000-4000-8000-000000000001','2060-01-02T08:00:00Z','2060-01-02T10:00:00Z'),('e8000000-0000-4000-8000-000000000001','2060-01-01T08:00:00Z','2060-01-01T10:00:00Z');insert into public.job_sessions(job_id,starts_at,ends_at)values('d8000000-0000-4000-8000-000000000001','2060-01-01T08:00:00Z','2060-01-01T10:00:00Z')",
        )
        .await?;

        let picker = |who: &str, purpose: &str, opts: PickerOpts<'_>| {
            let db = db.clone();
            let who = who.to_owned();
            let purpose = purpose.to_owned();
            let search = opts.search.to_owned();
            let cursor = opts.cursor;
            let limit = opts.limit;
            let selected = opts.selected.map(str::to_owned);
            let aal = opts.aal.to_owned();
            async move {
                let cursor_sql = match cursor {
                    Some(c) => format!("{}::jsonb", q(&serde_json::to_string(&c)?)),
                    None => "null".to_owned(),
                };
                let selected_sql = match selected {
                    Some(s) => format!("{}::uuid", q(&s)),
                    None => "null".to_owned(),
                };
                let raw = db
                    .actor_with_aal(
                        &who,
                        &aal,
                        &format!(
                            "select public.job_picker({},{},{cursor_sql},{limit},{selected_sql})",
                            q(&purpose),
                            q(&search),
                        ),
                    )
                    .await?;
                let parsed: Value = serde_json::from_str(&raw)?;
                rpc_response("job_picker", 200, &parsed)?;
                Ok::<Value, QaError>(parsed)
            }
        };

        let all = |purpose: &str| {
            let admin = admin.clone();
            let purpose = purpose.to_owned();
            async move {
                let mut cursor: Option<Value> = None;
                let mut items: Vec<Value> = Vec::new();
                loop {
                    let page = picker(
                        &admin,
                        &purpose,
                        PickerOpts {
                            cursor,
                            ..PickerOpts::new()
                        },
                    )
                    .await?;
                    let batch = page["items"]
                        .as_array()
                        .ok_or_else(|| QaError::new("expected items array"))?;
                    assert!(batch.len() <= 100);
                    let next = match page.get("next_cursor") {
                        Some(v) if !v.is_null() => Some(v.clone()),
                        _ => None,
                    };
                    assert_eq!(page["has_more"], json!(next.is_some()));
                    items.extend(batch.iter().cloned());
                    cursor = next;
                    if cursor.is_none() {
                        break;
                    }
                }
                Ok::<Vec<Value>, QaError>(items)
            }
        };

        // Group 1
        {
            let jobs = all("job_attachment").await?;
            assert_eq!(jobs.len(), 1062);
            let job_ids: Vec<&str> = jobs
                .iter()
                .map(|j| j["id"].as_str().unwrap_or_default())
                .collect();
            let unique_jobs: HashSet<&str> = job_ids.iter().copied().collect();
            assert_eq!(unique_jobs.len(), 1062);
            let mut sorted_rev_jobs = job_ids.clone();
            sorted_rev_jobs.sort();
            sorted_rev_jobs.reverse();
            assert_eq!(job_ids, sorted_rev_jobs);

            let courses = all("participant_course").await?;
            assert_eq!(courses.len(), 1057);
            let run_ids: Vec<&str> = courses
                .iter()
                .map(|j| j["course_run_id"].as_str().unwrap_or_default())
                .collect();
            let unique_runs: HashSet<&str> = run_ids.iter().copied().collect();
            assert_eq!(unique_runs.len(), 1057);
            let mut sorted_rev_runs = run_ids.clone();
            sorted_rev_runs.sort();
            sorted_rev_runs.reverse();
            assert_eq!(run_ids, sorted_rev_runs);
            assert_eq!(
                courses.last().and_then(|c| c["id"].as_str()),
                Some("d8000000-0000-4000-8000-000000000001")
            );
            checks += 1;
            println!(
                "PASS More than1000 equal-timestamp jobs and course runs page completely without duplicate course choices"
            );
        }

        // Group 2
        {
            for who in [&teacher, &learner] {
                for purpose in ["job_attachment", "participant_course"] {
                    assert_err_code(picker(who, purpose, PickerOpts::new()).await, "42501");
                }
            }
            for purpose in ["job_attachment", "participant_course"] {
                let res = picker(
                    &admin,
                    purpose,
                    PickerOpts {
                        aal: "aal1",
                        ..PickerOpts::new()
                    },
                )
                .await?;
                assert!(res["items"].is_array());
            }
            assert_eq!(
                picker(&course_only, "participant_course", PickerOpts::new()).await?["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected items array"))?
                    .len(),
                100
            );
            assert_err_code(
                picker(&course_only, "job_attachment", PickerOpts::new()).await,
                "42501",
            );
            assert_eq!(
                db.actor_with_aal(&course_only, "aal1", "select private.lecturer_actor()")
                    .await?,
                "f"
            );
            assert_eq!(
                picker(&files_only, "job_attachment", PickerOpts::new()).await?["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected items array"))?
                    .len(),
                100
            );
            assert_err_code(
                picker(&files_only, "participant_course", PickerOpts::new()).await,
                "42501",
            );
            checks += 1;
            println!(
                "PASS Current purpose capability and permission govern choices independently of marketplace roles or job statuses"
            );
        }

        // Group 3
        {
            let page = picker(
                &course_only,
                "participant_course",
                PickerOpts {
                    search: "%_",
                    selected: Some("d8000000-0000-4000-8000-000000001062"),
                    ..PickerOpts::new()
                },
            )
            .await?;
            let items = page["items"]
                .as_array()
                .ok_or_else(|| QaError::new("expected items array"))?;
            assert_eq!(items.len(), 1);
            assert_eq!(items[0]["title"], json!("Older literal %_ course"));
            assert_eq!(
                items[0]["customer_name"],
                json!("Fictional course organisation")
            );
            assert_eq!(
                page["selected"]["id"],
                json!("d8000000-0000-4000-8000-000000001062")
            );
            assert_eq!(page["selected"]["title"], items[0]["title"]);
            let starts_at_str = page["selected"]["starts_at"]
                .as_str()
                .ok_or_else(|| QaError::new("expected selected.starts_at string"))?;
            assert_eq!(
                parse_timestamp_ms(starts_at_str)?,
                parse_timestamp_ms("2060-01-01T08:00:00Z")?
            );
            assert_eq!(page["selected"]["time_zone"], json!("Europe/Berlin"));
            let mut selected_keys: Vec<&str> = page["selected"]
                .as_object()
                .ok_or_else(|| QaError::new("expected selected object"))?
                .keys()
                .map(String::as_str)
                .collect();
            selected_keys.sort();
            assert_eq!(
                selected_keys,
                vec![
                    "course_run_id",
                    "customer_name",
                    "id",
                    "starts_at",
                    "time_zone",
                    "title",
                ]
            );
            assert!(!serde_json::to_string(&page)?.contains("SECRET"));
            assert_eq!(
                picker(
                    &course_only,
                    "participant_course",
                    PickerOpts {
                        search: "SECRET %_",
                        ..PickerOpts::new()
                    },
                )
                .await?["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected items array"))?
                    .len(),
                0
            );
            assert_eq!(
                picker(
                    &admin,
                    "job_attachment",
                    PickerOpts {
                        search: "SECRET %_",
                        ..PickerOpts::new()
                    },
                )
                .await?["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected items array"))?
                    .len(),
                1
            );
            assert_eq!(
                picker(
                    &admin,
                    "job_attachment",
                    PickerOpts {
                        search: "SECRET %X",
                        ..PickerOpts::new()
                    },
                )
                .await?["items"]
                    .as_array()
                    .ok_or_else(|| QaError::new("expected items array"))?
                    .len(),
                0
            );
            assert_eq!(
                picker(
                    &course_only,
                    "participant_course",
                    PickerOpts {
                        selected: Some("d8000000-0000-4000-8000-000000001059"),
                        ..PickerOpts::new()
                    },
                )
                .await?["selected"],
                Value::Null
            );
            checks += 1;
            println!(
                "PASS Course metadata never projects or searches hidden commercial job text and resolves a selected real job without N+1"
            );
        }

        // Group 4
        {
            let first = picker(
                &admin,
                "job_attachment",
                PickerOpts {
                    limit: 1,
                    ..PickerOpts::new()
                },
            )
            .await?;
            let next_cursor = first["next_cursor"].clone();
            assert_err_code(
                picker(
                    &admin,
                    "participant_course",
                    PickerOpts {
                        cursor: Some(next_cursor.clone()),
                        ..PickerOpts::new()
                    },
                )
                .await,
                "22023",
            );
            assert_err_code(
                picker(
                    &admin,
                    "job_attachment",
                    PickerOpts {
                        cursor: Some(next_cursor.clone()),
                        search: "changed",
                        ..PickerOpts::new()
                    },
                )
                .await,
                "22023",
            );
            for (k, v) in [
                ("id", Value::Null),
                ("at", json!("infinity")),
                ("at", json!("2040-01-01")),
                ("unknown", json!(true)),
            ] {
                let mut tampered = next_cursor.clone();
                if let Some(obj) = tampered.as_object_mut() {
                    obj.insert(k.to_owned(), v);
                }
                assert_err_code(
                    picker(
                        &admin,
                        "job_attachment",
                        PickerOpts {
                            cursor: Some(tampered),
                            ..PickerOpts::new()
                        },
                    )
                    .await,
                    "22023",
                );
            }
            assert_err_code(
                picker(
                    &admin,
                    "job_attachment",
                    PickerOpts {
                        limit: 101,
                        ..PickerOpts::new()
                    },
                )
                .await,
                "22023",
            );
            let long_search = "x".repeat(161);
            assert_err_code(
                picker(
                    &admin,
                    "job_attachment",
                    PickerOpts {
                        search: &long_search,
                        ..PickerOpts::new()
                    },
                )
                .await,
                "22023",
            );
            assert_err_code(
                picker(&admin, "marketplace", PickerOpts::new()).await,
                "22023",
            );
            checks += 1;
            println!(
                "PASS Cursors bind literal search and purpose, complete finite tuples and bounded input"
            );
        }

        // Group 5
        {
            db.actor(
                &admin,
                &format!(
                    "select public.set_company_premium({},true,0,{})",
                    q(&org),
                    q(&random_uuid()),
                ),
            )
            .await?;
            let selected = picker(
                &course_only,
                "participant_course",
                PickerOpts {
                    search: "%_",
                    ..PickerOpts::new()
                },
            )
            .await?["items"][0]
                .clone();
            let selected_id = selected["id"]
                .as_str()
                .ok_or_else(|| QaError::new("expected selected.id"))?;
            let selected_run_id = selected["course_run_id"]
                .as_str()
                .ok_or_else(|| QaError::new("expected selected.course_run_id"))?;
            let room = db
                .actor_with_aal(
                    &course_only,
                    "aal1",
                    &format!(
                        "select public.create_chat_group('Fictional participant channel','{{}}'::uuid[],'participant_course','{selected_id}')"
                    ),
                )
                .await?;
            assert_eq!(
                db.sql(&format!(
                    "select course_run_id
                     from public.chat_rooms
                     where id = '{room}'"
                ))
                .await?,
                selected_run_id
            );
            assert_eq!(
                db.sql(&format!(
                    "select job_id is null
                     from public.chat_rooms
                     where id = '{room}'"
                ))
                .await?,
                "t"
            );
            assert_err_code(
                db.actor_with_aal(
                    &course_only,
                    "aal1",
                    "select public.create_chat_group('Fictional duplicate','{}'::uuid[],'participant_course','d8000000-0000-4000-8000-000000001062')",
                )
                .await,
                "23505",
            );
            let upload_raw = db
                .actor_with_aal(
                    &files_only,
                    "aal1",
                    &format!(
                        "select public.reserve_document('Fictional-picker.txt','text/plain',12,'job_after','material',null,'d8000000-0000-4000-8000-000000000001','{}',null,null)",
                        random_uuid()
                    ),
                )
                .await?;
            let upload: Value = serde_json::from_str(&upload_raw)?;
            let doc_id = upload["document_id"]
                .as_str()
                .ok_or_else(|| QaError::new("expected upload.document_id"))?;
            assert_eq!(
                db.sql(&format!(
                    "select job_id
                     from public.documents
                     where id = '{doc_id}'"
                ))
                .await?,
                "d8000000-0000-4000-8000-000000000001"
            );
            checks += 1;
            println!(
                "PASS Selected IDs connect to existing whole upload/channel actions without weakening participant commercial privacy"
            );
        }

        // Group 6
        {
            db.actor_with_aal(
                &admin,
                "aal1",
                &format!("select public.set_account_roles('{course_only}',array['client'])"),
            )
            .await?;
            assert_err_code(
                picker(&course_only, "participant_course", PickerOpts::new()).await,
                "42501",
            );
            db.actor_with_aal(
                &admin,
                "aal1",
                &format!("select public.set_user_active('{files_only}',false)"),
            )
            .await?;
            assert_err_code(
                picker(&files_only, "job_attachment", PickerOpts::new()).await,
                "42501",
            );
            assert_eq!(
                db.sql(
                    "select has_function_privilege('authenticated','private.job_picker_candidates(text,text)','execute')"
                )
                .await?,
                "f"
            );
            assert_eq!(
                db.sql(
                    "select count(*)from pg_proc p join pg_namespace n on n.oid=p.pronamespace where n.nspname in('public','private')and has_function_privilege('anon',p.oid,'execute')and p.oid not in(to_regprocedure('public.require_portal_access()'),to_regprocedure('private.require_portal_access()'),to_regprocedure('public.installation_capabilities()'),to_regprocedure('private.installation_capability_projection()'),coalesce(to_regprocedure('public.academy_public_branding()')::oid,0),coalesce(to_regprocedure('private.academy_public_branding()')::oid,0),coalesce(to_regprocedure('public.academy_public_brand_links()')::oid,0),coalesce(to_regprocedure('private.academy_public_brand_links()')::oid,0),coalesce(to_regprocedure('public.academy_public_logo()')::oid,0),coalesce(to_regprocedure('private.academy_public_logo()')::oid,0),coalesce(to_regprocedure('public.academy_pwa_icon()')::oid,0),coalesce(to_regprocedure('private.academy_pwa_icon()')::oid,0))"
                )
                .await?,
                "0"
            );
            checks += 1;
            println!(
                "PASS Role withdrawal/suspension and anonymous/internal helper ACL remain authoritative"
            );
        }

        Ok(checks)
    })
    .await
    .map(|n| println!("{n} scoped job-picker PostgreSQL groups passed."))
    .expect("db_job_picker failed");
}

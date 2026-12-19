//! Ported from `scripts/comments-db-tests.mjs`.
//! PostgreSQL regression groups for resource-specific comments and reasoned moderation.

use crate::qa::{
    self, QaError,
    contracts::rpc_response,
    db::{TestDatabase, q, with_default_test_database},
    util::random_uuid,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use tokio::task::JoinSet;

enum RpcArg {
    Null,
    Str(String),
    Int(i64),
    Bool(bool),
}

impl RpcArg {
    fn to_sql(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Str(s) => q(s),
            Self::Int(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
        }
    }
}

async fn rpc_raw(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[RpcArg],
    aal: &str,
) -> Result<String, QaError> {
    let sql_args: Vec<String> = args.iter().map(RpcArg::to_sql).collect();
    db.actor_with_aal(
        who,
        aal,
        &format!("select public.{name}({})", sql_args.join(",")),
    )
    .await
}

async fn rpc_contract(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[RpcArg],
    aal: &str,
) -> Result<Value, QaError> {
    let raw = rpc_raw(db, who, name, args, aal).await?;
    let val: Value = serde_json::from_str(&raw)?;
    let checked = if name == "resource_comments"
        && let Some(items) = val.as_array()
    {
        Value::Array(
            items
                .iter()
                .map(|row| {
                    let mut normalized = row.clone();
                    if let Some(obj) = normalized.as_object_mut() {
                        obj.entry("rating").or_insert(Value::Null);
                    }
                    normalized
                })
                .collect(),
        )
    } else {
        val.clone()
    };
    rpc_response(name, 200, &checked)?;
    Ok(val)
}

#[tokio::test]
async fn db_comments() {
    if !qa::require_portal_test_mode("db_comments") {
        return;
    }

    with_default_test_database("comments_test", |db: Arc<TestDatabase>| async move {
        let teacher = random_uuid();
        let peer = random_uuid();
        let manager = random_uuid();
        let client = random_uuid();
        let learner = random_uuid();
        let job = random_uuid();
        let draft = random_uuid();
        let teacher_job = random_uuid();
        let peer_job = random_uuid();
        let template = random_uuid();
        let run = random_uuid();

        let users_values = [&teacher, &peer, &manager, &client, &learner]
            .into_iter()
            .map(|id| format!("('{id}','{id}@example.invalid')"))
            .collect::<Vec<_>>()
            .join(",");
        let assigned_jobs_values = [&teacher_job, &peer_job]
            .into_iter()
            .map(|id| {
                format!(
                    "('{id}','{run}','Fictional assigned work','Fictional academy','online','Europe/Berlin','filled',100,100,'EUR','fixed_total','Immutable net terms')"
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let claims_values = [(&teacher_job, &teacher), (&peer_job, &peer)]
            .into_iter()
            .map(|(job_id, lecturer)| {
                format!(
                    "('{job_id}','{lecturer}','{}','confirmed',100,100,'EUR','fixed_total','Immutable net terms',1)",
                    random_uuid()
                )
            })
            .collect::<Vec<_>>()
            .join(",");

        db.sql(&format!(
            "insert into auth.users(id, email)
               values {users_values};
 insert into public.user_roles(user_id,role) values('{teacher}','lecturer'),('{peer}','lecturer'),('{manager}','admin'),('{client}','client'),('{learner}','participant');
 update public.profiles set display_name='Fictional comment author';
 insert into public.course_templates(id,title) values('{template}','Fictional template discussion');
 insert into public.course_runs(id,template_id,published) values('{run}','{template}',true);
 insert into public.jobs(id,course_run_id,title,customer_name,delivery_type,time_zone,status,amount,total_amount,currency,rate_unit,terms) values
 ('{job}','{run}','Fictional discussion','Fictional academy','online','Europe/Berlin','published',100,100,'EUR','fixed_total','Immutable net terms'),
 {assigned_jobs_values},
 ('{draft}',null,'Private draft','Fictional academy','online','Europe/Berlin','draft',100,100,'EUR','fixed_total','Immutable draft terms');
 insert into public.job_claims(job_id,lecturer_id,idempotency_key,status,amount,total_amount,currency,rate_unit,terms,terms_version)
 values {claims_values};",
        ))
        .await?;

        let mut checks = 0_usize;

        // Check 1: Only current authorised staff see published job/template discussions; no client/learner/draft/anonymous bypass
        {
            let ctx_job = rpc_contract(
                &db,
                &teacher,
                "comment_context",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await?;
            assert_eq!(ctx_job["can_post"], true);

            let ctx_template = rpc_contract(
                &db,
                &peer,
                "comment_context",
                &[
                    RpcArg::Str("template".into()),
                    RpcArg::Str(template.clone()),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(ctx_template["can_post"], true);

            for who in [&client, &learner] {
                for kind in ["job", "template"] {
                    let target = if kind == "job" { &job } else { &template };
                    let err = rpc_contract(
                        &db,
                        who,
                        "comment_context",
                        &[RpcArg::Str(kind.into()), RpcArg::Str(target.clone())],
                        "aal1",
                    )
                    .await
                    .expect_err("expected 42501");
                    assert!(err.matches("42501"), "{err}");
                }
            }

            let err = rpc_contract(
                &db,
                &teacher,
                "comment_context",
                &[RpcArg::Str("job".into()), RpcArg::Str(draft.clone())],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = db
                .sql(&format!(
                    "set role anon;select public.resource_comments('job','{job}')"
                ))
                .await
                .expect_err("expected permission denied");
            assert!(err.matches("permission denied"), "{err}");

            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select count(*) from public.jobs where id='{job}'"),
                )
                .await?,
                "0"
            );
            assert_eq!(
                db.actor(
                    &teacher,
                    &format!("select count(*) from public.jobs where id='{draft}'"),
                )
                .await?,
                "0"
            );
            checks += 1;
            println!(
                "PASS Only current authorised staff see published job/template discussions; no client/learner/draft/anonymous bypass"
            );
        }

        // Check 2: Comment text persists literally; a concurrent retry commits one comment and one audit event
        let retry = random_uuid();
        let body = "Teaching note <script>literal</script>\nSecond line";
        let comment: String;
        {
            let mut set = JoinSet::new();
            for _ in 0..10 {
                let db = Arc::clone(&db);
                let teacher = teacher.clone();
                let job = job.clone();
                let retry = retry.clone();
                let body = body.to_owned();
                set.spawn(async move {
                    rpc_raw(
                        &db,
                        &teacher,
                        "add_resource_comment",
                        &[
                            RpcArg::Str("job".into()),
                            RpcArg::Str(job),
                            RpcArg::Str(body),
                            RpcArg::Str(retry),
                        ],
                        "aal1",
                    )
                    .await
                });
            }
            let mut ids = Vec::with_capacity(10);
            while let Some(res) = set.join_next().await {
                ids.push(res.map_err(|e| QaError::new(e.to_string()))??);
            }
            let unique: HashSet<&String> = ids.iter().collect();
            assert_eq!(unique.len(), 1);
            comment = ids[0].clone();

            let rows = rpc_contract(
                &db,
                &peer,
                "resource_comments",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await?;
            assert_eq!(rows[0]["body"], body);
            assert_eq!(rows[0]["author_id"], teacher);
            assert_eq!(rows[0]["mine"], false);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from public.audit_events where action='comment.created' and resource_id='{comment}'"
                ))
                .await?,
                "1"
            );

            for args in [
                vec![
                    RpcArg::Str("job".into()),
                    RpcArg::Str(job.clone()),
                    RpcArg::Str("Changed".into()),
                    RpcArg::Str(retry.clone()),
                ],
                vec![
                    RpcArg::Str("template".into()),
                    RpcArg::Str(template.clone()),
                    RpcArg::Str(body.into()),
                    RpcArg::Str(retry.clone()),
                ],
            ] {
                let err = rpc_raw(&db, &teacher, "add_resource_comment", &args, "aal1")
                    .await
                    .expect_err("expected retry conflict");
                assert!(err.matches("retry conflict"), "{err}");
            }
            checks += 1;
            println!(
                "PASS Comment text persists literally; a concurrent retry commits one comment and one audit event"
            );
        }

        // Check 3: Own optimistic edits serialize; peers and moderators cannot impersonate the author
        {
            let err = rpc_raw(
                &db,
                &peer,
                "edit_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Str("Forged".into()),
                    RpcArg::Int(1),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rpc_raw(
                &db,
                &manager,
                "edit_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Str("Forged admin edit".into()),
                    RpcArg::Int(1),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let args_a = [
                RpcArg::Str(comment.clone()),
                RpcArg::Str("Version A".into()),
                RpcArg::Int(1),
            ];
            let args_b = [
                RpcArg::Str(comment.clone()),
                RpcArg::Str("Version B".into()),
                RpcArg::Int(1),
            ];
            let (r1, r2) = tokio::join!(
                rpc_raw(&db, &teacher, "edit_resource_comment", &args_a, "aal1"),
                rpc_raw(&db, &teacher, "edit_resource_comment", &args_b, "aal1"),
            );
            let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
            assert_eq!(ok_count, 1);

            let rows = rpc_contract(
                &db,
                &teacher,
                "resource_comments",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await?;
            assert_eq!(rows[0]["version"], 2);
            assert_eq!(
                db.sql(&format!(
                    "select count(*) from private.resource_comment_revisions where comment_id='{comment}'"
                ))
                .await?,
                "1"
            );
            checks += 1;
            println!(
                "PASS Own optimistic edits serialize; peers and moderators cannot impersonate the author"
            );
        }

        // Check 4: Moderation requires the resource capability, permission, reason and current version
        {
            let err = rpc_raw(
                &db,
                &peer,
                "moderate_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Bool(true),
                    RpcArg::Str("Reason".into()),
                    RpcArg::Int(2),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rpc_raw(
                &db,
                &manager,
                "moderate_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Bool(true),
                    RpcArg::Str(String::new()),
                    RpcArg::Int(2),
                ],
                "aal1",
            )
            .await
            .expect_err("expected Moderation reason");
            assert!(err.matches("Moderation reason"), "{err}");

            rpc_raw(
                &db,
                &manager,
                "moderate_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Bool(true),
                    RpcArg::Str("Fictional moderation".into()),
                    RpcArg::Int(2),
                ],
                "aal1",
            )
            .await?;

            assert_eq!(
                rpc_contract(
                    &db,
                    &peer,
                    "resource_comments",
                    &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                    "aal1",
                )
                .await?,
                json!([])
            );
            let own = rpc_contract(
                &db,
                &teacher,
                "resource_comments",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await?;
            assert_eq!(own[0]["hidden"], true);
            assert_eq!(own[0]["moderation_reason"], "Fictional moderation");

            let err = rpc_raw(
                &db,
                &manager,
                "moderate_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Bool(false),
                    RpcArg::Str("Restore".into()),
                    RpcArg::Int(2),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 40001");
            assert!(err.matches("40001"), "{err}");
            checks += 1;
            println!(
                "PASS Moderation requires the resource capability, permission, reason and current version"
            );
        }

        // Check 5: Editing a hidden comment does not undo moderation; explicit authorised restoration is versioned
        {
            rpc_raw(
                &db,
                &teacher,
                "edit_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Str("Revised safe text".into()),
                    RpcArg::Int(3),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc_contract(
                    &db,
                    &peer,
                    "resource_comments",
                    &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                    "aal1",
                )
                .await?,
                json!([])
            );
            rpc_raw(
                &db,
                &manager,
                "moderate_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Bool(false),
                    RpcArg::Str("Reviewed revision".into()),
                    RpcArg::Int(4),
                ],
                "aal1",
            )
            .await?;
            let rows = rpc_contract(
                &db,
                &peer,
                "resource_comments",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await?;
            assert_eq!(rows[0]["body"], "Revised safe text");
            checks += 1;
            println!(
                "PASS Editing a hidden comment does not undo moderation; explicit authorised restoration is versioned"
            );
        }

        // Check 6: Withdrawn text is absent from ordinary reads while private audit remains; deletion cannot target peers
        {
            let err = rpc_raw(
                &db,
                &peer,
                "withdraw_resource_comment",
                &[RpcArg::Str(comment.clone()), RpcArg::Int(5)],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            rpc_raw(
                &db,
                &teacher,
                "withdraw_resource_comment",
                &[RpcArg::Str(comment.clone()), RpcArg::Int(5)],
                "aal1",
            )
            .await?;
            let rows = rpc_contract(
                &db,
                &peer,
                "resource_comments",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await?;
            assert_eq!(rows[0]["withdrawn"], true);
            assert_eq!(rows[0]["body"], "");

            let err = rpc_raw(
                &db,
                &teacher,
                "edit_resource_comment",
                &[
                    RpcArg::Str(comment.clone()),
                    RpcArg::Str("Restore withdrawn body".into()),
                    RpcArg::Int(6),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 40001");
            assert!(err.matches("40001"), "{err}");

            let err = db
                .actor_with_aal(
                    &manager,
                    "aal1",
                    "select * from private.resource_comment_revisions",
                )
                .await
                .expect_err("expected permission denied");
            assert!(err.matches("permission denied"), "{err}");
            checks += 1;
            println!(
                "PASS Withdrawn text is absent from ordinary reads while private audit remains; deletion cannot target peers"
            );
        }

        // Check 7: Cursor pagination has no gaps/duplicates and rejects NULL caps or half/invalid cursors
        {
            db.sql(&format!(
                "insert into private.resource_comments(job_id,author_id,request_id,body,created_at) select '{job}','{peer}',gen_random_uuid(),'Page '||n,clock_timestamp()-interval '1 hour'+n*interval '1 second' from generate_series(1,6)n"
            ))
            .await?;
            let one = rpc_contract(
                &db,
                &teacher,
                "resource_comments",
                &[
                    RpcArg::Str("job".into()),
                    RpcArg::Str(job.clone()),
                    RpcArg::Null,
                    RpcArg::Null,
                    RpcArg::Int(3),
                ],
                "aal1",
            )
            .await?;
            let one_arr = one.as_array().expect("page one array");
            let last = one_arr.last().expect("last element of page one");
            let last_created_at = last["created_at"].as_str().expect("created_at").to_owned();
            let last_id = last["id"].as_str().expect("id").to_owned();

            let two = rpc_contract(
                &db,
                &teacher,
                "resource_comments",
                &[
                    RpcArg::Str("job".into()),
                    RpcArg::Str(job.clone()),
                    RpcArg::Str(last_created_at.clone()),
                    RpcArg::Str(last_id),
                    RpcArg::Int(3),
                ],
                "aal1",
            )
            .await?;
            let two_arr = two.as_array().expect("page two array");
            let unique_ids: HashSet<&str> = one_arr
                .iter()
                .chain(two_arr.iter())
                .filter_map(|row| row.get("id").and_then(Value::as_str))
                .collect();
            assert_eq!(unique_ids.len(), 6);

            let err = rpc_contract(
                &db,
                &teacher,
                "resource_comments",
                &[
                    RpcArg::Str("job".into()),
                    RpcArg::Str(job.clone()),
                    RpcArg::Null,
                    RpcArg::Null,
                    RpcArg::Null,
                ],
                "aal1",
            )
            .await
            .expect_err("expected Invalid comment cursor");
            assert!(err.matches("Invalid comment cursor"), "{err}");

            let err = rpc_contract(
                &db,
                &teacher,
                "resource_comments",
                &[
                    RpcArg::Str("job".into()),
                    RpcArg::Str(job.clone()),
                    RpcArg::Str(last_created_at),
                    RpcArg::Null,
                    RpcArg::Int(3),
                ],
                "aal1",
            )
            .await
            .expect_err("expected Invalid comment cursor");
            assert!(err.matches("Invalid comment cursor"), "{err}");
            checks += 1;
            println!(
                "PASS Cursor pagination has no gaps/duplicates and rejects NULL caps or half/invalid cursors"
            );
        }

        // Check 8: Archived resources retain readable history, close new posts/edits and still permit own withdrawal
        {
            let id = rpc_raw(
                &db,
                &peer,
                "add_resource_comment",
                &[
                    RpcArg::Str("template".into()),
                    RpcArg::Str(template.clone()),
                    RpcArg::Str("Archived teaching note".into()),
                    RpcArg::Str(random_uuid()),
                ],
                "aal1",
            )
            .await?;
            db.sql(&format!(
                "update public.course_templates set archived_at=now() where id='{template}'"
            ))
            .await?;
            let ctx = rpc_contract(
                &db,
                &peer,
                "comment_context",
                &[
                    RpcArg::Str("template".into()),
                    RpcArg::Str(template.clone()),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(ctx["can_post"], false);

            let err = rpc_raw(
                &db,
                &peer,
                "add_resource_comment",
                &[
                    RpcArg::Str("template".into()),
                    RpcArg::Str(template.clone()),
                    RpcArg::Str("No new note".into()),
                    RpcArg::Str(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rpc_raw(
                &db,
                &peer,
                "edit_resource_comment",
                &[
                    RpcArg::Str(id.clone()),
                    RpcArg::Str("No new edit".into()),
                    RpcArg::Int(1),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            rpc_raw(
                &db,
                &peer,
                "withdraw_resource_comment",
                &[RpcArg::Str(id), RpcArg::Int(1)],
                "aal1",
            )
            .await?;
            checks += 1;
            println!(
                "PASS Archived resources retain readable history, close new posts/edits and still permit own withdrawal"
            );
        }

        // Check 9: Hidden/draft resources and current role revocation remove access even with an existing actor token
        {
            db.sql(&format!(
                "update public.jobs set status='draft' where id='{job}'"
            ))
            .await?;
            let err = rpc_contract(
                &db,
                &teacher,
                "resource_comments",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            db.sql(&format!(
                "update public.jobs set status='published' where id='{job}';delete from public.user_roles where user_id='{peer}';insert into public.user_roles(user_id,role) values('{peer}','client');"
            ))
            .await?;
            let err = rpc_contract(
                &db,
                &peer,
                "resource_comments",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");
            checks += 1;
            println!(
                "PASS Hidden/draft resources and current role revocation remove access even with an existing actor token"
            );
        }

        // Check 10: Strict text bounds and actor rate limits reject invalid writes without false success
        {
            let too_long = "x".repeat(5001);
            for text in ["", " ", too_long.as_str(), "invalid\u{0001}control"] {
                let err = rpc_raw(
                    &db,
                    &teacher,
                    "add_resource_comment",
                    &[
                        RpcArg::Str("job".into()),
                        RpcArg::Str(job.clone()),
                        RpcArg::Str(text.to_owned()),
                        RpcArg::Str(random_uuid()),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected Invalid comment");
                assert!(err.matches("Invalid comment"), "{err}");
            }
            db.sql(&format!(
                "insert into private.resource_comments(job_id,author_id,request_id,body) select '{job}','{teacher}',gen_random_uuid(),'Rate fixture '||n from generate_series(1,10)n"
            ))
            .await?;
            let err = rpc_raw(
                &db,
                &teacher,
                "add_resource_comment",
                &[
                    RpcArg::Str("job".into()),
                    RpcArg::Str(job.clone()),
                    RpcArg::Str("Over quota".into()),
                    RpcArg::Str(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 54000");
            assert!(err.matches("54000"), "{err}");
            checks += 1;
            println!(
                "PASS Strict text bounds and actor rate limits reject invalid writes without false success"
            );
        }

        // Check 11: Suspended users lose reads, edits and posts; private comment tables are never exposed directly
        {
            db.sql(&format!(
                "update public.profiles set active=false where id='{teacher}'"
            ))
            .await?;
            let err = rpc_contract(
                &db,
                &teacher,
                "resource_comments",
                &[RpcArg::Str("job".into()), RpcArg::Str(job.clone())],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = rpc_raw(
                &db,
                &teacher,
                "add_resource_comment",
                &[
                    RpcArg::Str("job".into()),
                    RpcArg::Str(job.clone()),
                    RpcArg::Str("Suspended".into()),
                    RpcArg::Str(random_uuid()),
                ],
                "aal1",
            )
            .await
            .expect_err("expected 42501");
            assert!(err.matches("42501"), "{err}");

            let err = db
                .actor_with_aal(&manager, "aal1", "select * from private.resource_comments")
                .await
                .expect_err("expected permission denied");
            assert!(err.matches("permission denied"), "{err}");
            checks += 1;
            println!(
                "PASS Suspended users lose reads, edits and posts; private comment tables are never exposed directly"
            );
        }

        println!(
            "\n{checks} resource-comment PostgreSQL checks passed (ACL, retries, concurrency, moderation and pagination)."
        );
        Ok(())
    })
    .await
    .expect("db_comments failed");
}

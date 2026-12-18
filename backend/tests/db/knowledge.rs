//! Ported from `scripts/knowledge-db-tests.mjs`.
//! Knowledge permission and revision tests on actual PostgreSQL, in a disposable DB.

use serde_json::{Value, json};

use crate::qa::contracts::ContractValidator;
use crate::qa::db::{TestDatabase, TestDatabaseOptions, q, with_test_database};
use crate::qa::util::{QaError, random_uuid};

#[derive(Clone, Copy)]
enum RpcArg<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Str(&'a str),
}

impl RpcArg<'_> {
    fn to_sql(self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Str(s) => q(s),
        }
    }
}

fn format_args(args: &[RpcArg<'_>]) -> String {
    args.iter()
        .map(|arg| arg.to_sql())
        .collect::<Vec<_>>()
        .join(",")
}

async fn rpc_value(
    db: &TestDatabase,
    id: &str,
    fn_name: &str,
    args: &[RpcArg<'_>],
    aal: &str,
) -> Result<String, QaError> {
    let wire = db
        .actor_with_aal(
            id,
            aal,
            &format!("select public.{fn_name}({})", format_args(args)),
        )
        .await?;
    if fn_name == "create_forum_thread" || fn_name == "add_forum_post" {
        ContractValidator::portal().validate_rpc_response(
            fn_name,
            200,
            &Value::String(wire.clone()),
        )?;
    }
    Ok(wire)
}

async fn rpc_rows(
    db: &TestDatabase,
    id: &str,
    fn_name: &str,
    args: &[RpcArg<'_>],
    aal: &str,
) -> Result<Vec<Value>, QaError> {
    let wire = db
        .actor_with_aal(
            id,
            aal,
            &format!(
                "select coalesce(json_agg(x),'[]') from public.{fn_name}({}) x",
                format_args(args)
            ),
        )
        .await?;
    let payload: Value = serde_json::from_str(&wire)?;
    if fn_name == "wiki_page_history" || fn_name == "forum_posts" {
        ContractValidator::portal().validate_rpc_response(fn_name, 200, &payload)?;
    }
    Ok(payload.as_array().expect("rows must be JSON array").clone())
}

fn doc(text: &str) -> Value {
    json!({
        "type": "doc",
        "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }],
    })
}

fn rich_doc() -> Value {
    json!({
        "type": "doc",
        "content": [
            {
                "type": "heading",
                "attrs": { "level": 2 },
                "content": [{ "type": "text", "text": "Code example" }],
            },
            {
                "type": "codeBlock",
                "attrs": { "language": "typescript" },
                "content": [
                    {
                        "type": "text",
                        "text": "const literal = \"<script>alert(1)</script>\";\nconsole.log(literal);",
                    }
                ],
            },
            {
                "type": "paragraph",
                "content": [
                    {
                        "type": "text",
                        "text": "Official docs",
                        "marks": [
                            {
                                "type": "link",
                                "attrs": {
                                    "href": "https://example.invalid/docs",
                                    "target": "_blank",
                                    "rel": "noopener noreferrer nofollow",
                                },
                            }
                        ],
                    }
                ],
            },
        ],
    })
}

struct WikiSave<'a> {
    who: &'a str,
    id: Option<&'a str>,
    title: &'a str,
    wiki_category: &'a str,
    content: &'a Value,
    state: &'a str,
    expected: Option<i64>,
    aal: &'a str,
}

async fn save_wiki(db: &TestDatabase, params: WikiSave<'_>) -> Result<Value, QaError> {
    let content_str = serde_json::to_string(params.content)?;
    let args = [
        params.id.map_or(RpcArg::Null, RpcArg::Str),
        RpcArg::Str(params.title),
        RpcArg::Str("de"),
        RpcArg::Str(params.wiki_category),
        RpcArg::Str(&content_str),
        RpcArg::Str(params.state),
        params.expected.map_or(RpcArg::Null, RpcArg::Int),
    ];
    let wire = rpc_value(db, params.who, "save_wiki_page", &args, params.aal).await?;
    let parsed: Value = serde_json::from_str(&wire)?;
    ContractValidator::portal().validate_rpc_response("save_wiki_page", 200, &parsed)?;
    Ok(parsed)
}

fn parse_validated_rpc(name: &str, wire: &str) -> Result<Value, QaError> {
    let parsed: Value = serde_json::from_str(wire)?;
    ContractValidator::portal().validate_rpc_response(name, 200, &parsed)?;
    Ok(parsed)
}

#[tokio::test]
async fn db_knowledge() {
    if !crate::qa::require_portal_test_mode("db_knowledge") {
        return;
    }

    with_test_database(
        "knowledge_test",
        TestDatabaseOptions::default().verbose(false),
        |db| async move {
            let a = random_uuid();
            let b = random_uuid();
            let admin = random_uuid();
            let participant = random_uuid();
            let mut checks: usize = 0;

            db.sql(&format!(
                "insert into auth.users(id,email_confirmed_at) values('{a}',now()),('{b}',now()),('{admin}',now()),('{participant}',now());insert into public.user_roles(user_id,role) values('{a}','lecturer'),('{b}','senior_lecturer'),('{admin}','admin'),('{participant}','participant');update public.profiles set display_name='Fictional knowledge user'"
            ))
            .await?;

            let wiki_category = rpc_rows(&db, &a, "knowledge_categories", &[RpcArg::Str("wiki")], "aal1")
                .await?[0]["id"]
                .as_str()
                .expect("wiki category id")
                .to_owned();
            let forum_category =
                rpc_rows(&db, &a, "knowledge_categories", &[RpcArg::Str("forum")], "aal1")
                    .await?[0]["id"]
                    .as_str()
                    .expect("forum category id")
                    .to_owned();

            // Check 1
            {
                let access = parse_validated_rpc(
                    "knowledge_access",
                    &rpc_value(&db, &participant, "knowledge_access", &[], "aal1").await?,
                )?;
                assert_eq!(
                    access,
                    json!({
                        "can_author": false,
                        "can_publish_wiki": false,
                        "can_moderate_forum": false,
                    })
                );
                assert_eq!(
                    rpc_rows(
                        &db,
                        &participant,
                        "knowledge_categories",
                        &[RpcArg::Str("wiki")],
                        "aal1"
                    )
                    .await?,
                    Vec::<Value>::new()
                );
                assert_eq!(
                    rpc_rows(&db, &participant, "wiki_pages_list", &[], "aal1").await?,
                    Vec::<Value>::new()
                );
                assert_eq!(
                    rpc_rows(&db, &participant, "forum_threads_list", &[], "aal1").await?,
                    Vec::<Value>::new()
                );
                let no_str = serde_json::to_string(&doc("No"))?;
                let err = rpc_value(
                    &db,
                    &participant,
                    "create_forum_thread",
                    &[
                        RpcArg::Str(&forum_category),
                        RpcArg::Str("Forbidden"),
                        RpcArg::Str(&no_str),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected Staff forum access error");
                assert!(
                    err.message.contains("Staff forum access"),
                    "unexpected error: {err}"
                );
                let anon_err = db
                    .sql("set role anon;select public.knowledge_access()")
                    .await
                    .expect_err("expected permission denied");
                assert!(
                    anon_err.message.contains("permission denied"),
                    "unexpected error: {anon_err}"
                );
                checks += 1;
                println!("PASS Participants and anonymous identities have no knowledge access or write capability");
            }

            let rich = rich_doc();
            // Check 2
            let page = {
                let portal = ContractValidator::portal();
                let draft = json!({
                    "p_id": null,
                    "p_title": "Draft wiki",
                    "p_locale": "de",
                    "p_category_id": wiki_category,
                    "p_content": rich,
                    "p_status": "draft",
                });
                portal.validate_rpc_request("save_wiki_page", &draft)?;
                let mut draft_text = draft.clone();
                draft_text["p_content"] = doc("Draft text");
                assert!(portal.validate_rpc_request("save_wiki_page", &draft_text).is_ok());
                let mut draft_image = draft;
                draft_image["p_content"] = json!({
                    "type": "doc",
                    "content": [{ "type": "paragraph", "content": [{ "type": "image", "attrs": { "src": "/unapproved" } }] }],
                });
                assert!(portal.validate_rpc_request("save_wiki_page", &draft_image).is_err());

                let saved = save_wiki(
                    &db,
                    WikiSave {
                        who: &a,
                        id: None,
                        title: "Draft wiki",
                        wiki_category: &wiki_category,
                        content: &rich,
                        state: "draft",
                        expected: None,
                        aal: "aal1",
                    },
                )
                .await?;
                let page = saved["page_id"]
                    .as_str()
                    .expect("saved page_id")
                    .to_owned();
                assert_eq!(
                    rpc_rows(&db, &b, "wiki_pages_list", &[], "aal1").await?,
                    Vec::<Value>::new()
                );
                let err = rpc_value(&db, &b, "wiki_page", &[RpcArg::Str(&page)], "aal1")
                    .await
                    .expect_err("expected access denied");
                assert!(err.message.contains("access denied"), "unexpected: {err}");

                let admin_review = parse_validated_rpc(
                    "wiki_page",
                    &rpc_value(&db, &admin, "wiki_page", &[RpcArg::Str(&page)], "aal1").await?,
                )?;
                assert_eq!(admin_review["title"], "Draft wiki");
                assert_eq!(admin_review["status"], "draft");
                assert_eq!(
                    rpc_rows(&db, &a, "wiki_pages_list", &[], "aal1").await?[0]["has_draft"],
                    true
                );
                assert_eq!(
                    db.actor(
                        &b,
                        &format!("select count(*) from public.wiki_revisions where page_id='{page}'")
                    )
                    .await?,
                    "0"
                );
                checks += 1;
                println!("PASS Staff authors save private wiki drafts; staff peers are denied while permitted admins can review them");
                page
            };

            // Check 3
            {
                let err = save_wiki(
                    &db,
                    WikiSave {
                        who: &a,
                        id: Some(&page),
                        title: "Published wiki",
                        wiki_category: &wiki_category,
                        content: &rich,
                        state: "published",
                        expected: Some(1),
                        aal: "aal1",
                    },
                )
                .await
                .expect_err("expected publishing permission required");
                let lower = err.message.to_ascii_lowercase();
                assert!(
                    lower
                        .find("publishing")
                        .is_some_and(|idx| lower[idx..].contains("required")),
                    "unexpected error: {err}"
                );

                let result = save_wiki(
                    &db,
                    WikiSave {
                        who: &admin,
                        id: Some(&page),
                        title: "Published wiki",
                        wiki_category: &wiki_category,
                        content: &rich,
                        state: "published",
                        expected: Some(1),
                        aal: "aal1",
                    },
                )
                .await?;
                assert_eq!(result["version"], 2);
                assert_eq!(result["published_version"], 2);
                let published = parse_validated_rpc(
                    "wiki_page",
                    &rpc_value(&db, &b, "wiki_page", &[RpcArg::Str(&page)], "aal1").await?,
                )?;
                assert_eq!(published["content"], rich);
                assert_eq!(published["version"], 2);
                assert_eq!(published["has_draft"], false);
                assert_eq!(
                    rpc_rows(&db, &b, "wiki_pages_list", &[RpcArg::Str("console.log")], "aal1")
                        .await?[0]["id"],
                    page
                );
                checks += 1;
                println!("PASS Publishing requires the distinct manager capability and permission; code stays exact authored text");
            }

            // Check 4
            {
                save_wiki(
                    &db,
                    WikiSave {
                        who: &a,
                        id: Some(&page),
                        title: "Secret unpublished title",
                        wiki_category: &wiki_category,
                        content: &doc("Unpublished corrected body"),
                        state: "draft",
                        expected: Some(2),
                        aal: "aal1",
                    },
                )
                .await?;
                let visible = parse_validated_rpc(
                    "wiki_page",
                    &rpc_value(&db, &b, "wiki_page", &[RpcArg::Str(&page)], "aal1").await?,
                )?;
                assert_eq!(visible["title"], "Published wiki");
                assert_eq!(visible["version"], 2);
                assert!(!serde_json::to_string(&visible)?.contains("Unpublished corrected body"));
                let b_versions: Vec<Value> =
                    rpc_rows(&db, &b, "wiki_page_history", &[RpcArg::Str(&page)], "aal1")
                        .await?
                        .into_iter()
                        .map(|r| r["version"].clone())
                        .collect();
                assert_eq!(b_versions, vec![json!(2)]);
                assert_eq!(
                    rpc_rows(&db, &a, "wiki_page_history", &[RpcArg::Str(&page)], "aal1")
                        .await?
                        .len(),
                    3
                );
                assert_eq!(
                    db.actor(
                        &b,
                        &format!(
                            "select count(*) from public.wiki_revisions where page_id='{page}' and version=3"
                        )
                    )
                    .await?,
                    "0"
                );
                checks += 1;
                println!("PASS Unpublished corrections never replace or leak into the authoritative published snapshot");
            }

            // Check 5
            {
                let doc_a = doc("A");
                let doc_b = doc("B");
                let (res_a, res_b) = tokio::join!(
                    save_wiki(
                        &db,
                        WikiSave {
                            who: &a,
                            id: Some(&page),
                            title: "Version A",
                            wiki_category: &wiki_category,
                            content: &doc_a,
                            state: "draft",
                            expected: Some(3),
                            aal: "aal1",
                        },
                    ),
                    save_wiki(
                        &db,
                        WikiSave {
                            who: &a,
                            id: Some(&page),
                            title: "Version B",
                            wiki_category: &wiki_category,
                            content: &doc_b,
                            state: "draft",
                            expected: Some(3),
                            aal: "aal1",
                        },
                    ),
                );
                let results = [res_a, res_b];
                assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
                assert_eq!(results.iter().filter(|r| r.is_err()).count(), 1);
                let rejected = results
                    .into_iter()
                    .find_map(Result::err)
                    .expect("one concurrent wiki save must fail");
                assert!(
                    rejected.message.contains("version conflict"),
                    "unexpected error: {rejected}"
                );
                checks += 1;
                println!("PASS Concurrent saves with the same wiki version yield one revision and one clear conflict");
            }

            // Check 6
            {
                let mut mal_1 = doc("safe");
                mal_1["content"][0]["content"][0]["marks"] =
                    json!([{ "type": "link", "attrs": { "href": "javascript:alert(1)" } }]);
                let mut mal_2 = doc("safe");
                mal_2["content"][0]["attrs"] = json!({ "onclick": "alert(1)" });
                let mut mal_3 = doc("safe");
                mal_3["content"][0]["content"][0]["marks"] =
                    json!([{ "type": "link", "attrs": { "href": "//untrusted.invalid" } }]);
                let malicious = [
                    json!({
                        "type": "doc",
                        "content": [{ "type": "html", "attrs": { "html": "<script/>" } }],
                    }),
                    mal_1,
                    mal_2,
                    mal_3,
                    json!({
                        "type": "doc",
                        "content": [{ "type": "heading", "attrs": { "level": 6 }, "content": [] }],
                    }),
                ];
                for content in malicious {
                    let err = save_wiki(
                        &db,
                        WikiSave {
                            who: &a,
                            id: None,
                            title: "Invalid",
                            wiki_category: &wiki_category,
                            content: &content,
                            state: "draft",
                            expected: None,
                            aal: "aal1",
                        },
                    )
                    .await
                    .expect_err("expected malicious content rejection");
                    assert!(
                        err.message.contains("Unsupported")
                            || err.message.contains("Unsafe")
                            || err.message.contains("Invalid"),
                        "unexpected error: {err}"
                    );
                }
                let oversize_err = save_wiki(
                    &db,
                    WikiSave {
                        who: &a,
                        id: None,
                        title: "Oversize",
                        wiki_category: &wiki_category,
                        content: &doc(&"x".repeat(40001)),
                        state: "draft",
                        expected: None,
                        aal: "aal1",
                    },
                )
                .await
                .expect_err("expected oversize rejection");
                assert!(
                    oversize_err.message.contains("too long")
                        || oversize_err.message.contains("limit"),
                    "unexpected error: {oversize_err}"
                );
                let mut nested = json!({ "type": "paragraph", "content": [] });
                for _ in 0..17 {
                    nested = json!({ "type": "blockquote", "content": [nested] });
                }
                let deep_err = save_wiki(
                    &db,
                    WikiSave {
                        who: &a,
                        id: None,
                        title: "Deep",
                        wiki_category: &wiki_category,
                        content: &json!({ "type": "doc", "content": [nested] }),
                        state: "draft",
                        expected: None,
                        aal: "aal1",
                    },
                )
                .await
                .expect_err("expected deep nesting rejection");
                assert!(
                    deep_err.message.contains("Unsupported"),
                    "unexpected error: {deep_err}"
                );
                checks += 1;
                println!("PASS Unsafe HTML nodes, links, attributes, invalid headings and excessive trees are rejected server-side");
            }

            // Check 7
            {
                let err = rpc_value(
                    &db,
                    &a,
                    "save_knowledge_category",
                    &[
                        RpcArg::Null,
                        RpcArg::Str("wiki"),
                        RpcArg::Str("forged"),
                        RpcArg::Str("Falsch"),
                        RpcArg::Str("Forged"),
                        RpcArg::Bool(false),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected permission required");
                assert!(
                    err.message.contains("permission required"),
                    "unexpected error: {err}"
                );
                let forge_err = db
                    .actor(&a, &format!("insert into public.wiki_pages(owner_id) values('{a}')"))
                    .await
                    .expect_err("expected permission denied");
                assert!(
                    forge_err.message.contains("permission denied"),
                    "unexpected error: {forge_err}"
                );
                let category = rpc_value(
                    &db,
                    &admin,
                    "save_knowledge_category",
                    &[
                        RpcArg::Null,
                        RpcArg::Str("wiki"),
                        RpcArg::Str("approved-category"),
                        RpcArg::Str("Geprüft"),
                        RpcArg::Str("Approved"),
                        RpcArg::Bool(false),
                    ],
                    "aal1",
                )
                .await?;
                let cats =
                    rpc_rows(&db, &a, "knowledge_categories", &[RpcArg::Str("wiki")], "aal1")
                        .await?;
                assert!(cats.iter().any(|c| c["id"].as_str() == Some(&category)));
                checks += 1;
                println!("PASS Category management is capability/permission scoped; staff cannot forge table writes");
            }

            // Check 8
            let (thread, reply) = {
                let q_str = serde_json::to_string(&doc("Question code?"))?;
                let thread = rpc_value(
                    &db,
                    &a,
                    "create_forum_thread",
                    &[
                        RpcArg::Str(&forum_category),
                        RpcArg::Str("Safe teaching question"),
                        RpcArg::Str(&q_str),
                    ],
                    "aal1",
                )
                .await?;
                let key = random_uuid();
                let rich_str = serde_json::to_string(&rich)?;
                let reply = rpc_value(
                    &db,
                    &b,
                    "add_forum_post",
                    &[RpcArg::Str(&thread), RpcArg::Str(&rich_str), RpcArg::Str(&key)],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    rpc_value(
                        &db,
                        &b,
                        "add_forum_post",
                        &[RpcArg::Str(&thread), RpcArg::Str(&rich_str), RpcArg::Str(&key)],
                        "aal1",
                    )
                    .await?,
                    reply
                );
                assert_eq!(
                    rpc_rows(&db, &a, "forum_posts", &[RpcArg::Str(&thread)], "aal1")
                        .await?
                        .len(),
                    2
                );
                assert_eq!(
                    rpc_rows(
                        &db,
                        &a,
                        "forum_threads_list",
                        &[RpcArg::Str("console.log")],
                        "aal1",
                    )
                    .await?[0]["id"],
                    thread
                );
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.notifications where kind='forum_reply' and resource_id='{thread}' and user_id='{a}'"
                    ))
                    .await?,
                    "1"
                );
                rpc_value(
                    &db,
                    &b,
                    "subscribe_forum_thread",
                    &[RpcArg::Str(&thread), RpcArg::Bool(true)],
                    "aal1",
                )
                .await?;
                let followup_str = serde_json::to_string(&doc("Followup"))?;
                rpc_value(
                    &db,
                    &a,
                    "add_forum_post",
                    &[
                        RpcArg::Str(&thread),
                        RpcArg::Str(&followup_str),
                        RpcArg::Str(&random_uuid()),
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    db.sql(&format!(
                        "select count(*) from public.notifications where resource_id='{thread}' and user_id='{b}'"
                    ))
                    .await?,
                    "1"
                );
                let altered_str = serde_json::to_string(&doc("Altered"))?;
                let idemp_err = rpc_value(
                    &db,
                    &b,
                    "add_forum_post",
                    &[
                        RpcArg::Str(&thread),
                        RpcArg::Str(&altered_str),
                        RpcArg::Str(&key),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected idempotency conflict");
                assert!(
                    idemp_err.message.contains("idempotency conflict"),
                    "unexpected error: {idemp_err}"
                );
                checks += 1;
                println!("PASS Forum threads and idempotent replies persist, search and notify only subscribers");
                (thread, reply)
            };

            // Check 9
            {
                let err = rpc_value(
                    &db,
                    &b,
                    "accept_forum_answer",
                    &[RpcArg::Str(&thread), RpcArg::Str(&reply)],
                    "aal1",
                )
                .await
                .expect_err("expected selection denied");
                assert!(
                    err.message.contains("selection denied"),
                    "unexpected error: {err}"
                );
                rpc_value(
                    &db,
                    &a,
                    "accept_forum_answer",
                    &[RpcArg::Str(&thread), RpcArg::Str(&reply)],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    parse_validated_rpc(
                        "forum_thread",
                        &rpc_value(&db, &b, "forum_thread", &[RpcArg::Str(&thread)], "aal1")
                            .await?,
                    )?["accepted_post_id"],
                    reply
                );
                let other_str = serde_json::to_string(&doc("Other"))?;
                let other = rpc_value(
                    &db,
                    &b,
                    "create_forum_thread",
                    &[
                        RpcArg::Str(&forum_category),
                        RpcArg::Str("Another thread"),
                        RpcArg::Str(&other_str),
                    ],
                    "aal1",
                )
                .await?;
                let post = rpc_rows(&db, &b, "forum_posts", &[RpcArg::Str(&other)], "aal1")
                    .await?[0]
                    .clone();
                let post_id = post["id"].as_str().expect("other thread post id");
                let wrong_thread_err = rpc_value(
                    &db,
                    &a,
                    "accept_forum_answer",
                    &[RpcArg::Str(&thread), RpcArg::Str(post_id)],
                    "aal1",
                )
                .await
                .expect_err("expected reply in this thread error");
                assert!(
                    wrong_thread_err.message.contains("reply in this thread"),
                    "unexpected error: {wrong_thread_err}"
                );
                checks += 1;
                println!("PASS Only the question owner or moderator accepts an undeleted reply in the same thread");
            }

            // Check 10
            {
                rpc_value(
                    &db,
                    &admin,
                    "moderate_forum_thread",
                    &[
                        RpcArg::Str(&thread),
                        RpcArg::Bool(true),
                        RpcArg::Bool(true),
                        RpcArg::Null,
                    ],
                    "aal1",
                )
                .await?;
                let locked_str = serde_json::to_string(&doc("Locked"))?;
                let post_err = rpc_value(
                    &db,
                    &b,
                    "add_forum_post",
                    &[
                        RpcArg::Str(&thread),
                        RpcArg::Str(&locked_str),
                        RpcArg::Str(&random_uuid()),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected locked or archived error");
                assert!(
                    post_err.message.contains("locked or archived"),
                    "unexpected error: {post_err}"
                );
                let locked_edit_str = serde_json::to_string(&doc("Locked edit"))?;
                let edit_err = rpc_value(
                    &db,
                    &b,
                    "edit_forum_post",
                    &[
                        RpcArg::Str(&reply),
                        RpcArg::Str(&locked_edit_str),
                        RpcArg::Int(1),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected locked or archived error");
                assert!(
                    edit_err.message.contains("locked or archived"),
                    "unexpected error: {edit_err}"
                );
                rpc_value(
                    &db,
                    &admin,
                    "moderate_forum_thread",
                    &[
                        RpcArg::Str(&thread),
                        RpcArg::Bool(false),
                        RpcArg::Null,
                        RpcArg::Null,
                    ],
                    "aal1",
                )
                .await?;
                checks += 1;
                println!("PASS Moderator permission gates pin/lock/archive and locked discussions reject ordinary posting/editing");
            }

            // Check 11
            {
                let other_author_str = serde_json::to_string(&doc("Other author"))?;
                let err = rpc_value(
                    &db,
                    &a,
                    "edit_forum_post",
                    &[
                        RpcArg::Str(&reply),
                        RpcArg::Str(&other_author_str),
                        RpcArg::Int(1),
                    ],
                    "aal1",
                )
                .await
                .expect_err("expected edit denied");
                assert!(
                    err.message.contains("edit denied"),
                    "unexpected error: {err}"
                );
                let corrected_str = serde_json::to_string(&doc("Corrected answer"))?;
                rpc_value(
                    &db,
                    &b,
                    "edit_forum_post",
                    &[
                        RpcArg::Str(&reply),
                        RpcArg::Str(&corrected_str),
                        RpcArg::Int(1),
                    ],
                    "aal1",
                )
                .await?;
                let stale_str = serde_json::to_string(&doc("Stale"))?;
                let stale_err = rpc_value(
                    &db,
                    &b,
                    "edit_forum_post",
                    &[RpcArg::Str(&reply), RpcArg::Str(&stale_str), RpcArg::Int(1)],
                    "aal1",
                )
                .await
                .expect_err("expected version conflict");
                assert!(
                    stale_err.message.contains("version conflict"),
                    "unexpected error: {stale_err}"
                );
                rpc_value(
                    &db,
                    &b,
                    "delete_forum_post",
                    &[RpcArg::Str(&reply)],
                    "aal1",
                )
                .await?;
                let posts = rpc_rows(&db, &a, "forum_posts", &[RpcArg::Str(&thread)], "aal1").await?;
                let tombstone = posts
                    .iter()
                    .find(|p| p["id"].as_str() == Some(&reply))
                    .expect("tombstone post");
                assert!(tombstone["deleted_at"].as_str().is_some_and(|s| !s.is_empty()));
                assert_eq!(
                    tombstone["content"],
                    json!({ "type": "doc", "content": [{ "type": "paragraph" }] })
                );
                assert_eq!(
                    parse_validated_rpc(
                        "forum_thread",
                        &rpc_value(&db, &a, "forum_thread", &[RpcArg::Str(&thread)], "aal1")
                            .await?,
                    )?["accepted_post_id"],
                    Value::Null
                );
                assert_eq!(
                    db.actor(
                        &a,
                        &format!(
                            "select count(*) from public.forum_post_revisions where post_id='{reply}'"
                        )
                    )
                    .await?,
                    "0"
                );
                assert_eq!(
                    db.actor(
                        &b,
                        &format!(
                            "select count(*) from public.forum_post_revisions where post_id='{reply}'"
                        )
                    )
                    .await?,
                    "2"
                );
                checks += 1;
                println!("PASS Post edits require own authorship and exact version; deletion clears accepted answer and preserves restricted audit");
            }

            // Check 12
            {
                let orig_q_str = serde_json::to_string(&doc("Original question"))?;
                let current_thread = rpc_value(
                    &db,
                    &a,
                    "create_forum_thread",
                    &[
                        RpcArg::Str(&forum_category),
                        RpcArg::Str("Fictional concurrent discussion"),
                        RpcArg::Str(&orig_q_str),
                    ],
                    "aal1",
                )
                .await?;
                let orig_a_str = serde_json::to_string(&doc("Original answer"))?;
                let other_post = rpc_value(
                    &db,
                    &b,
                    "add_forum_post",
                    &[
                        RpcArg::Str(&current_thread),
                        RpcArg::Str(&orig_a_str),
                        RpcArg::Str(&random_uuid()),
                    ],
                    "aal1",
                )
                .await?;
                let question = rpc_rows(&db, &a, "forum_posts", &[RpcArg::Str(&current_thread)], "aal1")
                    .await?[0]
                    .clone();
                let question_id = question["id"].as_str().expect("question post id");
                let upd_q_str = serde_json::to_string(&doc("Updated question"))?;
                let upd_a_str = serde_json::to_string(&doc("Updated answer"))?;
                let edit_q_1 = [
                    RpcArg::Str(question_id),
                    RpcArg::Str(&upd_q_str),
                    RpcArg::Int(1),
                ];
                let edit_a_1 = [
                    RpcArg::Str(&other_post),
                    RpcArg::Str(&upd_a_str),
                    RpcArg::Int(1),
                ];
                tokio::try_join!(
                    rpc_value(&db, &a, "edit_forum_post", &edit_q_1, "aal1"),
                    rpc_value(&db, &b, "edit_forum_post", &edit_a_1, "aal1"),
                )?;
                let rev_q_str = serde_json::to_string(&doc("Revised question"))?;
                let followup_str = serde_json::to_string(&doc("Fictional follow-up"))?;
                let followup_key = random_uuid();
                let edit_q_2 = [
                    RpcArg::Str(question_id),
                    RpcArg::Str(&rev_q_str),
                    RpcArg::Int(2),
                ];
                let add_followup = [
                    RpcArg::Str(&current_thread),
                    RpcArg::Str(&followup_str),
                    RpcArg::Str(&followup_key),
                ];
                tokio::try_join!(
                    rpc_value(&db, &a, "edit_forum_post", &edit_q_2, "aal1"),
                    rpc_value(&db, &a, "add_forum_post", &add_followup, "aal1"),
                )?;
                let versions: Vec<Value> =
                    rpc_rows(&db, &a, "forum_posts", &[RpcArg::Str(&current_thread)], "aal1")
                        .await?
                        .into_iter()
                        .map(|p| p["version"].clone())
                        .collect();
                assert_eq!(versions, vec![json!(3), json!(2), json!(1)]);
                checks += 1;
                println!("PASS Concurrent edits and replies serialize per discussion without losing confirmed versions");
            }

            // Check 13
            {
                let posts = rpc_rows(&db, &b, "forum_posts", &[RpcArg::Str(&thread)], "aal1").await?;
                let post = posts
                    .iter()
                    .find(|p| p["author_id"].as_str() == Some(&a))
                    .expect("post by author a");
                let post_id = post["id"].as_str().expect("post id");
                let report = rpc_value(
                    &db,
                    &b,
                    "report_forum_post",
                    &[
                        RpcArg::Str(post_id),
                        RpcArg::Str("Please review this discussion"),
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    rpc_value(
                        &db,
                        &b,
                        "report_forum_post",
                        &[
                            RpcArg::Str(post_id),
                            RpcArg::Str("Please review this discussion"),
                        ],
                        "aal1",
                    )
                    .await?,
                    report
                );
                assert_eq!(
                    rpc_rows(&db, &a, "forum_reports", &[], "aal1").await?,
                    Vec::<Value>::new()
                );
                assert_eq!(
                    rpc_rows(&db, &admin, "forum_reports", &[], "aal1")
                        .await?
                        .len(),
                    1
                );
                rpc_value(
                    &db,
                    &admin,
                    "resolve_forum_report",
                    &[RpcArg::Str(&report), RpcArg::Bool(true)],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    rpc_rows(&db, &b, "forum_reports", &[], "aal1").await?[0]["status"],
                    "resolved"
                );
                checks += 1;
                println!("PASS Reports are private to reporter/moderator, idempotent and resolvable only with permission");
            }

            // Check 14
            {
                let orig_q_str = serde_json::to_string(&doc("Original question"))?;
                let reported_thread = rpc_value(
                    &db,
                    &a,
                    "create_forum_thread",
                    &[
                        RpcArg::Str(&forum_category),
                        RpcArg::Str("Fictional older moderation queue"),
                        RpcArg::Str(&orig_q_str),
                    ],
                    "aal1",
                )
                .await?;
                let hist_post_json = serde_json::to_string(&doc("Historical post"))?;
                db.sql(&format!(
                    "\n                with posts as (\n                    insert into public.forum_posts(thread_id, author_id, client_id, content, content_text, request_hash, created_at)\n                    select '{reported_thread}', '{a}', gen_random_uuid(), {},\n                           'Historical post', 'fixture', clock_timestamp() - make_interval(hours => n)\n                    from generate_series(1, 201) n\n                    returning id, created_at\n                )\n                insert into public.forum_reports(post_id, reporter_id, reason, status, handled_by, created_at)\n                select id, '{b}', 'Historical report',\n                       case when row_number() over(order by created_at) = 1 then 'open' else 'resolved' end,\n                       '{admin}', created_at\n                from posts",
                    q(&hist_post_json),
                ))
                .await?;
                let reports = rpc_rows(&db, &admin, "forum_reports", &[], "aal1").await?;
                let report = reports.iter().find(|row| {
                    row["thread_id"].as_str() == Some(&reported_thread)
                        && row["status"].as_str() == Some("open")
                });
                assert!(
                    report.is_some(),
                    "resolved history must not hide an unresolved report"
                );
                checks += 1;
                println!("PASS Older open reports remain in the moderation queue ahead of newer resolved history");
            }

            // Check 15
            {
                let current: Value = serde_json::from_str(
                    &rpc_value(&db, &admin, "wiki_page", &[RpcArg::Str(&page)], "aal1").await?,
                )?;
                let current_version = current["version"].as_i64().expect("wiki version");
                save_wiki(
                    &db,
                    WikiSave {
                        who: &admin,
                        id: Some(&page),
                        title: "Archived",
                        wiki_category: &wiki_category,
                        content: &doc("Archive body"),
                        state: "archived",
                        expected: Some(current_version),
                        aal: "aal1",
                    },
                )
                .await?;
                let b_wiki_err = rpc_value(&db, &b, "wiki_page", &[RpcArg::Str(&page)], "aal1")
                    .await
                    .expect_err("expected access denied for archived wiki page");
                assert!(
                    b_wiki_err.message.contains("access denied"),
                    "unexpected error: {b_wiki_err}"
                );
                let a_wiki: Value = serde_json::from_str(
                    &rpc_value(&db, &a, "wiki_page", &[RpcArg::Str(&page)], "aal1").await?,
                )?;
                assert_eq!(a_wiki["status"], "archived");

                rpc_value(
                    &db,
                    &admin,
                    "moderate_forum_thread",
                    &[
                        RpcArg::Str(&thread),
                        RpcArg::Null,
                        RpcArg::Null,
                        RpcArg::Bool(true),
                    ],
                    "aal1",
                )
                .await?;
                let b_thread_err = rpc_value(&db, &b, "forum_thread", &[RpcArg::Str(&thread)], "aal1")
                    .await
                    .expect_err("expected access denied for archived forum thread");
                assert!(
                    b_thread_err.message.contains("access denied"),
                    "unexpected error: {b_thread_err}"
                );
                assert!(
                    !rpc_rows(&db, &a, "forum_threads_list", &[], "aal1")
                        .await?
                        .iter()
                        .any(|entry| entry["id"].as_str() == Some(&thread))
                );
                for who in [&a, &admin] {
                    let with_archived = rpc_rows(
                        &db,
                        who,
                        "forum_threads_list",
                        &[RpcArg::Str(""), RpcArg::Null, RpcArg::Bool(true)],
                        "aal1",
                    )
                    .await?;
                    assert_eq!(
                        with_archived
                            .iter()
                            .find(|entry| entry["id"].as_str() == Some(&thread))
                            .map(|entry| &entry["archived"]),
                        Some(&json!(true))
                    );
                }
                let other_staff = rpc_rows(
                    &db,
                    &b,
                    "forum_threads_list",
                    &[RpcArg::Str(""), RpcArg::Null, RpcArg::Bool(true)],
                    "aal1",
                )
                .await?;
                assert!(!other_staff.iter().any(|entry| entry["id"].as_str() == Some(&thread)));
                rpc_value(
                    &db,
                    &admin,
                    "moderate_forum_thread",
                    &[
                        RpcArg::Str(&thread),
                        RpcArg::Null,
                        RpcArg::Null,
                        RpcArg::Bool(false),
                    ],
                    "aal1",
                )
                .await?;
                assert_eq!(
                    parse_validated_rpc(
                        "forum_thread",
                        &rpc_value(&db, &b, "forum_thread", &[RpcArg::Str(&thread)], "aal1")
                            .await?,
                    )?["archived"],
                    false
                );
                checks += 1;
                println!("PASS Archived wiki/discussions are hidden from peers and reversible by authorised management");
            }

            // Check 16
            {
                db.sql(&format!("update public.profiles set active=false where id='{b}'"))
                    .await?;
                assert_eq!(
                    rpc_rows(&db, &b, "forum_threads_list", &[], "aal1").await?,
                    Vec::<Value>::new()
                );
                assert_eq!(
                    rpc_rows(&db, &b, "knowledge_categories", &[RpcArg::Str("wiki")], "aal1")
                        .await?,
                    Vec::<Value>::new()
                );
                assert_eq!(
                    db.actor(&b, "select count(*) from public.forum_posts")
                        .await?,
                    "0"
                );
                assert_eq!(
                    db.sql("select count(*) from pg_class c join pg_namespace n on n.oid=c.relnamespace where n.nspname='public' and c.relkind='r' and not c.relrowsecurity")
                        .await?,
                    "0"
                );
                checks += 1;
                println!("PASS Suspended staff tokens immediately lose knowledge access and all exposed tables retain RLS");
            }

            println!("\n{checks} knowledge PostgreSQL checks passed (wiki publication/revision isolation and moderated forum workflows).");
            Ok(())
        },
    )
    .await
    .expect("db_knowledge failed");
}

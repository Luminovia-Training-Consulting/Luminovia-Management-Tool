use crate::qa;
use crate::qa::contracts::ContractValidator;
use crate::qa::db::{
    TestDatabase, TestDatabaseOptions, q, with_default_test_database, with_test_database,
};
use serde_json::{Value, json};

enum SqlArg<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Str(&'a str),
    Json(Value),
}

impl<'a> SqlArg<'a> {
    fn to_sql(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(b) => b.to_string(),
            Self::Int(n) => n.to_string(),
            Self::Str(s) => q(s),
            Self::Json(v) => q(&v.to_string()),
        }
    }
}

async fn rpc(
    db: &TestDatabase,
    who: &str,
    name: &str,
    args: &[SqlArg<'_>],
    aal: &str,
) -> Result<Value, qa::QaError> {
    let arg_list = args
        .iter()
        .map(SqlArg::to_sql)
        .collect::<Vec<_>>()
        .join(",");
    let result = db
        .actor_with_aal(who, aal, &format!("select public.{name}({arg_list})"))
        .await?;
    if name == "taxonomy_catalogue" || name == "save_taxonomy_topic" {
        let val = if name == "save_taxonomy_topic" {
            Value::String(result)
        } else {
            serde_json::from_str(&result)?
        };
        ContractValidator::portal().validate_rpc_response(name, 200, &val)?;
        return Ok(val);
    }
    Ok(serde_json::from_str(&result).unwrap_or(Value::String(result)))
}

fn payload(label: &str, parent: Option<&str>) -> Value {
    json!({
        "label_de": label,
        "label_en": format!("EN {label}"),
        "kind": "topic",
        "parent_id": parent,
        "aliases": [" Alternative ", "alternative", "Second"],
        "description_de": "Fiktive Beschreibung",
        "description_en": "Fictional description",
    })
}

fn assert_taxonomy_manage_required(err: &qa::QaError) {
    let lower = err.to_string().to_ascii_lowercase();
    let matched = lower
        .find("taxonomy.manage")
        .is_some_and(|idx| lower[idx + "taxonomy.manage".len()..].contains("required"));
    assert!(matched, "expected taxonomy.manage.*required, got: {err}");
}

#[tokio::test]
async fn db_taxonomy_test() {
    if !qa::require_portal_test_mode("db_taxonomy_test") {
        return;
    }

    with_test_database(
        "taxonomy_test",
        TestDatabaseOptions::migrations_through("20261115203718"),
        |db| async move {
            db.apply_password_only_permission_policy().await?;
            let admin = qa::util::random_uuid();
            let manager = qa::util::random_uuid();
            let lecturer = qa::util::random_uuid();
            let outsider = qa::util::random_uuid();
            let template = qa::util::random_uuid();
            let job = qa::util::random_uuid();

            let user_values = [&admin, &manager, &lecturer, &outsider]
                .iter()
                .map(|id| format!("('{id}','{id}@example.invalid')"))
                .collect::<Vec<_>>()
                .join(",");
            db.sql(&format!(
                "insert into auth.users(id, email)
             values {user_values};
            insert into public.user_roles(user_id, role)
            values ('{admin}', 'admin'),
                   ('{manager}', 'management'),
                   ('{lecturer}', 'lecturer'),
                   ('{outsider}', 'client');",
            ))
            .await?;

            let save = |label: &str, parent: Option<&str>| {
                let db = db.clone();
                let admin = admin.clone();
                let body = payload(label, parent);
                async move {
                    let val = rpc(
                        &db,
                        &admin,
                        "save_taxonomy_topic",
                        &[SqlArg::Null, SqlArg::Json(body), SqlArg::Int(0)],
                        "aal1",
                    )
                    .await?;
                    Ok::<String, qa::QaError>(
                        val.as_str()
                            .ok_or_else(|| qa::QaError::new("expected uuid string"))?
                            .to_owned(),
                    )
                }
            };

            let mut checks = 0_usize;

            // Current management permission grants password-only taxonomy access
            for role in ["anon", "authenticated"] {
                for signature in [
                    "private.validate_taxonomy_hierarchy()",
                    "private.require_active_topic_reference()",
                ] {
                    assert_eq!(
                        db.sql(&format!(
                            "select has_function_privilege({}, {},'execute')",
                            q(role),
                            q(signature),
                        ))
                        .await?,
                        "f",
                        "{role} must not execute internal taxonomy helpers"
                    );
                }
            }
            for (who, aal) in [(&lecturer, "aal1"), (&outsider, "aal1")] {
                let err = rpc(
                    &db,
                    who,
                    "save_taxonomy_topic",
                    &[
                        SqlArg::Null,
                        SqlArg::Json(payload("Denied", None)),
                        SqlArg::Int(0),
                    ],
                    aal,
                )
                .await
                .expect_err("expected taxonomy.manage denial");
                assert_taxonomy_manage_required(&err);
            }
            let admin_id_val = rpc(
                &db,
                &admin,
                "save_taxonomy_topic",
                &[
                    SqlArg::Null,
                    SqlArg::Json(payload("Administrator", None)),
                    SqlArg::Int(0),
                ],
                "aal1",
            )
            .await?;
            let admin_id = admin_id_val.as_str().expect("admin_id string");
            assert!(
                qa::contracts::ecma_regex_matches("^[a-f0-9-]{36}$", admin_id)?,
                "expected UUID string, got {admin_id}"
            );
            let id_val = rpc(
                &db,
                &manager,
                "save_taxonomy_topic",
                &[
                    SqlArg::Null,
                    SqlArg::Json(payload("Manager", None)),
                    SqlArg::Int(0),
                ],
                "aal1",
            )
            .await?;
            let id = id_val.as_str().expect("id string");
            assert!(
                qa::contracts::ecma_regex_matches("^[a-f0-9-]{36}$", id)?,
                "expected UUID string, got {id}"
            );
            let anon_err = db
                .sql("set role anon;select public.taxonomy_catalogue()")
                .await
                .expect_err("expected anon denial");
            assert!(anon_err.matches("permission denied"), "{anon_err}");
            checks += 1;
            println!("PASS Current management permission grants password-only taxonomy access");

            let training_catalogue =
                qa::util::read_migration_text("20261123013000_shared_training_taxonomy.sql")?;
            db.sql(training_catalogue).await?;

            // Shared training entries are searchable and replay preserves edits
            for (term, kind, label) in [
                ("200-301", "topic", "Cisco CCNA"),
                (
                    "MD-102",
                    "topic",
                    "Microsoft 365 Endpoint Administrator Associate",
                ),
                ("PromQL", "tool", "Prometheus"),
                ("SQL", "language", "SQL"),
            ] {
                let matches = rpc(
                    &db,
                    &lecturer,
                    "taxonomy_catalogue",
                    &[SqlArg::Str(term), SqlArg::Str(kind), SqlArg::Bool(false)],
                    "aal1",
                )
                .await?;
                let arr = matches.as_array().expect("catalogue array");
                assert!(arr.iter().any(|row| {
                    row["label_de"] == label
                        && row["label_en"].as_str().is_some_and(|s| !s.is_empty())
                }));
            }
            db.sql(
                "update public.topics set description_de='Locally maintained' where label_de='Cisco CCNA'",
            )
            .await?;
            let before = db.sql("select count(*) from public.topics").await?;
            db.sql(training_catalogue).await?;
            assert_eq!(db.sql("select count(*) from public.topics").await?, before);
            assert_eq!(
                db.sql("select description_de from public.topics where label_de='Cisco CCNA'")
                    .await?,
                "Locally maintained"
            );
            checks += 1;
            println!("PASS Shared training entries are searchable and replay preserves edits");

            let parent = save("Fictional parent", None).await?;
            let child = save("Fictional child", Some(&parent)).await?;

            // Bilingual labels, normalized aliases and hierarchy persist; aliases search literally
            let rows = rpc(
                &db,
                &lecturer,
                "taxonomy_catalogue",
                &[
                    SqlArg::Str("Alternative"),
                    SqlArg::Str(""),
                    SqlArg::Bool(false),
                ],
                "aal1",
            )
            .await?;
            let rows_arr = rows.as_array().expect("rows array");
            assert!(rows_arr.iter().any(|row| row["id"] == child));
            let topic = rows_arr
                .iter()
                .find(|row| row["id"] == child)
                .expect("child topic present");
            assert_eq!(topic["label_en"], "EN Fictional child");
            assert_eq!(topic["parent_id"], parent);
            let lower_aliases: Vec<String> = topic["aliases"]
                .as_array()
                .expect("aliases array")
                .iter()
                .map(|alias| alias.as_str().expect("alias str").to_lowercase())
                .collect();
            assert_eq!(lower_aliases, vec!["alternative", "second"]);
            assert_eq!(topic["aliases"][1], "Second");
            assert_eq!(
                rpc(
                    &db,
                    &lecturer,
                    "taxonomy_catalogue",
                    &[SqlArg::Str("%"), SqlArg::Str(""), SqlArg::Bool(false)],
                    "aal1",
                )
                .await?,
                json!([])
            );
            let long_filter = "x".repeat(121);
            let err = rpc(
                &db,
                &admin,
                "taxonomy_catalogue",
                &[
                    SqlArg::Str(&long_filter),
                    SqlArg::Str(""),
                    SqlArg::Bool(false),
                ],
                "aal1",
            )
            .await
            .expect_err("expected Invalid catalogue filters");
            assert!(err.matches("Invalid catalogue filters"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "taxonomy_catalogue",
                &[
                    SqlArg::Str(""),
                    SqlArg::Str("forged-kind"),
                    SqlArg::Bool(false),
                ],
                "aal1",
            )
            .await
            .expect_err("expected Invalid catalogue filters");
            assert!(err.matches("Invalid catalogue filters"), "{err}");
            checks += 1;
            println!(
                "PASS Bilingual labels, normalized aliases and hierarchy persist; aliases search literally"
            );

            // Malformed or privileged payload fields fail without partial row changes
            let before_bad = db.sql("select count(*) from public.topics").await?;
            let mut bad_role = payload("x", None);
            bad_role["role"] = json!("admin");
            let mut bad_label = payload("x", None);
            bad_label["label_de"] = json!(" ");
            let mut bad_aliases = payload("x", None);
            bad_aliases["aliases"] = json!(["x".repeat(121)]);
            let mut bad_desc = payload("x", None);
            bad_desc["description_en"] = json!({});
            let mut bad_parent = payload("x", None);
            bad_parent["parent_id"] = json!([]);
            for bad in [bad_role, bad_label, bad_aliases, bad_desc, bad_parent] {
                rpc(
                    &db,
                    &admin,
                    "save_taxonomy_topic",
                    &[SqlArg::Null, SqlArg::Json(bad), SqlArg::Int(0)],
                    "aal1",
                )
                .await
                .expect_err("expected malformed payload rejection");
            }
            assert_eq!(
                db.sql("select count(*) from public.topics").await?,
                before_bad
            );
            checks += 1;
            println!("PASS Malformed or privileged payload fields fail without partial row changes");

            // Self-parent and descendant-parent moves fail atomically
            let err = rpc(
                &db,
                &admin,
                "save_taxonomy_topic",
                &[
                    SqlArg::Str(&parent),
                    SqlArg::Json(payload("Fictional parent", Some(&parent))),
                    SqlArg::Int(1),
                ],
                "aal1",
            )
            .await
            .expect_err("expected self-parent cycle error");
            assert!(err.matches("Taxonomy parent cycle"), "{err}");
            let err = rpc(
                &db,
                &admin,
                "save_taxonomy_topic",
                &[
                    SqlArg::Str(&parent),
                    SqlArg::Json(payload("Fictional parent", Some(&child))),
                    SqlArg::Int(1),
                ],
                "aal1",
            )
            .await
            .expect_err("expected descendant-parent cycle error");
            assert!(err.matches("Taxonomy parent cycle"), "{err}");
            assert_eq!(
                db.sql(&format!(
                    "select parent_id is null and version = 1
                         from public.topics
                         where id = '{parent}'",
                ))
                .await?,
                "t"
            );
            checks += 1;
            println!("PASS Self-parent and descendant-parent moves fail atomically");

            // Concurrent individually valid opposite parent moves cannot commit a cycle
            let a = save("Concurrent A", None).await?;
            let b = save("Concurrent B", None).await?;
            let args_a = [
                SqlArg::Str(&a),
                SqlArg::Json(payload("Concurrent A", Some(&b))),
                SqlArg::Int(1),
            ];
            let args_b = [
                SqlArg::Str(&b),
                SqlArg::Json(payload("Concurrent B", Some(&a))),
                SqlArg::Int(1),
            ];
            let (res_a, res_b) = tokio::join!(
                rpc(&db, &admin, "save_taxonomy_topic", &args_a, "aal1"),
                rpc(&db, &admin, "save_taxonomy_topic", &args_b, "aal1"),
            );
            let results = [res_a, res_b];
            assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
            assert_eq!(results.iter().filter(|r| r.is_err()).count(), 1);
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                         from public.topics a
                                  join public.topics b on a.parent_id = b.id and b.parent_id = a.id
                         where a.id in ('{a}', '{b}')",
                ))
                .await?,
                "0"
            );
            checks += 1;
            println!("PASS Concurrent individually valid opposite parent moves cannot commit a cycle");

            db.sql(&format!(
                "insert into public.lecturer_topics(user_id, topic_id, verified, valid_until)
             values ('{lecturer}', '{child}', true, '2099-01-01');
            insert into public.course_templates(id, title)
            values ('{template}', 'Private taxonomy template');
            insert into public.course_template_topics(template_id, topic_id)
            values ('{template}', '{child}');
            insert into public.jobs(id, title, customer_name, delivery_type, amount, currency, rate_unit, total_amount, terms)
            values ('{job}', 'Fictional taxonomy job', 'Fictional customer', 'online', 100, 'EUR', 'fixed_total', 100, 'Fictional terms');
            insert into public.job_requirements(job_id, topic_id)
            values ('{job}', '{child}');",
            ))
            .await?;

            // Related templates follow actual course permissions rather than definer-wide visibility
            let manager_rows = rpc(
                &db,
                &admin,
                "taxonomy_catalogue",
                &[
                    SqlArg::Str("Fictional child"),
                    SqlArg::Str(""),
                    SqlArg::Bool(false),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(manager_rows[0]["related_courses"][0]["id"], template);
            let lecturer_rows = rpc(
                &db,
                &lecturer,
                "taxonomy_catalogue",
                &[
                    SqlArg::Str("Fictional child"),
                    SqlArg::Str(""),
                    SqlArg::Bool(false),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(lecturer_rows[0]["related_courses"], json!([]));
            let enrolled_run = qa::util::random_uuid();
            db.sql(&format!(
                "insert into public.user_roles(user_id, role)
                     values ('{outsider}', 'participant');
                    insert into public.course_runs(id, template_id)
                    values ('{enrolled_run}', '{template}');
                    insert into public.course_enrolments(course_run_id, user_id, enrolled_by)
                    values ('{enrolled_run}', '{outsider}', '{admin}')",
            ))
            .await?;
            let enrolled_rows = rpc(
                &db,
                &outsider,
                "taxonomy_catalogue",
                &[
                    SqlArg::Str("Fictional child"),
                    SqlArg::Str(""),
                    SqlArg::Bool(false),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(enrolled_rows[0]["related_courses"][0]["id"], template);
            db.sql(&format!(
                "update public.course_enrolments
                     set status='removed'
                     where course_run_id = '{enrolled_run}'
                       and user_id = '{outsider}'",
            ))
            .await?;
            let after_removal = rpc(
                &db,
                &outsider,
                "taxonomy_catalogue",
                &[
                    SqlArg::Str("Fictional child"),
                    SqlArg::Str(""),
                    SqlArg::Bool(false),
                ],
                "aal1",
            )
            .await?;
            assert_eq!(after_removal[0]["related_courses"], json!([]));
            checks += 1;
            println!(
                "PASS Related templates follow actual course permissions rather than definer-wide visibility"
            );

            // Edits are versioned and preserve exact existing qualification identity and evidence
            let before_qual = db
                .sql(&format!(
                    "select row_to_json(x)
                     from (select * from public.lecturer_topics where user_id = '{lecturer}' and topic_id = '{child}') x",
                ))
                .await?;
            rpc(
                &db,
                &admin,
                "save_taxonomy_topic",
                &[
                    SqlArg::Str(&child),
                    SqlArg::Json(payload("Renamed child", Some(&parent))),
                    SqlArg::Int(1),
                ],
                "aal1",
            )
            .await?;
            let err = rpc(
                &db,
                &admin,
                "save_taxonomy_topic",
                &[
                    SqlArg::Str(&child),
                    SqlArg::Json(payload("Lost update", Some(&parent))),
                    SqlArg::Int(1),
                ],
                "aal1",
            )
            .await
            .expect_err("expected Stale taxonomy version");
            assert!(err.matches("Stale taxonomy version"), "{err}");
            assert_eq!(
                db.sql(&format!(
                    "select row_to_json(x)
                         from (select * from public.lecturer_topics where user_id = '{lecturer}' and topic_id = '{child}') x",
                ))
                .await?,
                before_qual
            );
            assert_eq!(
                db.sql(&format!(
                    "select version
                               from public.topics
                               where id = '{child}'",
                ))
                .await?,
                "2"
            );
            checks += 1;
            println!(
                "PASS Edits are versioned and preserve exact existing qualification identity and evidence"
            );

            // Archive preserves links, hides default discovery, blocks every new selection and active children
            let err = rpc(
                &db,
                &admin,
                "set_taxonomy_topic_archived",
                &[SqlArg::Str(&parent), SqlArg::Bool(true), SqlArg::Int(1)],
                "aal1",
            )
            .await
            .expect_err("expected Archive active children first");
            assert!(err.matches("Archive active children first"), "{err}");
            rpc(
                &db,
                &admin,
                "set_taxonomy_topic_archived",
                &[SqlArg::Str(&child), SqlArg::Bool(true), SqlArg::Int(2)],
                "aal1",
            )
            .await?;
            assert_eq!(
                rpc(
                    &db,
                    &lecturer,
                    "taxonomy_catalogue",
                    &[
                        SqlArg::Str("Renamed child"),
                        SqlArg::Str(""),
                        SqlArg::Bool(false),
                    ],
                    "aal1",
                )
                .await?,
                json!([])
            );
            let err = rpc(
                &db,
                &lecturer,
                "taxonomy_catalogue",
                &[SqlArg::Str(""), SqlArg::Str(""), SqlArg::Bool(true)],
                "aal1",
            )
            .await
            .expect_err("expected taxonomy.manage denial on archived browse");
            assert_taxonomy_manage_required(&err);
            let archived = rpc(
                &db,
                &admin,
                "taxonomy_catalogue",
                &[
                    SqlArg::Str("Renamed child"),
                    SqlArg::Str(""),
                    SqlArg::Bool(true),
                ],
                "aal1",
            )
            .await?;
            assert!(
                archived[0]["archived_at"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            );
            assert_eq!(archived[0]["version"], 3);
            assert_eq!(
                db.sql(&format!(
                    "select count(*)
                         from public.lecturer_topics
                         where user_id = '{lecturer}'
                           and topic_id = '{child}'
                           and verified",
                ))
                .await?,
                "1"
            );
            let err = db
                .sql(&format!(
                    "insert into public.lecturer_topics(user_id, topic_id)
                         values ('{manager}', '{child}')",
                ))
                .await
                .expect_err("expected Archived taxonomy entry");
            assert!(err.matches("Archived taxonomy entry"), "{err}");
            let other_template = qa::util::random_uuid();
            let other_job = qa::util::random_uuid();
            db.sql(&format!(
                "insert into public.course_templates(id, title)
                     values ('{other_template}', 'Other');
                    insert into public.jobs(id, title, customer_name, delivery_type, amount, currency, rate_unit, total_amount, terms)
                    values ('{other_job}', 'Other', 'Fictional', 'online', 1, 'EUR', 'fixed_total', 1, 'Terms')",
            ))
            .await?;
            let err = db
                .sql(&format!(
                    "insert into public.course_template_topics(template_id, topic_id)
                         values ('{other_template}', '{child}')",
                ))
                .await
                .expect_err("expected Archived taxonomy entry");
            assert!(err.matches("Archived taxonomy entry"), "{err}");
            let err = db
                .sql(&format!(
                    "insert into public.job_requirements(job_id, topic_id)
                         values ('{other_job}', '{child}')",
                ))
                .await
                .expect_err("expected Archived taxonomy entry");
            assert!(err.matches("Archived taxonomy entry"), "{err}");
            rpc(
                &db,
                &admin,
                "set_taxonomy_topic_archived",
                &[SqlArg::Str(&parent), SqlArg::Bool(true), SqlArg::Int(1)],
                "aal1",
            )
            .await?;
            let err = rpc(
                &db,
                &admin,
                "set_taxonomy_topic_archived",
                &[SqlArg::Str(&child), SqlArg::Bool(false), SqlArg::Int(3)],
                "aal1",
            )
            .await
            .expect_err("expected Archived taxonomy parent");
            assert!(err.matches("Archived taxonomy parent"), "{err}");
            rpc(
                &db,
                &admin,
                "set_taxonomy_topic_archived",
                &[SqlArg::Str(&parent), SqlArg::Bool(false), SqlArg::Int(2)],
                "aal1",
            )
            .await?;
            rpc(
                &db,
                &admin,
                "set_taxonomy_topic_archived",
                &[SqlArg::Str(&child), SqlArg::Bool(false), SqlArg::Int(3)],
                "aal1",
            )
            .await?;
            checks += 1;
            println!(
                "PASS Archive preserves links, hides default discovery, blocks every new selection and active children"
            );

            // Direct actor writes, anonymous calls and old suspended tokens remain denied
            let err = db
                .actor_with_aal(
                    &admin,
                    "aal1",
                    &format!(
                        "update public.topics
                         set label_de='Forged'
                         where id = '{child}'",
                    ),
                )
                .await
                .expect_err("expected permission denied on direct update");
            assert!(err.matches("permission denied"), "{err}");
            db.sql(&format!(
                "update public.profiles
                     set active= false
                     where id = '{admin}'",
            ))
            .await?;
            let err = rpc(
                &db,
                &admin,
                "save_taxonomy_topic",
                &[
                    SqlArg::Null,
                    SqlArg::Json(payload("Suspended", None)),
                    SqlArg::Int(0),
                ],
                "aal1",
            )
            .await
            .expect_err("expected taxonomy.manage denial for suspended admin");
            assert_taxonomy_manage_required(&err);
            let err = rpc(&db, &admin, "taxonomy_catalogue", &[], "aal1")
                .await
                .expect_err("expected Active login required");
            assert!(err.matches("Active login required"), "{err}");
            assert_eq!(
                db.actor_with_aal(&admin, "aal1", "select count(*) from public.topics")
                    .await?,
                "0"
            );
            checks += 1;
            println!("PASS Direct actor writes, anonymous calls and old suspended tokens remain denied");

            println!("{checks} taxonomy PostgreSQL checks passed.");
            Ok(())
        },
    )
    .await
    .expect("db_taxonomy_test failed");
}

#[tokio::test]
async fn db_taxonomy_legacy_test() {
    if !qa::require_portal_test_mode("db_taxonomy_legacy_test") {
        return;
    }

    with_test_database(
        "taxonomy_legacy_test",
        TestDatabaseOptions::migrations_through("20261115180559"),
        |db| async move {
            let a = qa::util::random_uuid();
            let b = qa::util::random_uuid();
            db.sql(&format!(
                "insert into public.topics(id,label_de,label_en,kind) values('{a}','Legacy A','Legacy A','topic'),('{b}','Legacy B','Legacy B','topic');update public.topics set parent_id='{b}' where id='{a}';update public.topics set parent_id='{a}' where id='{b}'",
            ))
            .await?;
            let before = db
                .sql("select jsonb_agg(to_jsonb(t) order by id) from public.topics t")
                .await?;
            let migration =
                qa::util::read_migration_text("20261115203718_taxonomy_catalogue_management.sql")?;
            let err = db
                .sql(migration)
                .await
                .expect_err("expected existing cycle error");
            assert!(
                err.matches("Existing taxonomy parent cycle requires review"),
                "{err}"
            );
            assert_eq!(
                db.sql("select jsonb_agg(to_jsonb(t) order by id) from public.topics t")
                    .await?,
                before
            );
            assert_eq!(
                db.sql("select count(*) from information_schema.columns where table_schema='public' and table_name='topics' and column_name='version'")
                    .await?,
                "0"
            );
            println!(
                "PASS Invalid historical hierarchy aborts the complete additive migration without rewriting existing data (1 legacy taxonomy check)."
            );
            Ok(())
        },
    )
    .await
    .expect("db_taxonomy_legacy_test failed");
}

#[tokio::test]
async fn db_taxonomy_current_scope() {
    if !qa::require_portal_test_mode("db_taxonomy_current_scope") {
        return;
    }

    with_default_test_database("taxonomy_current_scope", |db| async move {
        let company = qa::util::random_uuid();
        let other_company = qa::util::random_uuid();
        let manager = qa::util::random_uuid();
        let learner = qa::util::random_uuid();
        let template = qa::util::random_uuid();
        let run = qa::util::random_uuid();
        let topic = qa::util::random_uuid();

        db.sql(&format!(
            "
        insert into auth.users(id, email, email_confirmed_at)
        values ({}, 'fictional-manager@example.invalid', now()),
               ({}, 'fictional-learner@example.invalid', now());
        insert into public.user_roles(user_id, role)
        values ({}, 'admin'), ({}, 'client'), ({}, 'participant');
        insert into public.organisations(id, name)
        values ({}, 'Fictional template tenant'), ({}, 'Other fictional tenant');
        insert into public.client_organisation_memberships(user_id, organisation_id)
        values ({}, {});
        insert into public.course_templates(id, title)
        values ({}, 'Fictional shared template');
        insert into public.course_runs(id, template_id, organisation_id)
        values ({}, {}, {}),
               (gen_random_uuid(), {}, {});
        insert into public.course_enrolments(course_run_id, user_id, enrolled_by) values ({}, {}, {});
        insert into public.topics(id, label_de, label_en, kind)
        values ({}, 'Fiktionales Mandantenthema', 'Fictional tenant topic', 'topic');
        insert into public.course_template_topics(template_id, topic_id) values ({}, {});
    ",
            q(&manager),
            q(&learner),
            q(&manager),
            q(&learner),
            q(&learner),
            q(&company),
            q(&other_company),
            q(&learner),
            q(&company),
            q(&template),
            q(&run),
            q(&template),
            q(&company),
            q(&template),
            q(&other_company),
            q(&run),
            q(&learner),
            q(&manager),
            q(&topic),
            q(&template),
            q(&topic),
        ))
        .await?;

        let readable_template = || {
            let db = db.clone();
            let learner = learner.clone();
            let template = template.clone();
            async move {
                db.actor(
                    &learner,
                    &format!("select count(*) from public.course_templates where id = {}", q(&template)),
                )
                .await
            }
        };
        let links = || {
            let db = db.clone();
            let learner = learner.clone();
            async move {
                let raw = db
                    .actor(
                        &learner,
                        "select public.taxonomy_catalogue('Fictional tenant topic')->0->'related_courses'",
                    )
                    .await?;
                Ok::<Value, qa::QaError>(serde_json::from_str(&raw)?)
            }
        };

        assert_eq!(readable_template().await?, "0");
        assert_eq!(links().await?, json!([]));

        db.actor(
            &manager,
            &format!(
                "select public.set_company_premium({}, true, 0, {})",
                q(&company),
                q(&qa::util::random_uuid()),
            ),
        )
        .await?;
        assert_eq!(readable_template().await?, "1");
        let link_ids: Vec<String> = links()
            .await?
            .as_array()
            .expect("links array")
            .iter()
            .map(|entry| entry["id"].as_str().expect("id str").to_owned())
            .collect();
        assert_eq!(link_ids, vec![template.clone()]);

        db.sql(&format!(
            "update public.course_enrolments set status = 'removed' where course_run_id = {} and user_id = {}",
            q(&run),
            q(&learner),
        ))
        .await?;
        assert_eq!(readable_template().await?, "0");
        assert_eq!(links().await?, json!([]));

        println!(
            "PASS Taxonomy links agree with current native course-template scope for Standard, Premium and removal"
        );
        Ok(())
    })
    .await
    .expect("db_taxonomy_current_scope failed");
}
